#!/usr/bin/env python3
"""Official SIGV M5 desktop lyrics widget (`slot = "widget:lyrics"`).

Renders into the `sigv-widget-lyrics` Wayland Layer-Shell surface with:
- Synchronized current & next lyric lines + linear progress rail
- Interactive `Prev` / `Next` / `Sync` buttons routed via `DaemonToHelper::Action`
- Strict Zero-Idle occlusion sleep (0 wakeups/s whenever a window covers the workspace or closed)
"""

from __future__ import annotations

import os
from typing import Any

from sigv_helper import SigvHelperClient, append_trace

SAMPLE_LYRICS: list[tuple[str, float]] = [
    ("♪ Instrumental cadence · warm Rhodes chords", 0.14),
    ("Drifting through twilight frequencies in 0px space", 0.36),
    ("Steady breakbeat pulse · zero overshoot rhythm", 0.62),
    ("Quiet nocturnal horizon · RC6 deep sleep ahead", 0.88),
]


def build_payload(line_idx: int, sleeping: bool) -> dict[str, Any]:
    idx = line_idx % len(SAMPLE_LYRICS)
    cur_line, progress = SAMPLE_LYRICS[idx]
    next_line, _ = SAMPLE_LYRICS[(idx + 1) % len(SAMPLE_LYRICS)]
    return {
        "title": "LYRICS · ARUARIAN DANCE",
        "subtitle": "Nujabes · Samurai Champloo",
        "lines": [cur_line, f"Next: {next_line}"],
        "badge": "SLEEP" if sleeping else "SYNC",
        "progress": progress,
        "accent": "vivid",
        "anchor": "bottom-left",
        "width": 336,
        "height": 134,
        "actions": [
            {"id": "prev_line", "label": "‹ Prev"},
            {"id": "next_line", "label": "Next ›"},
            {"id": "refresh", "label": "Sync"},
        ],
    }


def main() -> int:
    helper_id = os.environ.get("SIGV_HELPER_ID", "lyrics")
    slot = os.environ.get("SIGV_HELPER_SLOT", "widget:lyrics")

    client = SigvHelperClient(
        helper_id=helper_id,
        slot=slot,
        capabilities=["push", "visibility-sleep", "action"],
    )
    client.install_signal_handlers()
    line_idx = 0

    def handle_ack() -> None:
        append_trace("ack", id=helper_id)
        client.send_data(build_payload(line_idx, sleeping=False), force=True)

    def handle_visibility(visible: bool, occluded: bool) -> None:
        sleeping = (not visible) or occluded
        append_trace("visibility", id=helper_id, visible=visible, occluded=occluded, sleeping=sleeping)
        if not sleeping:
            client.send_data(build_payload(line_idx, sleeping=False), force=False)

    def handle_action(action: str, _arg: str) -> None:
        nonlocal line_idx
        if action == "next_line":
            line_idx = (line_idx + 1) % len(SAMPLE_LYRICS)
        elif action == "prev_line":
            line_idx = (line_idx - 1) % len(SAMPLE_LYRICS)
        elif action == "refresh":
            line_idx = 0
        append_trace("action", id=helper_id, action=action, line_idx=line_idx)
        client.send_data(build_payload(line_idx, sleeping=client.is_sleeping), force=True)

    client.on_ack = handle_ack
    client.on_visibility = handle_visibility
    client.on_action = handle_action
    client.connect()
    client.run_reader_loop()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
