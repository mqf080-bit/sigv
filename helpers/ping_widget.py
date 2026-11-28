#!/usr/bin/env python3
"""Minimal M0 contract & visibility-sleep test helper (`ping-widget`)."""

from __future__ import annotations

import json
import os
import signal
import sys
from pathlib import Path

from sigv_helper import SigvHelperClient


def trace(event: str, **fields: object) -> None:
    trace_file = os.environ.get("SIGV_HELPER_TRACE")
    if not trace_file:
        return
    record = {"event": event, **fields}
    with Path(trace_file).open("a", encoding="utf-8") as fh:
        fh.write(json.dumps(record, separators=(",", ":")) + "\n")
        fh.flush()


def main() -> int:
    client = SigvHelperClient(
        helper_id="ping-widget",
        slot="test.ping",
        capabilities=["push", "visibility-sleep"],
    )

    def handle_ack() -> None:
        trace("ack")
        client.send_data({"status": "alive", "seq": 1})
        trace("data_sent", seq=1)

    def handle_visibility(visible: bool, occluded: bool) -> None:
        sleeping = (not visible) or occluded
        trace("visibility", visible=visible, occluded=occluded, sleeping=sleeping)
        if not sleeping:
            client.send_data({"status": "resumed", "seq": 2})
            trace("data_sent", seq=2)

    def handle_signal(_signum: int, _frame: object) -> None:
        trace("signal_exit")
        client.close()
        sys.exit(0)

    signal.signal(signal.SIGTERM, handle_signal)
    signal.signal(signal.SIGINT, handle_signal)

    client.on_ack = handle_ack
    client.on_visibility = handle_visibility
    client.connect()
    trace("connected")
    client.run_reader_loop()
    trace("shutdown_clean")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
