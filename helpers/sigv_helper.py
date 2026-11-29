"""Minimal zero-dependency Python SDK for SIGV Unix Socket JSON-Lines helpers.

Design guarantees:
- Blocks in kernel `read()` / `threading.Event.wait()` with 0 wakeups/s at rest.
- Enforces `visibility` / `occluded` sleep gating (`send_data` drops non-forced updates while asleep).
- Deduplicates unchanged JSON payloads so the Rust daemon never redraws redundantly.
"""

from __future__ import annotations

import json
import os
import signal
import socket
import sys
import threading
from pathlib import Path
from typing import Any, Callable


def resolve_widgets_socket() -> Path:
    rt = os.environ.get("SIGV_RUNTIME_DIR")
    if rt:
        return Path(rt) / "widgets.sock"
    xdg = os.environ.get("XDG_RUNTIME_DIR")
    if xdg:
        return Path(xdg) / "sigv" / "widgets.sock"
    return Path("/tmp/sigv-runtime/widgets.sock")


def resolve_config_dir() -> Path:
    explicit = os.environ.get("SIGV_CONFIG_DIR")
    if explicit:
        return Path(explicit)
    xdg = os.environ.get("XDG_CONFIG_HOME")
    if xdg:
        return Path(xdg) / "sigv"
    return Path.home() / ".config" / "sigv"


def append_trace(event: str, **fields: object) -> None:
    """Optional JSONL trace hook enabled by `SIGV_HELPER_TRACE` for automated harness checks."""
    trace_file = os.environ.get("SIGV_HELPER_TRACE")
    if not trace_file:
        return
    record = {"event": event, **fields}
    path = Path(trace_file)
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("a", encoding="utf-8") as fh:
        fh.write(json.dumps(record, separators=(",", ":")) + "\n")
        fh.flush()


class SigvHelperClient:
    """Blocking event-driven client for `$SIGV_RUNTIME_DIR/widgets.sock`."""

    def __init__(self, helper_id: str, slot: str, capabilities: list[str] | None = None) -> None:
        self.helper_id = helper_id
        self.slot = slot
        self.capabilities = capabilities or ["push", "visibility-sleep"]
        self.visible = True
        self.occluded = False
        self._sock: socket.socket | None = None
        self._lock = threading.Lock()
        self._stop = threading.Event()
        self._wake = threading.Event()
        self._last_payload_json: str | None = None
        self.on_visibility: Callable[[bool, bool], None] | None = None
        self.on_action: Callable[[str, str], None] | None = None
        self.on_ack: Callable[[], None] | None = None

    @property
    def is_sleeping(self) -> bool:
        return (not self.visible) or self.occluded

    def install_signal_handlers(self) -> None:
        def _handle(_signum: int, _frame: object) -> None:
            self.close()
            sys.exit(0)

        signal.signal(signal.SIGTERM, _handle)
        signal.signal(signal.SIGINT, _handle)

    def connect(self, sock_path: Path | None = None) -> None:
        path = sock_path or resolve_widgets_socket()
        sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        sock.connect(str(path))
        self._sock = sock
        self._send(
            {
                "type": "register",
                "id": self.helper_id,
                "slot": self.slot,
                "capabilities": self.capabilities,
            }
        )

    def _send(self, obj: dict[str, Any]) -> None:
        if self._sock is None:
            return
        raw = (json.dumps(obj, separators=(",", ":")) + "\n").encode("utf-8")
        with self._lock:
            if self._sock is not None:
                self._sock.sendall(raw)

    def send_data(self, payload: dict[str, Any], *, force: bool = False) -> bool:
        """Push a JSON payload to the daemon unless sleeping or identical to the previous payload."""
        if not force and self.is_sleeping:
            return False
        encoded = json.dumps(payload, sort_keys=True, separators=(",", ":"))
        if not force and encoded == self._last_payload_json:
            return False
        self._last_payload_json = encoded
        self._send({"type": "data", "id": self.helper_id, "payload": payload})
        return True

    def send_heartbeat(self) -> None:
        self._send({"type": "heartbeat", "id": self.helper_id})

    def wake(self) -> None:
        self._wake.set()

    def wait_for_wake(self, timeout: float | None = None) -> bool:
        """Block in kernel futex until woken by visibility/action/shutdown or optional timeout."""
        signaled = self._wake.wait(timeout=timeout)
        self._wake.clear()
        return signaled

    def run_reader_loop(self) -> None:
        """Block in kernel read() (zero idle wakeups) until daemon sends shutdown or EOF."""
        assert self._sock is not None
        reader = self._sock.makefile("r", encoding="utf-8", newline="\n")
        try:
            for line in reader:
                line = line.strip()
                if not line:
                    continue
                msg = json.loads(line)
                mtype = msg.get("type")
                if mtype == "ack":
                    if self.on_ack:
                        self.on_ack()
                    self._wake.set()
                elif mtype == "visibility":
                    self.visible = bool(msg.get("visible", True))
                    self.occluded = bool(msg.get("occluded", False))
                    if self.on_visibility:
                        self.on_visibility(self.visible, self.occluded)
                    self._wake.set()
                elif mtype == "action":
                    if self.on_action:
                        self.on_action(str(msg.get("action", "")), str(msg.get("arg", "")))
                    self._wake.set()
                elif mtype == "shutdown":
                    break
        except OSError:
            pass
        finally:
            self._stop.set()
            self._wake.set()
            try:
                reader.close()
            except OSError:
                pass
            self.close()

    @property
    def stopped(self) -> bool:
        return self._stop.is_set()

    def close(self) -> None:
        self._stop.set()
        self._wake.set()
        if self._sock is not None:
            try:
                self._sock.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass
            try:
                self._sock.close()
            except OSError:
                pass
            self._sock = None
