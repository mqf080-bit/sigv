//! Skinned Wayland desktop utility wrappers (`sigv tool ...`):
//! - `clipboard`: `cliphist` + `wofi` skinned with SIGV's live 0px OKLCH `sigv-style.css`
//! - `emoji`: `rofimoji` full Unicode picker when installed (wofi selector), else built-in catalog
//! - `color`: native `niri msg pick-color` eyedropper (falls back to `hyprpicker`) + OKLCH toast
//! - `screenshot`: `grim` + `slurp` (colored with live SIGV accent) + optional `swappy` editor
//! - `rebuild-dolphin-cache`: refreshes KDE Service Cache (`XDG_MENU_PREFIX=plasma- kbuildsycoca6`)

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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

/// Single-instance guard for interactive tools. Repeated shortcut presses must not
/// stack a second wofi/slurp/hyprpicker; a stale lock from a crashed process is
/// reclaimed once its PID disappears from `/proc`.
struct ToolLock {
    dir: PathBuf,
}

impl ToolLock {
    fn acquire(sock: &Path, name: &str) -> Option<Self> {
        let runtime = sock.parent()?;
        let dir = runtime.join("sigv-tools").join(name);
        if let Some(parent) = dir.parent()
            && fs::create_dir_all(parent).is_err()
        {
            return Some(Self {
                dir: PathBuf::new(),
            });
        }
        for _ in 0..2 {
            match fs::create_dir(&dir) {
                Ok(()) => {
                    let _ = fs::write(dir.join("pid"), std::process::id().to_string());
                    return Some(Self { dir });
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                    if lock_is_live(&dir) {
                        return None;
                    }
                    let _ = fs::remove_dir_all(&dir);
                }
                // Tools must still work on read-only or exotic runtime dirs.
                Err(_) => {
                    return Some(Self {
                        dir: PathBuf::new(),
                    });
                }
            }
        }
        None
    }
}

impl Drop for ToolLock {
    fn drop(&mut self) {
        if !self.dir.as_os_str().is_empty() {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

fn lock_is_live(dir: &Path) -> bool {
    if let Ok(raw) = fs::read_to_string(dir.join("pid"))
        && let Ok(pid) = raw.trim().parse::<u32>()
    {
        return Path::new("/proc").join(pid.to_string()).exists();
    }
    // The winner may not have written its PID yet; only reclaim clearly stale dirs.
    fs::metadata(dir)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_none_or(|age| age < std::time::Duration::from_secs(10))
}

pub fn run_tool(action: &ToolAction, cli_sock: &Path) -> Result<String, String> {
    // Rebuild-cache is fast/idempotent; every interactive picker is single-instance.
    let _lock = if matches!(action, ToolAction::RebuildDolphinCache) {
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
        ToolAction::Screenshot { mode } => run_screenshot(mode, &palette, cli_sock),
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
    let mut child = Command::new("wl-copy")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("failed to spawn wl-copy: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(text.as_bytes())
            .map_err(|e| format!("failed to write wl-copy stdin: {e}"))?;
    }
    let status = child
        .wait()
        .map_err(|e| format!("failed waiting on wl-copy: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("wl-copy exited with non-zero status".into())
    }
}

fn copy_bytes_wayland(mime: &str, bytes: &[u8]) -> Result<(), String> {
    let mut child = Command::new("wl-copy")
        .args(["--type", mime])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("failed to spawn wl-copy: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(bytes)
            .map_err(|e| format!("failed to write image to wl-copy: {e}"))?;
    }
    let status = child
        .wait()
        .map_err(|e| format!("failed waiting on wl-copy: {e}"))?;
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
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("failed to spawn wofi: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes());
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("wofi failed: {e}"))?;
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
    let mut dec = Command::new("cliphist")
        .arg("decode")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cliphist decode failed: {e}"))?;
    if let Some(mut stdin) = dec.stdin.take() {
        let _ = stdin.write_all(selected.as_bytes());
        let _ = stdin.write_all(b"\n");
    }
    let decoded = dec
        .wait_with_output()
        .map_err(|e| format!("cliphist decode wait failed: {e}"))?;
    if !decoded.status.success() {
        return Err("cliphist decode returned error".into());
    }
    // cliphist stores raw bytes; images must be restored with an explicit image MIME,
    // otherwise wl-copy advertises them as text and paste targets receive garbage.
    let mut wl_cmd = Command::new("wl-copy");
    if let Some(mime) = sniff_image_mime(&decoded.stdout) {
        wl_cmd.args(["--type", mime]);
    }
    let mut wl = wl_cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("wl-copy failed: {e}"))?;
    if let Some(mut stdin) = wl.stdin.take() {
        let _ = stdin.write_all(&decoded.stdout);
    }
    let _ = wl.wait();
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
    if let Some(style) = palette
        .get("SIGV_WOFI_STYLE")
        .filter(|p| Path::new(p).is_file())
    {
        let mut selector_args = format!("--style {style}");
        if let Some(conf) = palette
            .get("SIGV_WOFI_CONFIG")
            .filter(|p| Path::new(p).is_file())
        {
            selector_args.push_str(&format!(" --conf {conf}"));
        }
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
}
