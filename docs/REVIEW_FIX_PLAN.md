# SIGV v0.1.3 Code Review & Remediation Plan (Wave 1 → Wave 3)

> **Baseline audited:** `v0.1.3` (`9ce5aff`) on Arch Linux + Niri 26.04 (AMD CPU + AMD Radeon iGPU laptop).
> **Purpose:** Durable engineering tracker for all verified defects from the post-S4 code review and live hardware daily-driver testing. Safe to resume across sessions / `/compact`.

---

## Wave 1 — Critical Daily-Driver & P0 Fixes (`v0.1.4`)

### W1.1 `[P0]` Suspend/Resume Battery Loss (`N/A`), Broken Lid Policy, & Delayed Recovery
- **Files:** `crates/sigv-sys/src/bus.rs`, `crates/sigv-daemon/src/main.rs`
- **Root causes:**
  1. `bus.rs`: `PrepareForSleep` ignores its `going_to_sleep: bool` payload — fires `RefreshMask::ALL` while freezing (`true`) and only once at `t=0ms` on resume (`false`) with zero delayed reconciliation.
  2. `bus.rs`: `read_upower(...).await.unwrap_or_else(BatterySnapshot::absent)` conflates transient D-Bus timeouts/resume stalls with "desktop without battery", overwriting valid battery state with `present=false, on_battery=false, lid_closed=false`.
  3. `bus.rs`: `read_upower` reads `DisplayDevice.Percentage?` *before* `LidIsClosed` (coupling lid sensing to battery availability) and never reads/subscribes to `org.freedesktop.login1.Manager.LidClosed`, even though `sigv-daemon` holds logind's `handle-lid-switch` block inhibitor.
  4. `bus.rs`: Missing system-bus signal subscriptions for `org.freedesktop.login1` `PropertiesChanged`, `org.freedesktop.UPower` `DeviceAdded`/`DeviceRemoved`, and `org.freedesktop.DBus` `NameOwnerChanged`; `hw_stream` silently swallows errors into `pending()`.
  5. `main.rs`: Edge-triggered `evaluate_lid_sleep_policy` stays wedged if `last_lid_closed` remains `Some(true)` across suspend/resume.
- **Fix:**
  - Deserialize `PrepareForSleep(bool)`: ignore `true`; on `false` (resume), trigger an immediate refresh plus two bounded delayed reconciles (`1200ms` and `3500ms`) via `SysCommand::RefreshAll` (Zero-Idle: one-shot timers only on resume).
  - Switch `read_upower` to `Properties.GetAll` + explicit `UpowerReadError` (`Transient` vs `Absent`): keep previous `BatterySnapshot` on transient error and schedule a bounded retry; only clear to `absent()` when UPower explicitly confirms `IsPresent == false` (or `Type == 0` / `UnknownObject`) and schedule a single follow-up check if transitioning from `present -> absent` right after resume.
  - Decouple lid state from `DisplayDevice`: read `org.freedesktop.login1.Manager.LidClosed` (primary) with `org.freedesktop.UPower.LidIsClosed` fallback, subscribe to `org.freedesktop.login1` `PropertiesChanged` + `UPower` `DeviceAdded`/`DeviceRemoved` + system `NameOwnerChanged`, and log/recover `hw_stream` errors instead of `pending()`.
  - Reset `lock_suspend_at` on lock-screen keyboard/pointer activity and on resume.
  - Add unit tests for `PrepareForSleep(true/false)` classification, transient-error preservation, and lid-vs-battery independence.

### W1.2 `[P1]` Media-Deferred Sleep Waits Forever on Paused / Unplayable Media
- **Files:** `crates/sigv-sys/src/bus.rs`, `crates/sigv-sys/src/lib.rs`, `crates/sigv-daemon/src/main.rs`
- **Root causes:**
  1. `bus.rs`: `read_mpris` only checks `PlaybackStatus == "Playing"`. Browsers (Firefox/Zen/Chromium) frequently leave stalled/errored/unplayable tabs at `PlaybackStatus = "Playing"` with `Rate == 0.0`, empty title, or frozen `Position`, or with a corked/absent audio stream.
  2. `main.rs`: `evaluate_lid_sleep_policy` trusts `sys.media.status == PlaybackStatus::Playing` indefinitely once `pending_media_suspend = true` with no progress check or playback liveness probe.
- **Fix:**
  - Read MPRIS2 `Rate` (default `1.0`) in `read_mpris`; treat `Rate <= 0.01` as not actively playing (`MediaSnapshot.playback_rate`).
  - While `pending_media_suspend == true` and lid is closed, schedule a lightweight check (e.g. every 10s, **only** while lid is closed & media suspend is pending — strictly Zero-Idle otherwise) that sends `SysCommand::RefreshMedia` and verifies whether playback is actually alive:
    - MPRIS reports `Playing` with `rate > 0.01` AND either `position_us` advanced since the previous check OR PipeWire reports an active `RUNNING` audio sink-input (`pactl list short sink-inputs` / `wpctl`).
    - If media is paused/stopped, unplayable/stalled (`position_us` unchanged across two consecutive checks with no active audio stream), suspend promptly instead of keeping the laptop awake forever.
  - Unit tests covering stalled/unplayable media and normal advancing playback.

### W1.3 `[P1]` Dynamic Bar & Control Battery Icon + Bar Status Icons + Dashboard AC/LAN Labels
- **Files:** `crates/sigv-daemon/src/bar.rs`, `crates/sigv-daemon/src/control.rs`, `crates/sigv-daemon/src/dashboard.rs`
- **Root causes:**
  - Static `ICON_BAT_SVG` hardcoded at ~65% fill in both `bar.rs` and `control.rs`.
  - No low-battery warning color (`<= 20%` discharging -> `sig_tertiary`), no charging visual indicator on the icon (especially invisible on vertical bar where no `%` text is shown).
  - `bar.rs` volume icon stays unmuted even when `muted == true`; vertical bar Wi-Fi ignores disabled state; `dashboard.rs` prints `80% · BAT` when plugged in at charge cap (`!charging && !on_battery`) and `"Offline"` on Wired LAN with Wi-Fi off.
- **Fix:**
  - Build a shared pure-Quad `canvas(...)` dynamic battery indicator (0px architectural geometry, zero SVG atlas churn, crisp on fractional scales): 1px shell + terminal cap + proportional fill (`0..=100%`) + charging accent (`sig_vivid` + bolt/cutout) + low-battery alert (`sig_tertiary` at `<= 20%` on battery). Use in horizontal bar, vertical bar, and `control.rs` header.
  - Switch `bar.rs` volume icon to `ICON_MUTE_SVG` when `muted || volume_pct == 0`; fix vertical bar Wi-Fi dimming; fix `dashboard.rs` `AC` / `Wired LAN` labels.

### W1.4 `[P1]` Idle Dim at 1% Brightness Jumps to ~14% on Mouse Move
- **File:** `contrib/niri/sigv-idle`
- **Root cause:** `dim_now()` exits early when `current <= 1` (or `inhibited`) without calling `brightnessctl --save`, but `restore_now()` unconditionally calls `brightnessctl --restore`, restoring an old saved brightness from hours earlier. Also fresh installs with no `power.toml` defaulted to `DIM=0`, `LOCK=0`, `lock_on_sleep=false` (disabling auto-lock completely), and `read_secs` merged inline comment digits.
- **Fix:**
  - Store a runtime dim-state marker (`${XDG_RUNTIME_DIR:-/tmp/sigv-$UID}/sigv/idle-dimmed`) ONLY when `dim_now()` actually lowers brightness (recording the dimmed target `%`).
  - `restore_now()` does nothing if the marker is absent, removes the marker, and skips restoring if current brightness no longer matches the dimmed target (respecting manual brightness adjustments).
  - Fix defaults when `power.toml` is missing (`DIM=180`, `LOCK=300`, `lock_on_sleep=true`), strip `#` comments before reading numbers, resolve `sigv` via `PATH` + sibling dir fallback, and safely pass `$SELF` without single-quote injection.

### W1.5 `[P0/P1]` Settings VRR Persistence + Security + Bluetooth Pairing Fixes
- **Files:** `crates/sigv-sys/src/settings_sys.rs`, `crates/sigv-settings/src/btpair.rs`, `crates/sigv-settings/src/state.rs`, `crates/sigv-settings/src/ui.rs`
- **Fixes:**
  1. **VRR & display KDL persistence (`state.rs`, `ui.rs`):**
     - Guard mock display fallback with `displays_live: bool` so failed `niri msg` probes never clobber real `config.kdl`.
     - Auto-save `config.kdl` (atomically via unique temp file + rename) on `disp:vrr:*`, `disp:mode:*`, `disp:transform:*`, and `disp:pos:*`, matching `disp:scale:*`.
     - Preserve persisted `vrr_mode` (`on` vs `on-demand` vs `off`) from `config.kdl`'s `sigv-outputs` block when `discover_displays()` runs, so `on-demand` isn't wiped back to `off` when idle.
     - Fix Inspector KDL diff preview (`variable-refresh-rate on-demand=true` / `variable-refresh-rate`).
  2. **`[P0 SECURITY]` `set_battery_charge_threshold` (`settings_sys.rs:1029-1052`):**
     - Canonicalize path, verify it is under `/sys/devices/` or `/sys/class/power_supply/`, reject `..`, verify exact filename (`charge_control_end_threshold` or `charge_stop_threshold`), and run `pkexec` with a timeout (avoiding arbitrary `sh -c` file redirection).
  3. **`[P0 CRASH + P1]` `btpair.rs` & `state.rs`:**
     - Fix UTF-8 char-boundary panic in `pending.drain(..4096)` (use `floor_char_boundary` / line-oriented UTF-8 byte buffer) and cross-chunk ANSI stripping.
     - Require a trailing non-digit/newline delimiter before emitting `DisplayPasskey` so 6-digit passkeys are never truncated to 4–5 digits.
     - Move `bt_pair` and `weather_focus` `Keysym::Escape` handling *above* the early `return false` in `state.rs:3557-3579`, and gate `bt_pair` key capture to `DomainId::Bluetooth` (or explicit modal focus) so other tabs aren't hijacked.
     - Recognize BlueZ failure/legacy markers (`AlreadyExists`, `InProgress`, `not available`, `PIN code:`), wait briefly before `SIGKILL` on cancel so `cancel` reaches BlueZ, don't freeze `event_rx` while waiting for user input, and surface `trust`/`connect` errors instead of `let _ =`.

### W1.6 `[P0/P1]` Installer & Uninstaller Fixes
- **Files:** `contrib/install/install.sh`, `contrib/install/uninstall.sh`, `contrib/install/update.sh`
- **Fixes:**
  - `install.sh --update`: preserve existing manifest `package_installed`, `config_*`, `generated`, and NiriMod records when updating payload instead of truncating them away; record NiriMod files; fail closed (or require explicit `--allow-unverified`) if `sha256sums.txt` download fails; honor `--sha256` with `--bundle`.
  - `uninstall.sh`: call `stop_sigv_processes` *before* deleting `$PREFIX/bin/sigv`; fix `--remove-deps` (`LC_ALL=C pacman -Qi` treating `None` as unrequired); only require `sudo` when `--remove-deps` or `--remove-session` is set; validate `safe_path` against `..`.

---

## Wave 2 — Zero-Idle Enforcement, Lock-Screen Hardening, & Render Stability

### W2.1 `[P1]` Enforce True Zero-Idle GPU Budget
- **Files:** `crates/sigv-daemon/src/main.rs`, `crates/sigv-render/src/wayland.rs`, `crates/sigv-ipc/src/lib.rs`, `crates/sigv-render/src/gpu.rs`
- **Tasks:**
  - Decouple agenda 1Hz telemetry dirtiness from `st.dirty` so `sigv-bar` is NEVER repainted when only `sigv-widget-agenda` telemetry updates (and consider making widget telemetry refresh configurable or paused when idle).
  - Return `bool` from `NiriSharedState::apply_event()` and only invoke `on_event()` when compositor snapshot actually changed.
  - Cache `HardwarePolicy` once on daemon startup instead of calling `HardwarePolicy::from_env()` in every `tick()`.
  - Reuse a persistent growable vertex buffer in `GpuContext` instead of `device.create_buffer` every frame; log selected GPU adapter name at startup (verify AMD Radeon iGPU / `IntegratedGpu`, not dGPU).
  - Run live `amdgpu_top` (or `/sys/class/drm/card*/device/gpu_busy_percent`) + `powertop` verification on empty & occluded workspaces and record results in `docs/S4.md`.

### W2.2 `[P1]` Lock-Screen Protocol, Security, & Sleep Synchronization
- **Files:** `crates/sigv-render/src/wayland.rs`, `crates/sigv-render/src/session_lock.rs`, `crates/sigv-daemon/src/lock.rs`, `crates/sigv-daemon/src/main.rs`, `crates/sigv-sys/src/bus.rs`
- **Tasks:**
  - `SessionLockHandler::finished`: destroy lock surfaces without calling `unlock_and_destroy` (fix `invalid_unlock` Wayland protocol error).
  - Gate `SIGV_ISOLATED` dev password behind `#[cfg(debug_assertions)]` or explicit opt-in build feature (never in production release binaries).
  - Resolve username from real UID (`/etc/passwd` / `id -un`) instead of `$USER` fallback `"user"`.
  - Fix `Escape` during `verifying` leaving `auth_in_flight` stuck; add timeout to `unix_chkpwd` (or migrate to real PAM); zeroize passphrase buffers on clear/drop.
  - Hold a `logind` `sleep` `delay` inhibitor FD so `PrepareForSleep(true)` waits for `ext-session-lock-v1.locked` + first frame commit before releasing the FD to let the kernel suspend (eliminates desktop flash on resume).
  - Suppress captive-portal browser launch while locked and validate `http://` / `https://` URI scheme.

### W2.3 `[P1]` Render & Lifecycle Reliability
- **Files:** `crates/sigv-render/src/atlas.rs`, `crates/sigv-render/src/gpu.rs`, `crates/sigv-render/src/wayland.rs`, `crates/sigv-daemon/src/launcher.rs`, `crates/sigv-daemon/src/media.rs`, `crates/sigv-daemon/src/ecosystem_bridge.rs`, `crates/sigv-daemon/src/main.rs`
- **Tasks:**
  - Fix mid-frame color atlas reset corruption (detect reset before building draw list or re-encode frame; clear color entries in `glyph_cache` on every color atlas reset; move full-screen `lock-wall:*` out of the shared 2048×2048 glyph/icon atlas).
  - Acquire `zwlr_gamma_control_v1` lazily ONLY when Night Light actually activates, and call `control.destroy()` on `output_destroyed` and when Night Light turns off.
  - Recreate `bar_layer` on surviving outputs instead of stopping `sigv-daemon` when `LayerShellHandler::closed` fires on `bar_layer`.
  - Replace `launcher.rs` `sh -c "nohup ... &"` with proper freedesktop `Exec=` tokenizer + direct `Command::new` spawn + reaper (eliminate shell injection, broken quoting, and zombie leaks across `launcher.rs`, `main.rs`, `state.rs`).
  - Move album art decoding / chroma extraction off the Wayland main thread (`media.rs`) and `gsettings` calls off `state.lock()` (`ecosystem_bridge.rs`, stopping forced overwrite of user `gtk-theme`).
  - Add `flock` single-instance lock in `sigv-daemon` (fixing restart socket race), align `sigv reload` with `ConfigWatcher`, and add timeouts to CLI/Niri/Settings IPC sockets.

### W2.4 `[P1]` `sigv-config`, `sigv-sys`, & `sigv-cli` Reliability
- **Files:** `crates/sigv-config/src/lib.rs`, `crates/sigv-sys/src/settings_sys.rs`, `crates/sigv-sys/src/audio.rs`, `crates/sigv-sys/src/dbusmenu.rs`, `crates/sigv-sys/src/proc_metrics.rs`, `crates/sigv-cli/src/tools.rs`, `crates/sigv-cli/src/doctor.rs`
- **Tasks:**
  - Fix KDL comment stripping (`//` inside strings like `"https://..."`, `/* ... */`, `/-` blocks, NiriMod-normalized `sigv-input.kdl` include); use unique `.tmp.<pid>` + `fsync` in `save_file_atomic`; retry `EINTR` and drop `WatchMask::CREATE` in `ConfigWatcher`.
  - Set `LC_ALL=C` on all `nmcli`/`pactl`/`wpctl`/`pacman` subprocesses; eliminate plaintext Wi-Fi password in argv (`nmcli --ask` / D-Bus / connection file) and add `--` separators + command timeouts everywhere.
  - Bound `dbusmenu` D-Bus timeouts and move fetches off `bus.rs`'s critical path; reuse system D-Bus connection in `audio.rs` and add timeouts; fix `proc_metrics.rs` KVM guest double-counting.
  - Fix `sigv doctor` activatable D-Bus / stale socket false positives; fix `tools.rs` `rofimoji` quoting, >64KiB stdin pipe writer thread, `swappy` lock lifecycle, and `flock`-based `ToolLock`.

---

## Wave 3 — Architectural Upgrades (Remove CLI Shell-Out Fragility & Helper Hardening)

### W3.1 Native `zbus` Bluetooth Management & Agent
- Replace O(N) `bluetoothctl show/devices/info` subprocess loops in `settings_sys.rs` with a single `org.freedesktop.DBus.ObjectManager.GetManagedObjects()` call (~2ms).
- Replace `stdbuf` + `bluetoothctl` stdin/stdout scraping in `btpair.rs` with a native `org.bluez.Agent1` D-Bus object in `sigv-sys`.
- Upgrade `sigv-bt-keyboard` to match BLE HID UUID `00001812` in addition to `Icon:` and avoid 38s sequential blocking on offline devices.

### W3.2 `sigv-idle` Live Reload & Packaging Consistency
- Trigger `sigv-idle` reload/restart when `power.toml` changes (or integrate `ext-idle-notify-v1` directly into `sigv-daemon` as originally preferred in `docs/S4.md` item 9!).
- Align `sigv-session.kdl`, `sigv-daemon.service`, `install-nirimod.sh`, `sigv-nirimod` (handle atomic-rename saves without losing edits), and `dev/refresh-shell.sh`.
- Fix `install.sh` Qt platform theme selection on non-KDE hosts (`qt6ct` vs `kde`).

### W3.3 Notifications Spec & Python Helpers Hardening
- Implement `ActionInvoked` & `NotificationClosed` D-Bus signals in `crates/sigv-sys/src/notifications.rs`.
- `helpers/agenda_local.py`: track `BEGIN:VALARM ... END:VALARM` depth, support `TZID` via `zoneinfo`, remove `max_iters=2000` drop on old daily `RRULE`s, move network/CalDAV I/O off the IPC reader thread, cap `file://` read size.
- `helpers/weather_openmeteo.py` & `helpers/sigv_helper.py`: fix startup double-fetch, guard JSON `null` values, retry sooner after boot offline failure, fix `Event` lost-wakeup race and thread-safe `close()`.
- Either implement real MPRIS2 lyrics in `helpers/lyrics_widget.py` or exclude the static stub from release bundles.

---

## Progress Log

- **2026-12-13:** Full audit completed; remediation plan locked in `docs/REVIEW_FIX_PLAN.md`.
- **2026-12-13 (Wave 1 complete):** W1.1–W1.6 implemented and verified (`cargo +stable clippy --workspace --all-targets --offline -- -D warnings` clean; all workspace unit tests + 10 new regression tests passing; `bash -n` and `sigv-idle` 4-case dim/restore + manifest merge tests passing). Ready for live Niri verification & Wave 2.
- **2026-12-13 (Wave 1.5 — Live MPRIS2 / `sigv-media` hotfix):** Diagnosed live Zen Browser + `sigv-media` desync (YouTube paused at `03:22` while `sigv-media` stayed `PLAYING`, drifted to `03:31`, ran flat-zero FFT + bar marquee, and later snapped back to `PAUSED 03:22`). Fixed 7 root causes across `sigv-sys` (`bus.rs`, `lib.rs`) and `sigv-daemon` (`media.rs`, `spectrum.rs`, `main.rs`, `bar.rs`, `dashboard.rs`, `widgets.rs`): delayed one-shot MPRIS reconcile after async player commands, live `Position` read for `Seek` fallback, narrowed session-bus `PropertiesChanged` rules + filtered `NameOwnerChanged(":1.*")` + non-fatal `sess_stream` error recovery, `RefreshMedia` on panel open, strictly open-and-playing 2.5s MPRIS sync + `position_frozen` + `rate_milli` interpolation guard, Play/Pause icon decoupled from `fft_enabled`, stuck `local_seek_override` + throttled drag flush, unified `sigv-bar` progress rail, and `parec` restart recovery in `LiveSpectrumCapture`. Verified with `cargo +stable clippy --workspace --all-targets --offline -- -D warnings` (0 warnings) and `cargo +stable test --workspace --offline` (all 154 tests passed, including 5 new media regression tests).
- **2026-12-13 (Wave 2 complete):** W2.1–W2.4 fully implemented and verified across all 9 crates (`cargo +stable clippy --workspace --all-targets --offline -- -D warnings` clean; `cargo +stable test --workspace --offline` 167/167 passed):
  - **W2.1 (Zero-Idle GPU):** Niri `apply_event` diff-gating (0Hz on untracked/no-op events) + 2s RPC/ack timeouts; GPU adapter logging + persistent growable `instance_buffer` in `sigv-render/src/gpu.rs`; decoupled `dirty_overlays` + `ControlController::tick_split` so 1Hz agenda/dashboard/control ticks never repaint `sigv-bar`.
  - **W2.2 (Lock-screen & sleep sync):** `ActiveSessionLock::teardown_without_unlock()` + `locked_ack` guard + `on_lock_frame_committed()` hook; `logind` `sleep` `delay` inhibitor FD (1500ms safety cap + auto re-arm on resume) synchronized with first committed lock frame; `SIGV_ISOLATED` dev password gated under `#[cfg(debug_assertions)]`; safe-Rust `zeroize_string` on passphrase clear/cancel/drop; monotonic `auth_gen` fixing `Escape` during `verifying`; 5s kill+reap timeout on `unix_chkpwd`; real UID/passwd username resolution; strict `http://`/`https://` + non-empty host captive-portal URI validation and lock-state launch suppression.
  - **W2.3 (Render/atlas/gamma/launcher/IPC):** Mid-frame atlas-reset 2-pass re-encode + full color/mask `glyph_cache` invalidation + dedicated `backdrop_tex` (binding 6, `mode == 4u`) for full-screen `lock-wall:*`; strictly lazy `zwlr_gamma_control_v1` acquisition with `destroy()` on `output_destroyed`, `6500K` settle, and drop; `bar_layer` recreation instead of daemon exit on monitor unplug; Freedesktop `Exec=` tokenizer (`parse_desktop_exec`) + direct `Command::new` spawn + reaper replacing `sh -c "nohup ... &"`; background `gsettings` without overwriting `gtk-theme`; async album art decoding/chroma extraction (`media.rs`); `flock` single-instance `daemon.lock`, unified `apply_reloaded_config`, and 2s IPC socket timeouts.
  - **W2.4 (`sigv-config`/`sigv-sys`/`sigv-cli`):** Full KDL scanner (string-safe `//`, raw strings, nested `/* */`, `/-` slashdash, NiriMod `include "sigv-input.kdl" optional=true`), unique `.tmp.<pid>.<seq>` + `sync_all()`, `ConfigWatcher` `EINTR` retry & no `WatchMask::CREATE`; `proc_metrics` KVM `guest`/`guest_nice` double-count fix; `LC_ALL=C` + timeouts + `--` everywhere in `settings_sys.rs`/`audio.rs`, D-Bus `AddAndActivateConnection` + `0600` ephemeral `passwd-file` fallback eliminating plaintext Wi-Fi passwords from argv, reused system D-Bus connection for backlight drags; bounded `dbusmenu` timeouts + off-loop async tray menu worker with request sequencing; `flock` `ToolLock` (with explicit `unlock()` on `Drop`), `shlex`-quoted `rofimoji` `--selector-args`, >64KiB stdin writer thread, `swappy` pre-launch lock release, and `sigv doctor` exact active-vs-activatable `busctl` parsing + live `CliRequest::Ping` probe.
- **2026-12-13 (Wave 2.5 — Bidirectional Control <-> Settings sync & lid-suspend polish):** Fixed Control Center <-> Settings desync and hardened live lid-close suspend (`clippy -D warnings` clean; 169/169 tests passed): narrowed system-bus `NameOwnerChanged` to the 6 tracked daemons (preventing 64-slot `MessageStream` overflow drops on `nmcli`/`bluetoothctl` bursts), added redundant `arg0` `PropertiesChanged` rules + match/Suspend error logging, added kernel `/proc/acpi/button/lid/*/state` priority read in `read_lid_closed`, skipped `power-off-monitors` before immediate `SystemSuspend` so lock-frame commit releases `sleep_delay_fd` without 1.5s stall, added `CliRequest::RefreshHardware` / `SysCommand::RefreshHardware` so `sigv-settings` mutations immediately sync `sigv-daemon`, added `ConfigWatcher` + `__sync_hw:<domain>` live reload in `sigv-settings`, and moved `daemon.lock` ahead of D-Bus/Niri startup.
- **2026-12-13 (Wave 2.6 — Root-cause fix for `zbus 5` 64-slot `MessageStream` <-> `call_method` self-deadlock):** Live `daemon.log` showed repeated `[sigv-sys] SetWifiEnabled / SetBluetoothPowered D-Bus error: I/O error: timed out` and Control Center freezing with delayed radio toggles. Reproduced and proved in sandbox on `dbus-run-session`: in `zbus 5`, `MessageStream::from(conn)` attaches a 64-slot non-overflowing backpressure channel to `conn`'s `socket_reader`, so sharing one `Connection` between `MessageStream` and `call_method` permanently deadlocks every RPC as soon as 64 signals queue (e.g. nearby BLE RSSI/NM AP beacons). Fixed at the architectural root in `crates/sigv-sys/src/bus.rs` (`clippy -D warnings` clean; 170/170 tests passed): separated RPC-only connections (zero `MessageStream`s attached) from dedicated signal-only connections drained continuously on zero-RPC background threads into coalesced `PendingSignals`, filtered out high-frequency BlueZ `RSSI`/`ManufacturerData`/NM `AccessPoint` beacon chatter, moved `nmcli`/`bluetoothctl` fallbacks off `run_bus_loop`, logged BlueZ `GetManagedObjects` errors, and added `net_resync_pending`/`bt_resync_pending` in `sigv-settings` so mid-scan `activated` transitions immediately update `SAVED` -> `CONNECTED`.
- **2026-12-13 (Wave 3 complete):** W3.1–W3.3 implemented and verified (`cargo +stable clippy --workspace --all-targets --offline -- -D warnings` clean; `dbus-run-session -- cargo +stable test --workspace --offline` 168/168 passed; `cargo +stable check --locked --offline` clean; `bash -n`/`sh -n` + live `sigv-idle --reload` / `sigv-nirimod` atomic-sync / `sigv-bt-keyboard` BLE HID smoke tests + Python helper unit tests all passing):
  - **W3.1 (Native `zbus` BlueZ & `Agent1`):** Added `crates/sigv-sys/src/bluez.rs` replacing O(N) `bluetoothctl show/devices/info` subprocesses and `stdbuf` + `bluetoothctl` stdout scraping with single-RPC `ObjectManager.GetManagedObjects()`, native `Adapter1`/`Device1` D-Bus mutations, BLE `Icon`/`Appearance` decoding (so BLE HID mice like `LOGI M240` label as `MOUSE`), and a dedicated `org.bluez.Agent1` D-Bus object verified end-to-end on `dbus-run-session`; upgraded `contrib/niri/sigv-bt-keyboard` to match BLE HID `00001812` / Classic HID `00001124` + `Paired: yes` and connect offline devices concurrently with bounded timeouts; cleaned unused `thiserror` from `sigv-sys`.
  - **W3.2 (`sigv-idle` live reload & packaging consistency):** Upgraded `contrib/niri/sigv-idle` to a Zero-Idle `flock` + `SIGUSR1`/`--reload`/`--restart` supervisor using `setsid -f` (avoiding `nohup`'s `SIGHUP=SIG_IGN` trap mask, with legacy `swayidle` migration) and wired `sigv-daemon` `apply_reloaded_config` + `dev/refresh-shell.sh` to install and hot-reload/restart `sigv-idle` whenever `power.toml` idle settings change; added `include optional=true "sigv-input.kdl"` to `sigv-session.kdl`; fixed `sigv-daemon.service` `PATH` resolution (`~/.local/bin` + `/usr/bin`), `install-nirimod.sh` `--prefix PATH` parser, `sigv-nirimod` atomic-rename save sync + `PKGBUILD` checksum, and `install.sh` non-KDE `qt6ct` platform theme selection (`qt6ct` package, `QT_QPA_PLATFORMTHEME=qt6ct`, default `qt6ct.conf`, and fresh `config.kdl` patching).
  - **W3.3 (Notifications D-Bus spec, Python helpers, & media missing-position guard):** Implemented `ActionInvoked(id, action_key)` and `NotificationClosed(id, reason)` (`Expired=1`, `DismissedByUser=2`, `ClosedByCall=3`, `Undefined=4`) D-Bus signals in `crates/sigv-sys/src/notifications.rs` (zero-poll async dispatch, verified live on `dbus-run-session`) and wired all expire/dismiss/action/clear/evict paths in `sigv-daemon`; added `MediaSnapshot.position_missing`, zero-position stall detection, and a 4s client interpolation cap in `sigv-sys`/`sigv-daemon` so `sigv-media` never walks on its own when MPRIS lacks or stalls `Position`; hardened `helpers/sigv_helper.py` (`Condition`-protected wake flag fixing lost-wakeup race, thread-safe `close()`), `helpers/weather_openmeteo.py` (single-worker startup eliminating double-fetch, null-safe JSON parsing, bounded exponential retry after boot offline fallback), `helpers/agenda_local.py` (nested `VALARM` depth tracking, `zoneinfo` `TZID`, O(1) fast-forward for old `RRULE`s, 2 MiB regular-file cap on `file://`, off-reader-thread background sync), and `helpers/lyrics_widget.py` (real MPRIS2 + local `.lrc`/cached `lrclib.net` synced lyrics when live, preserving `SIGV_ISOLATED=1` harness behavior).
- **2026-12-13 (`v0.1.4` release prep):** Added UPower `TimeToEmpty`/`TimeToFull` battery ETA to `Super+A` Dashboard (`SYSTEM TELEMETRY` `BATTERY` cell), archived live AMD Radeon 780M `amdgpu_top v0.11.5` Zero-Idle verification (`sigv-daemon` 0% CPU / 0% GFX / 27 MiB VRAM / 685 mW GFX) in `docs/S4.md`, bumped workspace version to `0.1.4`, updated `CHANGELOG.md`, `README.md`, `docs/GETTING_STARTED.md`, `docs/INPUT_METHOD.md`, `docs/SESSION_INTEGRATION.md`, and `helpers/README.md`, and packaged `v0.1.4` release bundle.
