//! Interactive BlueZ pairing session for keyboards that need a PIN or passkey.
//!
//! `bluetoothctl pair <mac>` without a registered agent fails when the peer asks for a
//! passkey (`AuthenticationCanceled`). This module drives an interactive `bluetoothctl`
//! session instead, parses the agent prompts (`Confirm passkey 123456 (yes/no):`,
//! `Enter PIN code:`, ...), and lets the settings UI answer them.

use std::io::{Read, Write};
use std::process::{ChildStdout, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

/// What the BlueZ agent currently needs from the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BtPairPrompt {
    /// Session started, waiting for BlueZ to ask for a code.
    Waiting,
    /// The peer wants a numeric/alphanumeric PIN typed on the host.
    Pin,
    /// The peer wants a six-digit passkey typed on the host.
    Passkey,
    /// BlueZ displays a passkey that the user must type on the keyboard (DisplayPasskey).
    DisplayPasskey(String),
    /// BlueZ shows a passkey that must match the value typed on the keyboard.
    Confirm(String),
    /// The peer asks whether this host may use one of its services.
    Authorize(String),
}

#[derive(Debug, PartialEq)]
enum PairEvent {
    Prompt(BtPairPrompt),
    Done { ok: bool, message: String },
}

pub struct PairOutcome {
    pub ok: bool,
    pub message: String,
}

/// Run a full interactive pairing session. Returns after the session ends (success,
/// failure, cancellation, or timeout). `notify` is called from this thread whenever the
/// UI needs to show a prompt.
pub fn run_session(
    program: &str,
    program_args: &[&str],
    mac: &str,
    name: &str,
    input_rx: Receiver<String>,
    notify: impl Fn(BtPairPrompt),
) -> PairOutcome {
    let mut child = match Command::new(program)
        .args(program_args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            return PairOutcome {
                ok: false,
                message: format!("Cannot start bluetoothctl: {err}"),
            };
        }
    };
    let Some(mut stdin) = child.stdin.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return PairOutcome {
            ok: false,
            message: "bluetoothctl stdin unavailable".into(),
        };
    };
    let stdout = child.stdout.take();

    let (event_tx, event_rx) = std::sync::mpsc::channel();
    if let Some(stdout) = stdout {
        thread::spawn(move || read_events(stdout, event_tx));
    }

    for cmd in ["agent on", "default-agent", &format!("pair {mac}")] {
        let _ = writeln!(stdin, "{cmd}");
    }
    let _ = stdin.flush();

    let deadline = Instant::now() + Duration::from_secs(180);
    let mut ok = false;
    let mut cancelled = false;
    let mut awaiting_input = false;
    let mut message = format!("Pairing failed for {name}");
    loop {
        if Instant::now() >= deadline {
            let _ = writeln!(stdin, "cancel");
            let _ = stdin.flush();
            cancelled = true;
            message = format!("Pairing timed out for {name}");
            break;
        }
        match input_rx.try_recv() {
            Ok(answer) if answer == "__cancel__" => {
                let _ = writeln!(stdin, "cancel");
                let _ = stdin.flush();
                cancelled = true;
                message = format!("Pairing cancelled for {name}");
                break;
            }
            Ok(answer) if awaiting_input => {
                let _ = writeln!(stdin, "{}", answer.trim());
                let _ = stdin.flush();
                awaiting_input = false;
            }
            Ok(_) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                let _ = writeln!(stdin, "cancel");
                let _ = stdin.flush();
                cancelled = true;
                message = format!("Pairing cancelled for {name}");
                break;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
        match event_rx.recv_timeout(Duration::from_millis(100)) {
            Ok(PairEvent::Prompt(prompt)) => {
                awaiting_input = !matches!(prompt, BtPairPrompt::DisplayPasskey(_));
                notify(prompt);
            }
            Ok(PairEvent::Done { ok: success, message: done_message }) => {
                ok = success;
                message = done_message;
                break;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                message = format!("BlueZ pairing session ended for {name}");
                break;
            }
        }
    }

    if debug_enabled() {
        eprintln!("[btpair] mac={mac} name={name} ok={ok} message={message}");
    }
    if ok {
        // Trust/connect are issued by the caller after this session exits: `trust` is a
        // D-Bus property write and can still be in flight when bluetoothctl is killed.
        let _ = writeln!(stdin, "quit");
        let _ = stdin.flush();
        thread::sleep(Duration::from_millis(200));
        message = format!("Paired {name}");
    } else {
        let _ = writeln!(stdin, "quit");
        let _ = stdin.flush();
        if cancelled {
            // Give bluetoothctl a short window to dispatch `CancelPairing` over D-Bus
            // before SIGKILL so BlueZ does not remain stuck in `org.bluez.Error.InProgress`.
            thread::sleep(Duration::from_millis(150));
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    PairOutcome { ok, message }
}

fn debug_enabled() -> bool {
    std::env::var_os("SIGV_BT_DEBUG").is_some()
}

/// Drain at least `target_bytes` from `pending` without ever slicing mid UTF-8 codepoint.
fn drain_prefix_utf8_safe(pending: &mut String, target_bytes: usize) {
    if pending.len() <= target_bytes {
        pending.clear();
        return;
    }
    let mut cut = target_bytes;
    while cut < pending.len() && !pending.is_char_boundary(cut) {
        cut += 1;
    }
    pending.drain(..cut);
}

fn read_events(mut stdout: ChildStdout, tx: Sender<PairEvent>) {
    let mut buf = [0u8; 512];
    let mut raw_carry: Vec<u8> = Vec::new();
    let mut ansi_carry = String::new();
    let mut pending = String::new();
    loop {
        match stdout.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                raw_carry.extend_from_slice(&buf[..n]);
                let valid_prefix = decode_utf8_streaming(&mut raw_carry);
                if debug_enabled() {
                    eprintln!("[btpair raw] {valid_prefix:?}");
                }
                ansi_carry.push_str(&valid_prefix);
                let cleaned = strip_ansi_streaming(&mut ansi_carry);
                pending.push_str(&cleaned);
                while let Some(event) = take_event(&mut pending) {
                    let done = matches!(event, PairEvent::Done { .. });
                    if tx.send(event).is_err() || done {
                        return;
                    }
                }
                if pending.len() > 8192 {
                    let excess = pending.len() - 4096;
                    drain_prefix_utf8_safe(&mut pending, excess);
                }
            }
            Err(_) => break,
        }
    }
    if !raw_carry.is_empty() {
        ansi_carry.push_str(&String::from_utf8_lossy(&raw_carry));
    }
    if !ansi_carry.is_empty() {
        pending.push_str(&strip_ansi(&ansi_carry));
    }
    while let Some(event) = take_event(&mut pending) {
        let done = matches!(event, PairEvent::Done { .. });
        if tx.send(event).is_err() || done {
            return;
        }
    }
    let _ = tx.send(PairEvent::Done {
        ok: false,
        message: "BlueZ pairing session ended without a result".into(),
    });
}

fn decode_utf8_streaming(raw: &mut Vec<u8>) -> String {
    let mut out = String::new();
    loop {
        match std::str::from_utf8(raw) {
            Ok(s) => {
                out.push_str(s);
                raw.clear();
                break;
            }
            Err(err) => {
                let valid_up_to = err.valid_up_to();
                if valid_up_to > 0 {
                    out.push_str(
                        std::str::from_utf8(&raw[..valid_up_to]).unwrap_or_default(),
                    );
                    raw.drain(..valid_up_to);
                }
                if let Some(err_len) = err.error_len() {
                    out.push('\u{FFFD}');
                    raw.drain(..err_len);
                } else {
                    // Incomplete multi-byte UTF-8 sequence at chunk boundary: wait for next read.
                    break;
                }
            }
        }
    }
    out
}

/// Pull the first complete agent prompt/result out of the rolling output buffer.
fn take_event(pending: &mut String) -> Option<PairEvent> {
    let mut best: Option<(usize, usize, PairEvent)> = None;
    let mut consider = |start: usize, end: usize, event: PairEvent| {
        if best.as_ref().is_none_or(|(best_start, _, _)| start < *best_start) {
            best = Some((start, end, event));
        }
    };

    for label in ["Passkey: ", "PIN code: "] {
        if let Some(pos) = pending.find(label) {
            let after = pos + label.len();
            let rest = pending.get(after..).unwrap_or_default();
            let digits: String = rest.chars().take_while(|ch| ch.is_ascii_digit()).collect();
            let after_digits = after + digits.len();
            // Wait for a trailing non-digit delimiter (newline/space) or full 6 digits so a
            // partial read like `"Passkey: 3781"` + `"85\n"` is never truncated.
            let has_delimiter = pending
                .get(after_digits..)
                .and_then(|s| s.chars().next())
                .is_some_and(|ch| !ch.is_ascii_digit());
            if (digits.len() >= 4 && has_delimiter) || digits.len() >= 6 {
                consider(
                    pos,
                    after_digits,
                    PairEvent::Prompt(BtPairPrompt::DisplayPasskey(digits)),
                );
            }
        }
    }
    if let Some(pos) = pending.find("Confirm passkey ") {
        let after = pos + "Confirm passkey ".len();
        if let Some(rest) = pending.get(after..)
            && let Some(close) = rest.find("(yes/no)")
        {
            let code = rest[..close].trim();
            if !code.is_empty() && code.chars().all(|ch| ch.is_ascii_digit()) {
                let mut end = after + close + "(yes/no)".len();
                end += usize::from(pending.as_bytes().get(end) == Some(&b':'));
                end += usize::from(pending.as_bytes().get(end) == Some(&b' '));
                consider(pos, end, PairEvent::Prompt(BtPairPrompt::Confirm(code.to_string())));
            }
        }
    }
    for (marker, prompt) in [
        ("Enter PIN code:", BtPairPrompt::Pin),
        ("Enter passkey", BtPairPrompt::Passkey),
    ] {
        if let Some(pos) = pending.find(marker) {
            consider(pos, pos + marker.len(), PairEvent::Prompt(prompt));
        }
    }
    if let Some(pos) = pending.find("Authorize service ")
        && let Some(rest) = pending.get(pos + "Authorize service ".len()..)
        && let Some(close) = rest.find("(yes/no)")
    {
        let service = rest[..close].trim().to_string();
        let mut end = pos + "Authorize service ".len() + close + "(yes/no)".len();
        end += usize::from(pending.as_bytes().get(end) == Some(&b':'));
        end += usize::from(pending.as_bytes().get(end) == Some(&b' '));
        consider(pos, end, PairEvent::Prompt(BtPairPrompt::Authorize(service)));
    }
    if let Some(pos) = pending.find("Accept pairing request?") {
        consider(
            pos,
            pos + "Accept pairing request?".len(),
            PairEvent::Prompt(BtPairPrompt::Authorize("pairing request".into())),
        );
    }
    if let Some(pos) = pending.find("Pairing successful") {
        consider(
            pos,
            pos + "Pairing successful".len(),
            PairEvent::Done { ok: true, message: "Pairing successful".into() },
        );
    }
    for marker in [
        "Failed to pair",
        "AuthenticationCanceled",
        "AuthenticationFailed",
        "AuthenticationRejected",
        "AuthenticationTimeout",
        "AlreadyExists",
        "Already Paired",
        "org.bluez.Error.InProgress",
        "ConnectionAttemptFailed",
        "not available",
        "No default controller available",
        "Failed to register agent",
    ] {
        if let Some(pos) = pending.find(marker) {
            consider(
                pos,
                pos + marker.len(),
                PairEvent::Done { ok: false, message: format!("BlueZ: {marker}") },
            );
        }
    }

    let (_, end, event) = best?;
    pending.drain(..end);
    Some(event)
}

/// Strip completed ANSI escape sequences while holding any incomplete trailing escape sequence
/// inside `carry` until the next read chunk arrives.
fn strip_ansi_streaming(carry: &mut String) -> String {
    let bytes = carry.as_bytes();
    let mut out = String::with_capacity(bytes.len());
    let mut i = 0;
    let mut keep_from: Option<usize> = None;
    while i < bytes.len() {
        if bytes[i] == 0x1b {
            if i + 1 >= bytes.len() {
                keep_from = Some(i);
                break;
            }
            match bytes[i + 1] {
                b'[' => {
                    let mut j = i + 2;
                    let mut finished = false;
                    while j < bytes.len() {
                        if (0x40..=0x7e).contains(&bytes[j]) {
                            finished = true;
                            j += 1;
                            break;
                        }
                        j += 1;
                    }
                    if !finished {
                        keep_from = Some(i);
                        break;
                    }
                    i = j;
                }
                b']' => {
                    let mut j = i + 2;
                    let mut finished = false;
                    while j < bytes.len() {
                        if bytes[j] == 0x07 {
                            finished = true;
                            j += 1;
                            break;
                        }
                        j += 1;
                    }
                    if !finished {
                        keep_from = Some(i);
                        break;
                    }
                    i = j;
                }
                _ => {
                    i += 2;
                }
            }
        } else {
            let ch = carry[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    if let Some(start) = keep_from {
        carry.drain(..start);
    } else {
        carry.clear();
    }
    out
}

fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' {
            match chars.peek() {
                Some('[') => {
                    chars.next();
                    for next in chars.by_ref() {
                        if ('@'..='~').contains(&next) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    for next in chars.by_ref() {
                        if next == '\u{7}' {
                            break;
                        }
                    }
                }
                _ => {}
            }
        } else {
            out.push(ch);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::mpsc;

    #[test]
    fn parses_agent_prompts_across_chunks() {
        let mut pending = String::new();
        pending.push_str("\u{1b}[0;94m[agent]\u{1b}[0m Confirm passkey 123");
        assert!(take_event(&mut pending).is_none());
        pending.push_str("456 (yes/no): ");
        assert_eq!(
            take_event(&mut pending),
            Some(PairEvent::Prompt(BtPairPrompt::Confirm("123456".into())))
        );
        assert!(pending.is_empty());

        pending.push_str("Enter PIN code: ");
        assert_eq!(
            take_event(&mut pending),
            Some(PairEvent::Prompt(BtPairPrompt::Pin))
        );

        pending.push_str("Authorize service 0000110b (yes/no): ");
        assert_eq!(
            take_event(&mut pending),
            Some(PairEvent::Prompt(BtPairPrompt::Authorize("0000110b".into())))
        );

        pending.push_str("[agent] Passkey: 378185\n");
        assert_eq!(
            take_event(&mut pending),
            Some(PairEvent::Prompt(BtPairPrompt::DisplayPasskey("378185".into())))
        );

        pending.push_str("Pairing successful\n");
        assert!(matches!(
            take_event(&mut pending),
            Some(PairEvent::Done { ok: true, .. })
        ));
    }

    #[test]
    fn display_passkey_completes_without_host_input() {
        let dir = std::env::temp_dir().join(format!("sigv-bt-display-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create fake bin dir");
        let bin = dir.join("fake-bluetoothctl");
        std::fs::write(
            &bin,
            "#!/bin/sh\n             read a\nread b\nread c\n             printf '[agent] Passkey: 378185\n'\n             sleep 1\n             printf 'Pairing successful\n'\n",
        )
        .expect("write fake bluetoothctl");
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755))
            .expect("chmod fake bluetoothctl");

        let (prompt_tx, prompt_rx) = mpsc::channel();
        let (_input_tx, input_rx) = mpsc::channel();
        let bin_path = bin.to_string_lossy().into_owned();
        let handle = thread::spawn(move || {
            run_session(&bin_path, &[], "AA:BB:CC:DD:EE:FF", "Test Keyboard", input_rx, move |prompt| {
                let _ = prompt_tx.send(prompt);
            })
        });

        let prompt = prompt_rx.recv_timeout(Duration::from_secs(5)).expect("prompt");
        assert_eq!(prompt, BtPairPrompt::DisplayPasskey("378185".into()));
        let outcome = handle.join().expect("pairing thread");
        assert!(outcome.ok, "{}", outcome.message);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn drives_confirm_passkey_against_fake_bluetoothctl() {
        let dir = std::env::temp_dir().join(format!("sigv-bt-pair-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create fake bin dir");
        let bin = dir.join("fake-bluetoothctl");
        std::fs::write(
            &bin,
            "#!/bin/sh\n\
             read a\nread b\nread c\n\
             printf 'Confirm passkey 123456 (yes/no): '\n\
             read answer\n\
             printf 'Pairing successful\\n'\n",
        )
        .expect("write fake bluetoothctl");
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755))
            .expect("chmod fake bluetoothctl");

        let (prompt_tx, prompt_rx) = mpsc::channel();
        let (input_tx, input_rx) = mpsc::channel();
        let bin_path = bin.to_string_lossy().into_owned();
        let handle = thread::spawn(move || {
            run_session(&bin_path, &[], "AA:BB:CC:DD:EE:FF", "Test Keyboard", input_rx, move |prompt| {
                let _ = prompt_tx.send(prompt);
            })
        });

        let prompt = prompt_rx.recv_timeout(Duration::from_secs(5)).expect("prompt");
        assert_eq!(prompt, BtPairPrompt::Confirm("123456".into()));
        input_tx.send("yes".into()).expect("answer prompt");

        let outcome = handle.join().expect("pairing thread");
        assert!(outcome.ok, "{}", outcome.message);
        assert_eq!(outcome.message, "Paired Test Keyboard");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn utf8_buffer_trim_and_split_passkey_and_ansi_never_panic_or_truncate() {
        // Multi-byte UTF-8 crossing byte 4096 must never panic when trimming.
        let mut buf = "设备名称’".repeat(900); // 13,500 bytes, multi-byte chars everywhere
        assert!(buf.len() > 8192);
        let excess = buf.len() - 4096;
        drain_prefix_utf8_safe(&mut buf, excess);
        assert!(buf.len() <= 4096);

        // Split DisplayPasskey across chunks must wait for delimiter or 6 digits.
        let mut pending = String::from("[agent] Passkey: 3781");
        assert!(take_event(&mut pending).is_none());
        pending.push_str("85\n");
        assert_eq!(
            take_event(&mut pending),
            Some(PairEvent::Prompt(BtPairPrompt::DisplayPasskey("378185".into())))
        );

        // Split ANSI escape across two chunks must be cleanly stripped.
        let mut ansi_carry = String::from("hello\u{1b}");
        assert_eq!(strip_ansi_streaming(&mut ansi_carry), "hello");
        ansi_carry.push_str("[0;94m world");
        assert_eq!(strip_ansi_streaming(&mut ansi_carry), " world");

        // Error markers terminate promptly.
        let mut err_buf = String::from("Failed: org.bluez.Error.InProgress\n");
        assert!(matches!(
            take_event(&mut err_buf),
            Some(PairEvent::Done { ok: false, .. })
        ));
    }
}
