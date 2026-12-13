//! Skinned Wayland desktop utility wrappers (`sigv tool ...`):
//! - `clipboard`: `cliphist` + `wofi` skinned with SIGV's live 0px OKLCH `sigv-style.css`
//! - `emoji`: `rofimoji` full Unicode picker when installed (wofi selector), else built-in catalog
//! - `color`: native `niri msg pick-color` eyedropper (falls back to `hyprpicker`) + OKLCH toast
//! - `screenshot`: `grim` + `slurp` (colored with live SIGV accent) + optional `swappy` editor
//! - `rebuild-dolphin-cache`: refreshes KDE Service Cache (`XDG_MENU_PREFIX=plasma- kbuildsycoca6`)

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::thread;

use clap::Subcommand;
use sigv_chroma::{Rgba8, rgba_to_oklch};
use sigv_config::config_dir;
use sigv_ipc::CliRequest;

use crate::send_request;

#[derive(Debug, Subcommand)]
pub enum ToolAction {
    /// Open clipboard history picker (`cliphist` + 0px SIGV-skinned `wofi`).
    Clipboard,
    /// Open a Unicode/emoji picker (`rofimoji` when installed, else built-in catalog) via `wofi`.
    Emoji,
    /// Pick a screen color (native `niri msg pick-color`, else `hyprpicker`) and copy its HEX.
    Color,
    /// Capture a screenshot (`region` | `screen` | `edit`) using `grim` + `slurp` (+ `swappy`).
    Screenshot {
        /// Capture mode: `region` (default), `screen`, or `edit` (opens `swappy`).
        #[arg(default_value = "region")]
        mode: String,
    },
    /// Refresh KDE Service Cache (`XDG_MENU_PREFIX=plasma- kbuildsycoca6`) so Dolphin Open-With stays intact.
    RebuildDolphinCache,
}

impl ToolAction {
    fn lock_name(&self) -> &'static str {
        match self {
            Self::Clipboard => "clipboard",
            Self::Emoji => "emoji",
            Self::Color => "color",
            Self::Screenshot { .. } => "screenshot",
            Self::RebuildDolphinCache => "rebuild-cache",
        }
    }
}

/// Kernel `flock`-backed single-instance guard for interactive tools. Repeated shortcut
/// presses must not stack a second wofi/slurp/hyprpicker, and the OS automatically releases
/// the lock on exit or crash (`SIGKILL`) without PID reuse races or stale lock directories.
struct ToolLock {
    file: Option<File>,
}

impl ToolLock {
    fn acquire(sock: &Path, name: &str) -> Option<Self> {
        let runtime = sock.parent()?;
        let lock_dir = runtime.join("sigv-tools");
        if fs::create_dir_all(&lock_dir).is_err() {
            // Tools must still work on read-only or exotic runtime dirs.
            return Some(Self { file: None });
        }
        let path = lock_dir.join(format!("{name}.lock"));
        let Ok(file) = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
        else {
            return Some(Self { file: None });
        };
        match file.try_lock() {
            Ok(()) => Some(Self { file: Some(file) }),
            Err(TryLockError::WouldBlock) => None,
            Err(TryLockError::Error(_)) => Some(Self { file: None }),
        }
    }
}

impl Drop for ToolLock {
    fn drop(&mut self) {
        // Explicitly unlock the open file description before closing the fd so a concurrent
        // thread mid-fork/exec never transiently keeps the advisory lock alive after Drop.
        if let Some(file) = &self.file {
            let _ = file.unlock();
        }
    }
}

/// Stream `input` into `child`'s stdin on a dedicated thread while concurrently collecting
/// stdout/stderr so payloads larger than the 64 KiB Linux pipe buffer can never deadlock.
fn write_stdin_and_wait_output(
    mut child: Child,
    input: Vec<u8>,
    label: &str,
) -> Result<Output, String> {
    let writer = child.stdin.take().map(|mut stdin| {
        thread::spawn(move || {
            let _ = stdin.write_all(&input);
        })
    });
    let out = child
        .wait_with_output()
        .map_err(|e| format!("{label} failed: {e}"))?;
    if let Some(handle) = writer {
        let _ = handle.join();
    }
    Ok(out)
}

/// Stream `input` into `child`'s stdin on a dedicated thread while waiting for exit status.
fn write_stdin_and_wait_status(
    mut child: Child,
    input: Vec<u8>,
    label: &str,
) -> Result<ExitStatus, String> {
    let writer = child.stdin.take().map(|mut stdin| {
        thread::spawn(move || stdin.write_all(&input))
    });
    let status = child
        .wait()
        .map_err(|e| format!("failed waiting on {label}: {e}"))?;
    let write_res = writer.and_then(|h| h.join().ok());
    if status.success()
        && let Some(Err(e)) = write_res
    {
        return Err(format!("failed to write {label} stdin: {e}"));
    }
    Ok(status)
}

pub fn run_tool(action: &ToolAction, cli_sock: &Path) -> Result<String, String> {
    // Rebuild-cache is fast/idempotent; every interactive picker is single-instance.
    let lock = if matches!(action, ToolAction::RebuildDolphinCache) {
        None
    } else {
        match ToolLock::acquire(cli_sock, action.lock_name()) {
            Some(lock) => Some(lock),
            None => return Ok("cancelled".into()),
        }
    };
    let palette = load_palette_env();
    match action {
        ToolAction::Clipboard => run_clipboard(&palette, cli_sock),
        ToolAction::Emoji => run_emoji(&palette, cli_sock),
        ToolAction::Color => run_color_picker(cli_sock),
        ToolAction::Screenshot { mode } => run_screenshot(mode, &palette, cli_sock, lock),
        ToolAction::RebuildDolphinCache => run_rebuild_dolphin_cache(cli_sock),
    }
}

fn load_palette_env() -> HashMap<String, String> {
    let mut map = HashMap::new();
    let path = config_dir().join("palette.env");
    if let Ok(raw) = fs::read_to_string(path) {
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once('=') {
                map.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    map
}

pub(crate) fn notify_error(cli_sock: &Path, message: &str) {
    push_toast(cli_sock, "SIGV Tool Error", message, "normal");
}

fn push_toast(cli_sock: &Path, title: &str, body: &str, urgency: &str) {
    let _ = send_request(
        cli_sock,
        &CliRequest::NotifySend {
            app: "SIGV · TOOLS".into(),
            title: title.into(),
            body: body.into(),
            urgency: urgency.into(),
        },
    );
}

fn binary_exists(name: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&paths).any(|dir| dir.join(name).is_file())
}

fn copy_text_wayland(text: &str) -> Result<(), String> {
    let child = Command::new("wl-copy")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("failed to spawn wl-copy: {e}"))?;
    let status = write_stdin_and_wait_status(child, text.as_bytes().to_vec(), "wl-copy")?;
    if status.success() {
        Ok(())
    } else {
        Err("wl-copy exited with non-zero status".into())
    }
}

fn copy_bytes_wayland(mime: &str, bytes: &[u8]) -> Result<(), String> {
    let child = Command::new("wl-copy")
        .args(["--type", mime])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("failed to spawn wl-copy: {e}"))?;
    let status = write_stdin_and_wait_status(child, bytes.to_vec(), "wl-copy")?;
    if status.success() {
        Ok(())
    } else {
        Err("wl-copy exited with non-zero status".into())
    }
}

fn run_wofi_dmenu(
    prompt: &str,
    input: &str,
    palette: &HashMap<String, String>,
) -> Result<Option<String>, String> {
    if !binary_exists("wofi") {
        return Err("wofi is not installed (install package: wofi)".into());
    }
    let mut cmd = Command::new("wofi");
    cmd.args(["--dmenu", "--prompt", prompt]);
    if let Some(style) = palette.get("SIGV_WOFI_STYLE")
        && Path::new(style).is_file()
    {
        cmd.args(["--style", style]);
    }
    if let Some(conf) = palette.get("SIGV_WOFI_CONFIG")
        && Path::new(conf).is_file()
    {
        cmd.args(["--conf", conf]);
    }
    let child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("failed to spawn wofi: {e}"))?;
    let out = write_stdin_and_wait_output(child, input.as_bytes().to_vec(), "wofi")?;
    if !out.status.success() {
        return Ok(None);
    }
    let chosen = String::from_utf8_lossy(&out.stdout)
        .trim_end_matches(&['\r', '\n'][..])
        .to_string();
    if chosen.is_empty() {
        Ok(None)
    } else {
        Ok(Some(chosen))
    }
}

fn run_clipboard(palette: &HashMap<String, String>, cli_sock: &Path) -> Result<String, String> {
    if !binary_exists("cliphist") {
        let msg = "cliphist not installed — install with `sudo pacman -S cliphist`";
        push_toast(cli_sock, "Clipboard History Unavailable", msg, "normal");
        return Err(msg.into());
    }
    let list_out = Command::new("cliphist")
        .arg("list")
        .output()
        .map_err(|e| format!("cliphist list failed: {e}"))?;
    if !list_out.status.success() {
        return Err("cliphist list exited with an error".into());
    }
    let list_str = String::from_utf8_lossy(&list_out.stdout);
    if list_str.trim().is_empty() {
        push_toast(
            cli_sock,
            "Clipboard Empty",
            "Copy text or an image to populate cliphist history.",
            "low",
        );
        return Ok("clipboard history empty".into());
    }
    let Some(selected) = run_wofi_dmenu("Clipboard", &list_str, palette)? else {
        return Ok("cancelled".into());
    };
    let dec = Command::new("cliphist")
        .arg("decode")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cliphist decode failed: {e}"))?;
    let mut dec_in = selected.as_bytes().to_vec();
    dec_in.push(b'\n');
    let decoded = write_stdin_and_wait_output(dec, dec_in, "cliphist decode")?;
    if !decoded.status.success() {
        return Err("cliphist decode returned error".into());
    }
    // cliphist stores raw bytes; images must be restored with an explicit image MIME,
    // otherwise wl-copy advertises them as text and paste targets receive garbage.
    let mut wl_cmd = Command::new("wl-copy");
    if let Some(mime) = sniff_image_mime(&decoded.stdout) {
        wl_cmd.args(["--type", mime]);
    }
    let wl = wl_cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("wl-copy failed: {e}"))?;
    let _ = write_stdin_and_wait_status(wl, decoded.stdout, "wl-copy");
    let preview = selected
        .split_once('\t')
        .map_or(selected.as_str(), |(_, rest)| rest)
        .trim();
    push_toast(cli_sock, "Clipboard Restored", preview, "low");
    Ok("copied clipboard entry".into())
}

fn run_emoji(palette: &HashMap<String, String>, cli_sock: &Path) -> Result<String, String> {
    // `rofimoji` ships the full Unicode emoji database with keyword search and frecency.
    // Prefer it when installed; the built-in catalog stays as a zero-dependency fallback.
    if binary_exists("rofimoji") {
        return run_rofimoji(palette, cli_sock);
    }
    // Prefer the distro's full emoji table (fcitx5 ships ~2000 named entries),
    // then append SIGV's architectural symbol set.
    let mut catalog = load_system_emoji_catalog().unwrap_or_default();
    catalog.push_str(SYMBOL_CATALOG);
    let Some(selected) = run_wofi_dmenu("Emoji & Symbols", &catalog, palette)? else {
        return Ok("cancelled".into());
    };
    let glyph = extract_catalog_glyph(&selected);
    if glyph.is_empty() {
        return Ok("cancelled".into());
    }
    copy_text_wayland(glyph)?;
    let label = selected.strip_prefix(glyph).unwrap_or("").trim();
    push_toast(
        cli_sock,
        "Symbol Copied",
        if label.is_empty() { glyph } else { label },
        "low",
    );
    Ok(format!("copied {glyph}"))
}

/// Load the distro's fcitx5 UTF-8 Emoji Annotation Catalog (`:short_name: 😀`),
/// whose ~2k named entries are much richer than the bundled fallback list.
fn load_system_emoji_catalog() -> Option<String> {
    const PATHS: [&str; 2] = [
        "/usr/share/fcitx5/data/quickphrase.d/emoji-eac.mb",
        "/usr/share/fcitx5/quickphrase.d/emoji-eac.mb",
    ];
    for path in PATHS {
        if let Ok(raw) = fs::read_to_string(path) {
            let catalog = parse_emoji_catalog(&raw);
            if !catalog.is_empty() {
                return Some(catalog);
            }
        }
    }
    None
}

/// Parse `:short_name: 😀` lines into searchable `😀  short name` wofi rows.
fn parse_emoji_catalog(raw: &str) -> String {
    let mut out = String::new();
    for line in raw.lines() {
        let Some(rest) = line.trim().strip_prefix(':') else {
            continue;
        };
        let Some((name, glyph)) = rest.split_once(':') else {
            continue;
        };
        let glyph = glyph.trim();
        let name = name.trim();
        if glyph.is_empty() || name.is_empty() {
            continue;
        }
        out.push_str(glyph);
        out.push_str("  ");
        out.push_str(&name.replace('_', " "));
        out.push('\n');
    }
    out
}

pub(crate) fn extract_catalog_glyph(line: &str) -> &str {
    line.split_whitespace().next().unwrap_or("")
}

fn shlex_quote(arg: &str) -> String {
    if !arg.is_empty()
        && arg.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'-' | b'_' | b':' | b'+' | b'=')
        })
    {
        return arg.to_string();
    }
    format!("'{}'", arg.replace('\'', "'\"'\"'"))
}

fn build_rofimoji_selector_args(style: Option<&str>, conf: Option<&str>) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(s) = style {
        parts.push(format!("--style {}", shlex_quote(s)));
    }
    if let Some(c) = conf {
        parts.push(format!("--conf {}", shlex_quote(c)));
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

fn run_rofimoji(palette: &HashMap<String, String>, cli_sock: &Path) -> Result<String, String> {
    let mut cmd = Command::new("rofimoji");
    cmd.args([
        "--selector",
        "wofi",
        "--action",
        "print",
        "--prompt",
        "Emoji & Symbols",
    ]);
    let style = palette
        .get("SIGV_WOFI_STYLE")
        .map(String::as_str)
        .filter(|p| Path::new(p).is_file());
    let conf = palette
        .get("SIGV_WOFI_CONFIG")
        .map(String::as_str)
        .filter(|p| Path::new(p).is_file());
    if let Some(selector_args) = build_rofimoji_selector_args(style, conf) {
        cmd.arg(format!("--selector-args={selector_args}"));
    }
    let out = cmd.output().map_err(|e| format!("rofimoji failed: {e}"))?;
    if !out.status.success() {
        return Ok("cancelled".into());
    }
    let chosen = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if chosen.is_empty() {
        return Ok("cancelled".into());
    }
    copy_text_wayland(&chosen)?;
    push_toast(cli_sock, "Symbol Copied", &chosen, "low");
    Ok(format!("copied {chosen}"))
}

enum NiriPick {
    Color(String),
    Cancelled,
    Unavailable,
}

fn run_color_picker(cli_sock: &Path) -> Result<String, String> {
    // Keybind launches have no terminal; tell the user the compositor is waiting for a click.
    push_toast(
        cli_sock,
        "Color Picker",
        "Click a pixel to sample it (Esc to cancel).",
        "low",
    );
    let hex = match try_niri_pick_color() {
        NiriPick::Color(hex) => hex,
        NiriPick::Cancelled => return Ok("cancelled".into()),
        NiriPick::Unavailable => {
            if !binary_exists("hyprpicker") {
                let msg = "no color picker available — run under Niri or install hyprpicker";
                push_toast(cli_sock, "Color Picker Unavailable", msg, "normal");
                return Err(msg.into());
            }
            let out = Command::new("hyprpicker")
                .args(["-a", "-f", "hex"])
                .output()
                .map_err(|e| format!("hyprpicker failed: {e}"))?;
            if !out.status.success() {
                return Ok("cancelled".into());
            }
            let hex = String::from_utf8_lossy(&out.stdout).trim().to_uppercase();
            if hex.is_empty() {
                return Ok("cancelled".into());
            }
            hex
        }
    };
    let _ = copy_text_wayland(&hex);
    let body = if let Some(rgba) = Rgba8::from_hex(&hex) {
        let oklch = rgba_to_oklch(rgba);
        format!(
            "{hex}  ·  oklch({:.2} {:.3} {:.1}°)  ·  copied",
            oklch.l, oklch.c, oklch.h
        )
    } else {
        format!("{hex}  ·  copied to clipboard")
    };
    push_toast(cli_sock, "Color Picked", &body, "low");
    Ok(hex)
}

/// Prefer Niri's compositor-native picker: it needs no `wlr-screencopy` shim and works in
/// nested sessions. Returns `Unavailable` when not running under Niri so hyprpicker can try.
fn try_niri_pick_color() -> NiriPick {
    if !binary_exists("niri") {
        return NiriPick::Unavailable;
    }
    let Ok(out) = Command::new("niri").args(["msg", "pick-color"]).output() else {
        return NiriPick::Unavailable;
    };
    if !out.status.success() {
        return NiriPick::Unavailable;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    if let Some(hex) = extract_hex_color(&text) {
        return NiriPick::Color(hex);
    }
    if text.contains("No color was picked") {
        NiriPick::Cancelled
    } else {
        NiriPick::Unavailable
    }
}

fn extract_hex_color(text: &str) -> Option<String> {
    text.match_indices('#').find_map(|(idx, _)| {
        let digits: String = text[idx + 1..]
            .chars()
            .take_while(char::is_ascii_hexdigit)
            .collect();
        (digits.len() >= 6).then(|| format!("#{}", digits[..6].to_ascii_uppercase()))
    })
}

fn run_screenshot(
    mode: &str,
    palette: &HashMap<String, String>,
    cli_sock: &Path,
    lock: Option<ToolLock>,
) -> Result<String, String> {
    if !binary_exists("grim") {
        return Err("grim not installed — install with `sudo pacman -S grim`".into());
    }
    let mode_low = mode.trim().to_ascii_lowercase();
    let geometry = if mode_low == "screen" {
        None
    } else {
        if !binary_exists("slurp") {
            return Err("slurp not installed — install with `sudo pacman -S slurp`".into());
        }
        let bg = palette
            .get("SIGV_SLURP_BG")
            .map(String::as_str)
            .unwrap_or("#0c0e1455");
        let border = palette
            .get("SIGV_SLURP_BORDER")
            .map(String::as_str)
            .unwrap_or("#6fa8dcff");
        let slurp = Command::new("slurp")
            .args(["-b", bg, "-c", border, "-w", "2"])
            .output()
            .map_err(|e| format!("slurp failed: {e}"))?;
        if !slurp.status.success() {
            return Ok("cancelled".into());
        }
        let geom = String::from_utf8_lossy(&slurp.stdout).trim().to_string();
        if geom.is_empty() {
            return Ok("cancelled".into());
        }
        Some(geom)
    };

    let mut grim = Command::new("grim");
    if let Some(geom) = &geometry {
        grim.args(["-g", geom]);
    }
    grim.arg("-");
    let img = grim
        .output()
        .map_err(|e| format!("grim capture failed: {e}"))?;
    if !img.status.success() || img.stdout.is_empty() {
        return Err("grim returned empty image".into());
    }

    // Region selection and capture are finished; release the single-instance screenshot lock
    // before launching long-lived `swappy` so subsequent screenshot hotkeys are never blocked.
    drop(lock);

    if mode_low == "edit" && binary_exists("swappy") {
        let mut swappy = Command::new("swappy")
            .args(["-f", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("swappy launch failed: {e}"))?;
        if let Some(mut stdin) = swappy.stdin.take() {
            let _ = stdin.write_all(&img.stdout);
        }
        return Ok("opened screenshot in swappy".into());
    }

    let _ = copy_bytes_wayland("image/png", &img.stdout);
    let save_path = next_screenshot_path();
    if let Some(parent) = save_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let saved = fs::write(&save_path, &img.stdout).is_ok();
    let msg = if saved {
        format!("Copied & saved to {}", save_path.display())
    } else {
        "Copied PNG to clipboard".into()
    };
    push_toast(cli_sock, "Screenshot Captured", &msg, "low");
    Ok(msg)
}

fn next_screenshot_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
    let stamp = Command::new("date")
        .arg("+%Y%m%d-%H%M%S")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "capture".into());
    PathBuf::from(home)
        .join("Pictures/Screenshots")
        .join(format!("sigv-{stamp}.png"))
}

fn run_rebuild_dolphin_cache(cli_sock: &Path) -> Result<String, String> {
    if !binary_exists("kbuildsycoca6") {
        return Err("kbuildsycoca6 not found".into());
    }
    let status = Command::new("kbuildsycoca6")
        .arg("--noincremental")
        .env("XDG_MENU_PREFIX", "plasma-")
        .status()
        .map_err(|e| format!("kbuildsycoca6 failed: {e}"))?;
    if status.success() {
        push_toast(
            cli_sock,
            "Dolphin Service Cache Rebuilt",
            "MIME associations and Open-With menu refreshed.",
            "low",
        );
        Ok("rebuilt KDE service cache".into())
    } else {
        Err("kbuildsycoca6 exited with non-zero status".into())
    }
}

/// Detect common image payloads returned by `cliphist decode` so restored entries keep
/// their clipboard MIME type instead of being advertised as text.
fn sniff_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

const SYMBOL_CATALOG: &str = "\
→  right arrow next
←  left arrow back
↑  up arrow
↓  down arrow
↔  left right arrow
↵  return enter newline
⇥  tab indent
⌘  command key
⌥  option alt key
⇧  shift key
⌃  control key
✓  check mark done pass
✕  cross mark close cancel
⚠  warning alert caution
★  star favorite
☆  star outline
•  bullet dot
·  middle dot separator
▪  small square registration
■  filled square block
□  hollow square box
◆  diamond accent
◇  diamond outline
—  em dash
–  en dash
…  ellipsis
§  section sign
±  plus minus
×  multiply times
÷  divide
≈  approximately equal
≠  not equal
≤  less than or equal
≥  greater than or equal
∞  infinity
°  degree angle temperature
μ  micro mu
π  pi math
Σ  sigma sum
Δ  delta change
λ  lambda function
€  euro currency
£  pound currency
¥  yen yuan currency
©  copyright
™  trademark
「  cjk left corner bracket
」  cjk right corner bracket
《  cjk left book title mark
》  cjk right book title mark
😀  grinning face smile happy
😄  grinning squinting smile
😅  grinning sweat awkward laugh
😂  tears of joy laugh lol
🤣  rolling laughing rofl
🙂  slightly smiling face
😉  wink face
😊  blush smile warm
😍  heart eyes love
🤔  thinking hmm ponder
🤨  raised eyebrow skeptical
😐  neutral face
😑  expressionless
🙄  eye roll
😴  sleeping tired zzz
🤯  mind blown shocked
😎  sunglasses cool
🥳  party celebrate
😢  crying sad tear
😭  loudly crying sob
😤  steam triumph frustrated
😠  angry mad
👍  thumbs up approve ok
👎  thumbs down disapprove
👌  ok hand perfect
👏  clapping applause
🙏  folded hands thanks please
🤝  handshake deal agree
🔥  fire hot lit
✨  sparkles magic clean
⚡  lightning fast zap
💡  lightbulb idea tip
🎯  bullseye target exact
🚀  rocket launch ship
🛠  hammer wrench tools build
⚙  gear settings config
🔒  lock security private
🔓  unlock open
🔑  key auth secret
📌  pushpin pin tack
📎  paperclip attach
📁  folder directory files
📄  document page file
📝  memo note edit
📅  calendar date schedule
⏰  alarm clock time
🔋  battery power
📶  wifi signal network
🎧  headphones audio music
🎵  musical note song
📷  camera photo screenshot
🎨  palette color theme art
🖥  desktop monitor display
💻  laptop computer
🐧  penguin linux
🦀  crab rust
🐍  snake python
❤️  red heart love
💙  blue heart
💚  green heart
✅  green check verified ok
❌  red cross error fail
";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_lock_is_single_instance_and_releases() {
        let dir = std::env::temp_dir().join(format!(
            "sigv-tool-lock-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos())
        ));
        fs::create_dir_all(&dir).expect("temp lock dir");
        let sock = dir.join("cli.sock");

        let first = ToolLock::acquire(&sock, "emoji").expect("first lock");
        assert!(
            ToolLock::acquire(&sock, "emoji").is_none(),
            "same tool must not stack"
        );
        assert!(
            ToolLock::acquire(&sock, "color").is_some(),
            "different tools use independent locks"
        );
        drop(first);
        assert!(
            ToolLock::acquire(&sock, "emoji").is_some(),
            "lock releases on drop"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_fcitx_emoji_catalog() {
        let raw = ":grinning: 😀\n:red_heart: ❤️\nnot-an-emoji\n";
        let parsed = parse_emoji_catalog(raw);
        assert!(parsed.contains("😀  grinning"));
        assert!(parsed.contains("❤️  red heart"));
        assert!(!parsed.contains("not-an-emoji"));
    }

    #[test]
    fn extracts_hex_from_niri_pick_color_output() {
        let sample = "Picked color: rgb(255, 0, 128)\nHex: #ff0080\n";
        assert_eq!(extract_hex_color(sample).as_deref(), Some("#FF0080"));
        assert_eq!(extract_hex_color("No color was picked."), None);
    }

    #[test]
    fn sniffs_image_mime_for_clipboard_restore() {
        assert_eq!(
            sniff_image_mime(b"\x89PNG\r\n\x1a\nrest"),
            Some("image/png")
        );
        assert_eq!(
            sniff_image_mime(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some("image/jpeg")
        );
        assert_eq!(sniff_image_mime(b"GIF89a..."), Some("image/gif"));
        assert_eq!(sniff_image_mime(b"RIFF1234WEBPdata"), Some("image/webp"));
        assert_eq!(sniff_image_mime(b"plain clipboard text"), None);
    }

    #[test]
    fn extracts_leading_symbol_glyph_from_catalog_lines() {
        assert_eq!(extract_catalog_glyph("→  right arrow next"), "→");
        assert_eq!(extract_catalog_glyph("🦀  crab rust"), "🦀");
        assert_eq!(extract_catalog_glyph(""), "");
    }

    #[test]
    fn rofimoji_selector_args_quotes_spaces_and_single_quotes() {
        assert_eq!(
            build_rofimoji_selector_args(
                Some("/home/my user/wofi style.css"),
                Some("/home/o'brien/wofi.conf"),
            )
            .as_deref(),
            Some("--style '/home/my user/wofi style.css' --conf '/home/o'\"'\"'brien/wofi.conf'")
        );
        assert_eq!(
            build_rofimoji_selector_args(None, Some("/etc/sigv/wofi.conf")).as_deref(),
            Some("--conf /etc/sigv/wofi.conf")
        );
        assert_eq!(build_rofimoji_selector_args(None, None), None);
    }

    #[test]
    fn write_stdin_and_wait_output_handles_large_payload_without_deadlock() {
        // 192 KiB exceeds Linux's 64 KiB pipe buffer and would deadlock without a writer thread.
        let payload = vec![b'x'; 192 * 1024];
        let child = Command::new("cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn cat");
        let out = write_stdin_and_wait_output(child, payload.clone(), "cat")
            .expect("cat round-trip");
        assert!(out.status.success());
        assert_eq!(out.stdout.len(), payload.len());
    }
}
