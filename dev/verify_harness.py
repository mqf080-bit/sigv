#!/usr/bin/env python3
"""SIGV M0 Automated Virtual Harness & Zero-Idle Contract Verifier.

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
        print("[PASS] 1/4 Private D-Bus mock cluster + sigv-dev.py scenario injection")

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

        print("[PASS] 2/4 sigv-daemon headless + sigv CLI IPC + M1 chroma/motion/config-diff")

        # 4. Spawn Python ping_widget.py via helpers/.venv & test visibility-sleep contract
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

        # Send visibility=false, occluded=true -> helper must enter sleep mode
        run_cli(sigv_bin, rt_dir, "helper-visibility", "ping-widget", "--occluded")
        assert wait_for(
            lambda: trace_path.exists()
            and '"sleeping":true' in trace_path.read_text(encoding="utf-8")
        ), "helper did not observe visibility-sleep event"
        print("[PASS] 3/4 Python helpers/.venv JSON-Lines contract & occlusion sleep guard")

        # 5. Zero-Idle rest assertion + clean shutdown
        time.sleep(0.25)
        m_before = run_cli(sigv_bin, rt_dir, "metrics")["metrics"]
        time.sleep(0.5)
        m_after = run_cli(sigv_bin, rt_dir, "metrics")["metrics"]
        assert m_after["frames_submitted"] == m_before["frames_submitted"] == 0, m_after
        assert m_after["wakeups"] == m_before["wakeups"] == 0, m_after
        assert m_after["active_animations"] == 0, m_after

        run_cli(sigv_bin, rt_dir, "shutdown")
        assert daemon_proc.wait(timeout=3.0) == 0, "sigv-daemon non-zero exit"
        assert helper_proc.wait(timeout=3.0) == 0, "ping-widget did not exit on daemon shutdown"
        assert not cli_sock.exists() and not widgets_sock.exists(), "stale sockets left behind"
        print("[PASS] 4/4 Zero-Idle assertion (frames=0, wakeups=0) & clean socket teardown")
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
