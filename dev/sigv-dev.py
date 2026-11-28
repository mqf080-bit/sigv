#!/usr/bin/env python3
"""Scenario injector CLI for SIGV's isolated virtual D-Bus mock cluster.

Examples (inside `./dev/sandbox.sh` or after `source /tmp/sigv-dev-latest/env.sh`):
  ./dev/sigv-dev.py emit battery 8
  ./dev/sigv-dev.py emit media track 1
  ./dev/sigv-dev.py emit media pause
  ./dev/sigv-dev.py emit notify critical "Battery Low" "8% remaining"
  ./dev/sigv-dev.py emit tray add clash-verge
  ./dev/sigv-dev.py emit audio vol 94
  ./dev/sigv-dev.py inspect
"""

from __future__ import annotations

import argparse
import json
import sys

from gi.repository import Gio, GLib

CTRL_BUS = "dev.sigv.MockControl"
CTRL_PATH = "/dev/sigv/MockControl"
CTRL_IFACE = "dev.sigv.MockControl"


def call_ctrl(method: str, params: GLib.Variant | None = None) -> GLib.Variant:
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    return bus.call_sync(
        CTRL_BUS,
        CTRL_PATH,
        CTRL_IFACE,
        method,
        params,
        None,
        Gio.DBusCallFlags.NONE,
        3000,
        None,
    )


def main() -> int:
    parser = argparse.ArgumentParser(prog="sigv-dev", description="SIGV mock scenario emitter")
    sub = parser.add_subparsers(dest="cmd", required=True)

    sub.add_parser("inspect", help="Print full mock D-Bus state as JSON")

    emit = sub.add_parser("emit", help="Emit a virtual hardware/bus event")
    emit_sub = emit.add_subparsers(dest="target", required=True)

    p_bat = emit_sub.add_parser("battery", help="Set mock battery percentage")
    p_bat.add_argument("percent", type=float)
    p_bat.add_argument("--charging", action="store_true")

    p_media = emit_sub.add_parser("media", help="Control mock MPRIS2 player")
    p_media.add_argument("action", choices=["track", "play", "pause", "stop"])
    p_media.add_argument("value", nargs="?")

    p_notify = emit_sub.add_parser("notify", help="Emit a mock desktop notification")
    p_notify.add_argument("urgency", choices=["low", "normal", "critical"])
    p_notify.add_argument("title", nargs="?", default="SIGV Test Alert")
    p_notify.add_argument("body", nargs="?", default="Injected by sigv-dev.py")

    p_tray = emit_sub.add_parser("tray", help="Add or remove a mock SNI tray icon")
    p_tray.add_argument("action", choices=["add", "remove"])
    p_tray.add_argument("item")

    p_audio = emit_sub.add_parser("audio", help="Set mock audio volume")
    p_audio.add_argument("kind", choices=["vol"])
    p_audio.add_argument("percent", type=int)
    p_audio.add_argument("--muted", action="store_true")

    args = parser.parse_args()

    if args.cmd == "inspect":
        (raw,) = call_ctrl("Inspect").unpack()
        print(json.dumps(json.loads(raw), indent=2, ensure_ascii=False))
        return 0

    if args.target == "battery":
        call_ctrl("SetBattery", GLib.Variant("(db)", (args.percent, args.charging)))
        print(f"emitted battery={args.percent:.1f}% charging={args.charging}")
    elif args.target == "media":
        if args.action == "track":
            idx = int(args.value or "0")
            call_ctrl("SetMediaTrack", GLib.Variant("(u)", (idx,)))
            print(f"emitted media track={idx}")
        else:
            status = {"play": "Playing", "pause": "Paused", "stop": "Stopped"}[args.action]
            call_ctrl("SetMediaStatus", GLib.Variant("(s)", (status,)))
            print(f"emitted media status={status}")
    elif args.target == "notify":
        (nid,) = call_ctrl(
            "EmitNotify", GLib.Variant("(sss)", (args.urgency, args.title, args.body))
        ).unpack()
        print(f"emitted notify id={nid} urgency={args.urgency}")
    elif args.target == "tray":
        method = "AddTrayItem" if args.action == "add" else "RemoveTrayItem"
        call_ctrl(method, GLib.Variant("(s)", (args.item,)))
        print(f"emitted tray {args.action} {args.item}")
    elif args.target == "audio":
        call_ctrl("SetAudioVolume", GLib.Variant("(ub)", (args.percent, args.muted)))
        print(f"emitted audio vol={args.percent}% muted={args.muted}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
