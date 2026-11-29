#!/usr/bin/env python3
"""Official SIGV M5 Custom Widget Template (`slot = "widget:custom"`).

Copy this script into `helpers/` and add an entry in `$XDG_CONFIG_HOME/sigv/widgets.toml`:

    [[standalone]]
    id = "my-widget"
    enabled = true
    layer = "bottom"
    provider = "custom"
    script = "custom_widget_template.py"
    occluded_auto_sleep = true
    anchor = "top-left"
    margin = [20, 20, 20, 20]
    width = 296
    height = 124

Toggle interactively anytime via `sigv toggle widget:custom`.
"""

from __future__ import annotations

import os
from typing import Any

from sigv_helper import SigvHelperClient, append_trace


def render_card(counter: int) -> dict[str, Any]:
    return {
        "title": "CUSTOM WIDGET",
        "subtitle": "Event-driven Python SDK Template",
        "lines": [
            f"Interactive counter: {counter}",
            "Sleeps automatically at 0 wakeups/s when occluded",
        ],
        "badge": "SDK",
        "progress": min(1.0, (counter % 10) / 10.0),
        "accent": "secondary",
        "anchor": "top-left",
        "width": 312,
        "height": 132,
        "actions": [
            {"id": "inc", "label": "+1 Step"},
            {"id": "reset", "label": "Reset"},
        ],
    }


def main() -> int:
    helper_id = os.environ.get("SIGV_HELPER_ID", "custom-template")
    slot = os.environ.get("SIGV_HELPER_SLOT", "widget:custom")

    client = SigvHelperClient(
        helper_id=helper_id,
        slot=slot,
        capabilities=["push", "visibility-sleep", "action"],
    )
    client.install_signal_handlers()
    counter = 1

    def handle_ack() -> None:
        append_trace("ack", id=helper_id)
        client.send_data(render_card(counter), force=True)

    def handle_visibility(visible: bool, occluded: bool) -> None:
        sleeping = (not visible) or occluded
        append_trace("visibility", id=helper_id, visible=visible, occluded=occluded, sleeping=sleeping)

    def handle_action(action: str, _arg: str) -> None:
        nonlocal counter
        if action == "inc":
            counter += 1
        elif action == "reset":
            counter = 0
        append_trace("action", id=helper_id, action=action, counter=counter)
        client.send_data(render_card(counter), force=True)

    client.on_ack = handle_ack
    client.on_visibility = handle_visibility
    client.on_action = handle_action
    client.connect()
    client.run_reader_loop()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
