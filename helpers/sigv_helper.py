"""Minimal zero-dependency Python SDK for SIGV Unix Socket JSON-Lines helpers."""

from __future__ import annotations

import json
import os
import socket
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


class SigvHelperClient:
    """Blocking event-driven client for `$SIGV_RUNTIME_DIR/widgets.sock`."""

    def __init__(self, helper_id: str, slot: str, capabilities: list[str] | None = None) -> None:
        self.helper_id = helper_id
        self.slot = slot
        self.capabilities = capabilities or ["push"]
        self.visible = True
        self.occluded = False
        self._sock: socket.socket | None = None
        self._lock = threading.Lock()
        self._stop = threading.Event()
        self.on_visibility: Callable[[bool, bool], None] | None = None
        self.on_action: Callable[[str, str], None] | None = None
        self.on_ack: Callable[[], None] | None = None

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
        assert self._sock is not None, "helper socket is not connected"
        raw = (json.dumps(obj, separators=(",", ":")) + "\n").encode("utf-8")
        with self._lock:
            self._sock.sendall(raw)

    def send_data(self, payload: dict[str, Any]) -> None:
        if not self.visible or self.occluded:
            return
        self._send({"type": "data", "id": self.helper_id, "payload": payload})

    def send_heartbeat(self) -> None:
        self._send({"type": "heartbeat", "id": self.helper_id})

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
                elif mtype == "visibility":
                    self.visible = bool(msg.get("visible", True))
                    self.occluded = bool(msg.get("occluded", False))
                    if self.on_visibility:
                        self.on_visibility(self.visible, self.occluded)
                elif mtype == "action":
                    if self.on_action:
                        self.on_action(str(msg.get("action", "")), str(msg.get("arg", "")))
                elif mtype == "shutdown":
                    break
        finally:
            self._stop.set()
            reader.close()
            self.close()

    @property
    def stopped(self) -> bool:
        return self._stop.is_set()

    def close(self) -> None:
        self._stop.set()
        if self._sock is not None:
            try:
                self._sock.close()
            except OSError:
                pass
            self._sock = None
