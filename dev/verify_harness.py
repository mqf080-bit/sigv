#!/usr/bin/env python3
"""SIGV M0-M5 Automated Virtual Harness & Zero-Idle Contract Verifier.

Run inside `./dev/sandbox.sh`:
  ./dev/sandbox.sh ./dev/verify_harness.py
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import time
from pathlib import Path

from gi.repository import Gio, GLib


def wait_for(predicate, timeout: float = 5.0, interval: float = 0.05) -> bool:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if predicate():
            return True
        time.sleep(interval)
    return False


def dbus_get_prop(bus: Gio.DBusConnection, name: str, path: str, iface: str, prop: str):
    res = bus.call_sync(
        name,
        path,
        "org.freedesktop.DBus.Properties",
        "Get",
        GLib.Variant("(ss)", (iface, prop)),
        None,
        Gio.DBusCallFlags.NONE,
        2000,
        None,
    )
    return res.unpack()[0]


def run_cli(sigv_bin: str, rt_dir: str, *args: str) -> dict:
    proc = subprocess.run(
        [sigv_bin, "--runtime-dir", rt_dir, "--json", *args],
        check=True,
        capture_output=True,
        text=True,
    )
    return json.loads(proc.stdout)


def main() -> int:
    if os.environ.get("SIGV_ISOLATED") != "1":
        print("FAIL: run inside ./dev/sandbox.sh so host session is isolated", file=sys.stderr)
        return 2

    repo = Path(os.environ["SIGV_REPO_ROOT"])
    dev_root = Path(os.environ["SIGV_DEV_ROOT"])
    rt_dir = os.environ["SIGV_RUNTIME_DIR"]
    cfg_dir = str(Path(os.environ["XDG_CONFIG_HOME"]) / "sigv")
    daemon_bin = os.environ["SIGV_DAEMON_BIN"]
    sigv_bin = os.environ["SIGV_BIN"]
    mock_py = str(repo / "dev/mock-bus/.venv/bin/python")
    helper_py = str(repo / "helpers/.venv/bin/python")

    procs: list[subprocess.Popen] = []
    try:
        # 1. Boot private D-Bus mock cluster
        mock_proc = subprocess.Popen(
            [mock_py, str(repo / "dev/mock-bus/mock_bus.py")],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        procs.append(mock_proc)
        bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
        assert wait_for(
            lambda: bus.call_sync(
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "NameHasOwner",
                GLib.Variant("(s)", ("dev.sigv.MockControl",)),
                None,
                Gio.DBusCallFlags.NONE,
                1000,
                None,
            ).unpack()[0]
        ), "mock bus did not acquire dev.sigv.MockControl"

        # 2. Verify sigv-dev.py scenario injections against live D-Bus properties
        for cmd in [
            ["emit", "battery", "8"],
            ["emit", "media", "track", "1"],
            ["emit", "media", "pause"],
            ["emit", "tray", "add", "clash-verge"],
            ["emit", "notify", "critical", "Low Battery", "8% left"],
            ["emit", "audio", "vol", "94"],
        ]:
            subprocess.run([mock_py, str(repo / "dev/sigv-dev.py"), *cmd], check=True, stdout=subprocess.DEVNULL)

        bat = dbus_get_prop(
            bus,
            "org.freedesktop.UPower",
            "/org/freedesktop/UPower/devices/DisplayDevice",
            "org.freedesktop.UPower.Device",
            "Percentage",
        )
        assert abs(bat - 8.0) < 0.01, f"expected battery 8.0, got {bat}"

        status = dbus_get_prop(
            bus,
            "org.mpris.MediaPlayer2.sigv_mock",
            "/org/mpris/MediaPlayer2",
            "org.mpris.MediaPlayer2.Player",
            "PlaybackStatus",
        )
        assert status == "Paused", f"expected Paused, got {status}"

        meta = dbus_get_prop(
            bus,
            "org.mpris.MediaPlayer2.sigv_mock",
            "/org/mpris/MediaPlayer2",
            "org.mpris.MediaPlayer2.Player",
            "Metadata",
        )
        assert meta["xesam:title"] == "夜に駆ける", f"unexpected track title: {meta}"

        tray = dbus_get_prop(
            bus,
            "org.kde.StatusNotifierWatcher",
            "/StatusNotifierWatcher",
            "org.kde.StatusNotifierWatcher",
            "RegisteredStatusNotifierItems",
        )
        assert "clash-verge" in tray, f"expected clash-verge in tray: {tray}"
        print("[PASS] 1/8 Private D-Bus mock cluster + sigv-dev.py scenario injection")

        # 3. Boot sigv-daemon in headless + --mock-niri mode
        daemon_proc = subprocess.Popen(
            [
                daemon_bin,
                "--headless",
                "--mock-niri",
                "--runtime-dir",
                rt_dir,
                "--config-dir",
                cfg_dir,
            ],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        procs.append(daemon_proc)

        cli_sock = Path(rt_dir) / "cli.sock"
        widgets_sock = Path(rt_dir) / "widgets.sock"
        assert wait_for(lambda: cli_sock.exists() and widgets_sock.exists()), "daemon sockets missing"

        assert run_cli(sigv_bin, rt_dir, "ping")["message"] == "pong"
        ws_before = run_cli(sigv_bin, rt_dir, "workspaces")["compositor"]
        assert len(ws_before["workspaces"]) >= 5, ws_before
        ws_after = run_cli(sigv_bin, rt_dir, "workspace", "5")["compositor"]
        assert any(w["idx"] == 5 and w["is_focused"] for w in ws_after["workspaces"]), ws_after

        # Verify M4 panels (control, media, tray, inbox) lazy toggle lifecycle
        for surf in ("control", "media", "tray", "inbox"):
            ns = f"sigv-{surf}"
            toggled_on = run_cli(sigv_bin, rt_dir, "toggle", surf)
            assert ns in toggled_on["metrics"]["mapped_surfaces"], toggled_on
            toggled_off = run_cli(sigv_bin, rt_dir, "toggle", surf)
            # Exiting phase starts immediately (155ms); verify CLI command succeeded
            assert toggled_off["message"] == f"unmapped {ns}", toggled_off

        # Verify M3 transient surfaces: OSD overdrive, D-Bus Notify, CLI Notify send/clear, Launcher toggle, Theme switch
        assert wait_for(
            lambda: bus.call_sync(
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "NameHasOwner",
                GLib.Variant("(s)", ("org.freedesktop.Notifications",)),
                None,
                Gio.DBusCallFlags.NONE,
                1000,
                None,
            ).unpack()[0]
        ), "sigv-daemon did not acquire org.freedesktop.Notifications on private D-Bus"

        subprocess.run(
            [mock_py, str(repo / "dev/sigv-dev.py"), "emit", "notify", "critical", "D-Bus Alert", "Real zbus path"],
            check=True,
            stdout=subprocess.DEVNULL,
        )
        assert wait_for(
            lambda: "sigv-notify" in run_cli(sigv_bin, rt_dir, "metrics")["metrics"]["mapped_surfaces"]
        ), "sigv-daemon did not map sigv-notify from real D-Bus org.freedesktop.Notifications"
        run_cli(sigv_bin, rt_dir, "notify", "clear")

        osd_res = run_cli(sigv_bin, rt_dir, "osd", "vol", "94")
        assert "sigv-osd" in osd_res["metrics"]["mapped_surfaces"], osd_res
        ntf_res = run_cli(
            sigv_bin,
            rt_dir,
            "notify",
            "send",
            "Battery Low",
            "8% remaining",
            "--urgency",
            "critical",
        )
        assert "sigv-notify" in ntf_res["metrics"]["mapped_surfaces"], ntf_res
        run_cli(sigv_bin, rt_dir, "notify", "clear")
        ln_on = run_cli(sigv_bin, rt_dir, "toggle", "launcher")
        assert "sigv-launcher" in ln_on["metrics"]["mapped_surfaces"], ln_on
        run_cli(sigv_bin, rt_dir, "toggle", "launcher")
        run_cli(sigv_bin, rt_dir, "theme", "polarity", "light")
        run_cli(sigv_bin, rt_dir, "theme", "polarity", "dark")

        # Verify v2 Phase 1 CLI controls (floating bar form/bridge, grain, display font, dashboard toggle)
        assert "TriIsland" in run_cli(sigv_bin, rt_dir, "bar", "form", "tri-island")["message"]
        assert "true" in run_cli(sigv_bin, rt_dir, "bar", "bridge", "on")["message"]
        assert "false" in run_cli(sigv_bin, rt_dir, "bar", "bridge", "off")["message"]
        assert "Rail" in run_cli(sigv_bin, rt_dir, "bar", "form", "rail")["message"]
        assert "0.060" in run_cli(sigv_bin, rt_dir, "theme", "grain", "heavy")["message"]
        assert "0.032" in run_cli(sigv_bin, rt_dir, "theme", "grain", "standard")["message"]
        assert "font=02" in run_cli(sigv_bin, rt_dir, "theme", "font", "02")["message"]
        assert "font=01" in run_cli(sigv_bin, rt_dir, "theme", "font", "01")["message"]
        db_on = run_cli(sigv_bin, rt_dir, "toggle", "dashboard")
        assert "sigv-dashboard" in db_on["metrics"]["mapped_surfaces"], db_on
        run_cli(sigv_bin, rt_dir, "toggle", "dashboard")

        # Verify v2 Phase 3 CLI controls (desktop widget styles + two-stage sigv-lock)
        assert "Frosted" in run_cli(sigv_bin, rt_dir, "widget", "style", "frosted")["message"]
        assert "Matte" in run_cli(sigv_bin, rt_dir, "widget", "style", "matte")["message"]
        assert "Wireframe" in run_cli(sigv_bin, rt_dir, "widget", "style", "wireframe")["message"]
        time.sleep(0.25)
        anim_before_lock = run_cli(sigv_bin, rt_dir, "metrics")["metrics"]["active_animations"]
        lock_on = run_cli(sigv_bin, rt_dir, "lock")
        assert "sigv-lock" in lock_on["metrics"]["mapped_surfaces"], lock_on
        # After the brief 220ms enter-lock glide settles, Stage 1 returns strictly to Zero-Idle
        time.sleep(0.26)
        lock_settled = run_cli(sigv_bin, rt_dir, "metrics")
        assert lock_settled["metrics"]["active_animations"] == anim_before_lock, lock_settled
        # Unlock via toggle (triggers simplified 180ms veil dissolve -> completes cleanly)
        run_cli(sigv_bin, rt_dir, "toggle", "lock")
        time.sleep(0.25)
        assert run_cli(sigv_bin, rt_dir, "reload")["message"] == "config reloaded"

        # Verify standalone M1 CLI utilities (motion-export, config-diff, optional chroma)
        motion_json = json.loads(
            subprocess.run(
                [sigv_bin, "--json", "motion-export", "--preset", "expo", "--edge", "bottom"],
                check=True,
                capture_output=True,
                text=True,
            ).stdout
        )
        assert motion_json["schema"] == "sigv.motion-tokens/v1.0"
        assert motion_json["global"]["overshoot_allowed"] is False

        cfg_diffs = json.loads(
            subprocess.run(
                [sigv_bin, "--json", "config-diff", "--config-dir", cfg_dir],
                check=True,
                capture_output=True,
                text=True,
            ).stdout
        )
        assert any(d["key"] == "sync_portal_color_scheme" for d in cfg_diffs), cfg_diffs

        sample_wall = repo / "Wallpapers" / "wallhaven-w55m8x.jpg"
        if sample_wall.exists():
            chroma_json = json.loads(
                subprocess.run(
                    [sigv_bin, "--json", "chroma", str(sample_wall)],
                    check=True,
                    capture_output=True,
                    text=True,
                ).stdout
            )
            assert chroma_json["schema"] == "sigv.chroma-tokens/v1.0"
            assert chroma_json["wcag_contrast"]["text"] >= 12.0

        print("[PASS] 2/8 sigv-daemon headless + sigv CLI IPC + M1/M3/M4 checks")

        # 4. Verify auto-supervised official helpers (weather_openmeteo.py + agenda_local.py)
        assert wait_for(
            lambda: set(["weather-openmeteo", "agenda-local"]).issubset(
                set(run_cli(sigv_bin, rt_dir, "helper", "list")["metrics"]["registered_helpers"])
            ),
            timeout=6.0,
        ), f"official helpers did not auto-register: {run_cli(sigv_bin, rt_dir, 'helper', 'list')}"

        agenda_file = Path(cfg_dir) / "agenda.json"
        assert wait_for(lambda: agenda_file.exists(), timeout=4.0), "agenda-local did not seed agenda.json"
        initial_events = json.loads(agenda_file.read_text(encoding="utf-8"))
        assert initial_events == [], f"agenda helper seeded demo placeholders: {initial_events}"
        run_cli(sigv_bin, rt_dir, "helper", "action", "agenda-local", "add_quick", "2026-11-29")
        assert wait_for(
            lambda: len(json.loads(agenda_file.read_text(encoding="utf-8"))) == len(initial_events) + 1,
            timeout=4.0,
        ), "agenda-local did not persist add_quick action"
        print("[PASS] 3/8 Auto-supervised official helpers (weather + agenda) & interactive action")

        # 5. Verify standalone sigv-widget-* runtime + occlusion sleep guard
        lyrics_trace = dev_root / "logs" / "lyrics_widget.trace.jsonl"
        lyrics_proc = subprocess.Popen(
            [helper_py, str(repo / "helpers/lyrics_widget.py")],
            env={**os.environ, "SIGV_HELPER_TRACE": str(lyrics_trace)},
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        procs.append(lyrics_proc)

        assert wait_for(
            lambda: "lyrics" in run_cli(sigv_bin, rt_dir, "status")["metrics"]["registered_helpers"]
        ), "lyrics widget failed to register"

        w_on = run_cli(sigv_bin, rt_dir, "toggle", "widget:lyrics")
        assert "sigv-widget-lyrics" in w_on["metrics"]["mapped_surfaces"], w_on
        assert "lyrics" in w_on["metrics"]["active_widgets"], w_on

        run_cli(sigv_bin, rt_dir, "helper", "action", "lyrics", "next_line")
        assert wait_for(
            lambda: lyrics_trace.exists()
            and '"action":"next_line"' in lyrics_trace.read_text(encoding="utf-8")
        ), "lyrics widget did not receive next_line action"

        # Spawn ping_widget.py and verify explicit occlusion sleep guard
        trace_path = dev_root / "logs" / "ping_widget.trace.jsonl"
        helper_env = {**os.environ, "SIGV_HELPER_TRACE": str(trace_path)}
        helper_proc = subprocess.Popen(
            [helper_py, str(repo / "helpers/ping_widget.py")],
            env=helper_env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        procs.append(helper_proc)

        assert wait_for(
            lambda: "ping-widget" in run_cli(sigv_bin, rt_dir, "status")["metrics"]["registered_helpers"]
        ), "ping-widget failed to register"

        run_cli(sigv_bin, rt_dir, "helper-visibility", "ping-widget", "--occluded")
        assert wait_for(
            lambda: trace_path.exists()
            and '"sleeping":true' in trace_path.read_text(encoding="utf-8")
        ), "helper did not observe visibility-sleep event"
        run_cli(sigv_bin, rt_dir, "toggle", "widget:lyrics")
        print("[PASS] 4/8 Standalone sigv-widget-* surface, actions & occlusion sleep guard")

        # 6. Zero-Idle rest assertion + clean shutdown of main daemon & supervised helpers
        time.sleep(0.25)
        m_before = run_cli(sigv_bin, rt_dir, "metrics")["metrics"]
        time.sleep(0.5)
        m_after = run_cli(sigv_bin, rt_dir, "metrics")["metrics"]
        assert m_after["frames_submitted"] == m_before["frames_submitted"] == 0, m_after
        assert m_after["wakeups"] == m_before["wakeups"] == 0, m_after
        assert m_after["active_animations"] == 0, m_after

        run_cli(sigv_bin, rt_dir, "shutdown")
        assert daemon_proc.wait(timeout=4.0) == 0, "sigv-daemon non-zero exit"
        assert helper_proc.wait(timeout=3.0) == 0, "ping-widget did not exit on daemon shutdown"
        assert lyrics_proc.wait(timeout=3.0) == 0, "lyrics-widget did not exit on daemon shutdown"
        assert not cli_sock.exists() and not widgets_sock.exists(), "stale sockets left behind"
        print("[PASS] 5/8 Zero-Idle assertion (frames=0, wakeups=0) & clean socket teardown")

        # 7. Verify HelperSupervisor crash exponential backoff & circuit breaker alert
        crash_cfg_dir = dev_root / "crash_cfg"
        crash_rt_dir = dev_root / "crash_rt"
        crash_cfg_dir.mkdir(parents=True, exist_ok=True)
        crash_rt_dir.mkdir(parents=True, exist_ok=True)
        crash_script = dev_root / "crash_helper.py"
        crash_script.write_text("#!/usr/bin/env python3\nimport sys\nsys.exit(42)\n", encoding="utf-8")
        (crash_cfg_dir / "widgets.toml").write_text(
            f'''auto_start_helpers = true
occluded_auto_sleep = true
max_restart_attempts = 3
panel_slots = []

[[standalone]]
id = "crash-test"
enabled = true
layer = "bottom"
provider = "custom"
script = "{crash_script}"
occluded_auto_sleep = true
''',
            encoding="utf-8",
        )
        crash_daemon = subprocess.Popen(
            [
                daemon_bin,
                "--headless",
                "--mock-niri",
                "--runtime-dir",
                str(crash_rt_dir),
                "--config-dir",
                str(crash_cfg_dir),
            ],
            env={**os.environ, "SIGV_HELPER_BACKOFF_MS": "35"},
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        procs.append(crash_daemon)
        assert wait_for(lambda: (crash_rt_dir / "cli.sock").exists()), "crash test daemon socket missing"
        assert wait_for(
            lambda: "crash-test"
            in run_cli(sigv_bin, str(crash_rt_dir), "metrics")["metrics"]["circuit_broken_helpers"],
            timeout=5.0,
        ), "supervisor did not trip circuit breaker for crash-test"
        crash_metrics = run_cli(sigv_bin, str(crash_rt_dir), "metrics")["metrics"]
        assert crash_metrics["helper_restarts"].get("crash-test") == 2, crash_metrics
        assert "sigv-notify" in crash_metrics["mapped_surfaces"], crash_metrics
        run_cli(sigv_bin, str(crash_rt_dir), "shutdown")
        assert crash_daemon.wait(timeout=4.0) == 0, "crash test daemon non-zero exit"
        print("[PASS] 6/8 Supervisor crash exponential backoff & circuit breaker notification")

        # 7. Granular HardwarePolicy isolation guard (hybrid live=[audio,media] keeps net/bt/power/battery/backlight isolated)
        iso_cfg_dir = dev_root / "iso-config"
        iso_rt_dir = dev_root / "iso-runtime"
        iso_cfg_dir.mkdir(parents=True, exist_ok=True)
        iso_rt_dir.mkdir(parents=True, exist_ok=True)
        iso_daemon = subprocess.Popen(
            [
                daemon_bin,
                "--headless",
                "--mock-niri",
                "--runtime-dir",
                str(iso_rt_dir),
                "--config-dir",
                str(iso_cfg_dir),
            ],
            env={
                **os.environ,
                "SIGV_ISOLATED": "1",
                "SIGV_LIVE_DOMAINS": "audio,media",
            },
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        procs.append(iso_daemon)
        assert wait_for(lambda: (iso_rt_dir / "cli.sock").exists()), "iso test daemon socket missing"
        time.sleep(0.25)
        run_cli(sigv_bin, str(iso_rt_dir), "shutdown")
        assert iso_daemon.wait(timeout=4.0) == 0, "iso test daemon non-zero exit"
        iso_stderr = iso_daemon.stderr.read() if iso_daemon.stderr else ""
        assert (
            "mode=hybrid live=[audio,media] isolated=[backlight,tray,net,bt,power,battery]" in iso_stderr
        ), f"unexpected hardware policy log:\n{iso_stderr}"
        print("[PASS] 7/8 Granular HardwarePolicy isolation guard (hybrid allowlist)")

        # 8. S3: Cloud `.ics` read-only subscription (file://) + `SIGV <-> eww` token bridge export
        s3_cfg_root = dev_root / "s3-xdg"
        s3_cfg_dir = s3_cfg_root / "sigv"
        s3_rt_dir = dev_root / "s3-runtime"
        s3_cfg_dir.mkdir(parents=True, exist_ok=True)
        s3_rt_dir.mkdir(parents=True, exist_ok=True)
        today_ymd = time.strftime("%Y%m%d")
        ics_sample = dev_root / "s3-feed.ics"
        ics_sample.write_text(
            "BEGIN:VCALENDAR\r\n"
            "VERSION:2.0\r\n"
            "BEGIN:VEVENT\r\n"
            "UID:s3-harness-01\r\n"
            f"DTSTART:{today_ymd}T153000\r\n"
            "RRULE:FREQ=DAILY;COUNT=2\r\n"
            "SUMMARY:S3 Cloud ICS Verification\r\n"
            "END:VEVENT\r\n"
            "END:VCALENDAR\r\n",
            encoding="utf-8",
        )
        (s3_cfg_dir / "widgets.toml").write_text(
            f'agenda_ics_urls = ["file://{ics_sample}"]\n'
            "agenda_ics_refresh_mins = 15\n"
            "eww_bridge_enabled = true\n",
            encoding="utf-8",
        )
        s3_daemon = subprocess.Popen(
            [
                daemon_bin,
                "--headless",
                "--mock-niri",
                "--runtime-dir",
                str(s3_rt_dir),
                "--config-dir",
                str(s3_cfg_dir),
            ],
            env={
                **os.environ,
                "SIGV_ISOLATED": "1",
                "XDG_CONFIG_HOME": str(s3_cfg_root),
            },
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        procs.append(s3_daemon)
        assert wait_for(lambda: (s3_rt_dir / "cli.sock").exists()), "s3 daemon socket missing"

        # Verify atomic `eww` SCSS + `wofi` + `qt6ct` + `palette.env` exports stay isolated & track polarity
        eww_tokens_path = s3_cfg_root / "eww" / "sigv-tokens.scss"
        wofi_css_path = s3_cfg_root / "wofi" / "sigv-style.css"
        qt6ct_conf_path = s3_cfg_root / "qt6ct" / "qt6ct.conf"
        niri_theme_path = s3_cfg_root / "niri" / "sigv-theme.kdl"
        kdeglobals_path = s3_cfg_root / "kdeglobals"
        palette_env_path = s3_cfg_dir / "palette.env"
        assert wait_for(
            lambda: eww_tokens_path.exists()
            and wofi_css_path.exists()
            and qt6ct_conf_path.exists()
            and niri_theme_path.exists()
            and kdeglobals_path.exists()
            and palette_env_path.exists(),
            timeout=4.0,
        ), "ecosystem bridge files not exported"
        dark_scss = eww_tokens_path.read_text(encoding="utf-8")
        assert '$sigv-radius: 0px;' in dark_scss and '$sigv-polarity: "dark";' in dark_scss, dark_scss
        assert "border-radius: 0px;" in wofi_css_path.read_text(encoding="utf-8")
        assert "icon_theme=breeze-dark" in qt6ct_conf_path.read_text(encoding="utf-8")
        niri_theme = niri_theme_path.read_text(encoding="utf-8")
        assert "focus-ring {" in niri_theme and "active-color \"#" in niri_theme, niri_theme
        kdeglobals = kdeglobals_path.read_text(encoding="utf-8")
        assert "[Colors:Window]" in kdeglobals and "Theme=breeze-dark" in kdeglobals, kdeglobals[:400]
        run_cli(sigv_bin, str(s3_rt_dir), "theme", "polarity", "light")
        assert wait_for(
            lambda: '$sigv-polarity: "light";' in eww_tokens_path.read_text(encoding="utf-8")
            and "icon_theme=breeze\n" in qt6ct_conf_path.read_text(encoding="utf-8"),
            timeout=3.0,
        ), "eww / qt6ct theme bridge did not update on polarity switch"

        # Verify `agenda-local` helper parses the configured `.ics` feed and writes `ics_cache.json`
        ics_cache_file = s3_cfg_dir / "ics_cache.json"
        assert wait_for(
            lambda: ics_cache_file.exists()
            and "S3 Cloud ICS Verification" in ics_cache_file.read_text(encoding="utf-8"),
            timeout=6.0,
        ), "agenda-local did not sync configured .ics subscription into ics_cache.json"

        run_cli(sigv_bin, str(s3_rt_dir), "shutdown")
        assert s3_daemon.wait(timeout=4.0) == 0, "s3 daemon non-zero exit"
        print("[PASS] 8/8 S3 read-only .ics subscription + SIGV <-> eww token bridge")
        return 0
    finally:
        for p in procs:
            if p.poll() is None:
                p.terminate()
                try:
                    p.wait(timeout=2.0)
                except subprocess.TimeoutExpired:
                    p.kill()


if __name__ == "__main__":
    raise SystemExit(main())
