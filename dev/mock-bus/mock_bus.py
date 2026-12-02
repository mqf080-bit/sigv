#!/usr/bin/env python3
"""Private D-Bus Mock Service Cluster for SIGV Virtual Harness.

Run ONLY inside an isolated `dbus-run-session` (e.g. via `./dev/sandbox.sh` or `./dev/run-nested-niri.sh`).
Exports standard Linux desktop bus interfaces + `dev.sigv.MockControl`:
  - org.mpris.MediaPlayer2.sigv_mock  (/org/mpris/MediaPlayer2)
  - org.freedesktop.UPower            (/org/freedesktop/UPower/devices/DisplayDevice)
  - org.freedesktop.NetworkManager    (/org/freedesktop/NetworkManager)
  - org.bluez                         (/org/bluez/hci0)
  - org.kde.StatusNotifierWatcher     (/StatusNotifierWatcher)
  - org.freedesktop.Notifications     (/org/freedesktop/Notifications)
  - dev.sigv.MockControl              (/dev/sigv/MockControl)
"""

from __future__ import annotations

import json
import os
import signal
import struct
import sys
import zlib
from typing import Any

from gi.repository import Gio, GLib


def _write_mock_cover_png(
    path: str,
    palette: tuple[tuple[int, int, int], tuple[int, int, int], tuple[int, int, int]],
) -> None:
    """Write a crisp 388x388 strictly square architectural album cover PNG for Per-Track Album Chroma."""
    w, h = 388, 388
    c0, c1, c2 = palette
    cx, cy = w * 0.56, h * 0.52
    rows = bytearray()
    for y in range(h):
        rows.append(0)
        fy = y / (h - 1)
        for x in range(w):
            fx = x / (w - 1)
            # Smooth diagonal architectural gradient + luminous focal disk + subtle Swiss hairlines
            diag = fx * 0.52 + fy * 0.48
            r = c0[0] * (1.0 - diag * 0.55) + c2[0] * (diag * 0.55)
            g = c0[1] * (1.0 - diag * 0.55) + c2[1] * (diag * 0.55)
            b = c0[2] * (1.0 - diag * 0.55) + c2[2] * (diag * 0.55)

            dx = x - cx
            dy = y - cy
            dist = (dx * dx + dy * dy) ** 0.5
            # Soft radial accent glow
            glow = max(0.0, 1.0 - dist / 180.0) ** 2.1
            r = r * (1.0 - glow * 0.68) + c1[0] * (glow * 0.68)
            g = g * (1.0 - glow * 0.68) + c1[1] * (glow * 0.68)
            b = b * (1.0 - glow * 0.68) + c1[2] * (glow * 0.68)

            # Anti-aliased geometric vinyl rings & square editorial duotone focal plate
            if 78.0 <= dist <= 81.5 or 116.0 <= dist <= 118.0:
                r = r * 0.35 + c1[0] * 0.65
                g = g * 0.35 + c1[1] * 0.65
                b = b * 0.35 + c1[2] * 0.65
            elif 48 <= x <= 184 and 114 <= y <= 250:
                # 136x136 square editorial duotone focal plate with fine gradient
                pt = (y - 114) / 136.0
                r = c1[0] * (0.96 - pt * 0.22) + c2[0] * (pt * 0.16)
                g = c1[1] * (0.96 - pt * 0.22) + c2[1] * (pt * 0.16)
                b = c1[2] * (0.96 - pt * 0.22) + c2[2] * (pt * 0.16)
            elif x % 32 == 0 or y % 32 == 0:
                r = min(255.0, r + 10.0)
                g = min(255.0, g + 10.0)
                b = min(255.0, b + 10.0)

            rows.extend((int(r) & 0xFF, int(g) & 0xFF, int(b) & 0xFF))

    def chunk(tag: bytes, payload: bytes) -> bytes:
        crc = zlib.crc32(tag + payload) & 0xFFFFFFFF
        return struct.pack(">I", len(payload)) + tag + payload + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(rows), 4))
        + chunk(b"IEND", b"")
    )
    with open(path, "wb") as f:
        f.write(png)


def ensure_mock_album_covers() -> None:
    covers = [
        ("/tmp/sigv-mock-album-0.png", ((22, 16, 14), (242, 142, 54), (58, 134, 152))),
        ("/tmp/sigv-mock-album-1.png", ((18, 13, 34), (236, 62, 146), (86, 118, 248))),
        ("/tmp/sigv-mock-album-2.png", ((11, 24, 22), (44, 222, 154), (36, 174, 228))),
    ]
    for path, pal in covers:
        try:
            _write_mock_cover_png(path, pal)
        except OSError:
            pass

TRACKS = [
    {
        "trackid": "/org/mpris/MediaPlayer2/track/0",
        "title": "Aruarian Dance",
        "artist": ["Nujabes"],
        "album": "Samurai Champloo Music Record: Departure",
        "length": 250_000_000,
        "art_url": "file:///tmp/sigv-mock-album-0.png",
    },
    {
        "trackid": "/org/mpris/MediaPlayer2/track/1",
        "title": "夜に駆ける",
        "artist": ["YOASOBI"],
        "album": "THE BOOK",
        "length": 261_000_000,
        "art_url": "file:///tmp/sigv-mock-album-1.png",
    },
    {
        "trackid": "/org/mpris/MediaPlayer2/track/2",
        "title": "Windowlicker",
        "artist": ["Aphex Twin"],
        "album": "Windowlicker EP",
        "length": 367_000_000,
        "art_url": "file:///tmp/sigv-mock-album-2.png",
    },
]

MPRIS_PLAYER_XML = """
<node>
  <interface name="org.mpris.MediaPlayer2.Player">
    <method name="Play"/>
    <method name="Pause"/>
    <method name="PlayPause"/>
    <method name="Next"/>
    <method name="Previous"/>
    <property name="PlaybackStatus" type="s" access="read"/>
    <property name="Metadata" type="a{sv}" access="read"/>
    <property name="Position" type="x" access="read"/>
  </interface>
</node>
"""

UPOWER_DEVICE_XML = """
<node>
  <interface name="org.freedesktop.UPower.Device">
    <property name="Percentage" type="d" access="read"/>
    <property name="State" type="u" access="read"/>
    <property name="TimeToEmpty" type="x" access="read"/>
  </interface>
</node>
"""

NM_XML = """
<node>
  <interface name="org.freedesktop.NetworkManager">
    <property name="State" type="u" access="read"/>
    <property name="PrimaryConnectionType" type="s" access="read"/>
    <property name="WirelessEnabled" type="b" access="readwrite"/>
  </interface>
</node>
"""

BLUEZ_ADAPTER_XML = """
<node>
  <interface name="org.bluez.Adapter1">
    <property name="Powered" type="b" access="readwrite"/>
    <property name="Discovering" type="b" access="read"/>
    <property name="Alias" type="s" access="read"/>
  </interface>
</node>
"""

SNI_WATCHER_XML = """
<node>
  <interface name="org.kde.StatusNotifierWatcher">
    <property name="RegisteredStatusNotifierItems" type="as" access="read"/>
    <property name="IsStatusNotifierHostRegistered" type="b" access="read"/>
    <signal name="StatusNotifierItemRegistered">
      <arg name="service" type="s"/>
    </signal>
    <signal name="StatusNotifierItemUnregistered">
      <arg name="service" type="s"/>
    </signal>
  </interface>
</node>
"""

NOTIFICATIONS_XML = """
<node>
  <interface name="org.freedesktop.Notifications">
    <method name="Notify">
      <arg name="app_name" type="s" direction="in"/>
      <arg name="replaces_id" type="u" direction="in"/>
      <arg name="app_icon" type="s" direction="in"/>
      <arg name="summary" type="s" direction="in"/>
      <arg name="body" type="s" direction="in"/>
      <arg name="actions" type="as" direction="in"/>
      <arg name="hints" type="a{sv}" direction="in"/>
      <arg name="expire_timeout" type="i" direction="in"/>
      <arg name="id" type="u" direction="out"/>
    </method>
    <method name="CloseNotification">
      <arg name="id" type="u" direction="in"/>
    </method>
  </interface>
</node>
"""

CONTROL_XML = """
<node>
  <interface name="dev.sigv.MockControl">
    <method name="SetBattery">
      <arg name="percentage" type="d" direction="in"/>
      <arg name="charging" type="b" direction="in"/>
    </method>
    <method name="SetMediaTrack">
      <arg name="index" type="u" direction="in"/>
    </method>
    <method name="SetMediaStatus">
      <arg name="status" type="s" direction="in"/>
    </method>
    <method name="SetAudioVolume">
      <arg name="percent" type="u" direction="in"/>
      <arg name="muted" type="b" direction="in"/>
    </method>
    <method name="AddTrayItem">
      <arg name="item" type="s" direction="in"/>
    </method>
    <method name="RemoveTrayItem">
      <arg name="item" type="s" direction="in"/>
    </method>
    <method name="EmitNotify">
      <arg name="urgency" type="s" direction="in"/>
      <arg name="title" type="s" direction="in"/>
      <arg name="body" type="s" direction="in"/>
      <arg name="id" type="u" direction="out"/>
    </method>
    <method name="Inspect">
      <arg name="json_state" type="s" direction="out"/>
    </method>
  </interface>
</node>
"""


class MockBusCluster:
    def __init__(self, bus: Gio.DBusConnection, own_notifications: bool = False) -> None:
        self.bus = bus
        self.own_notifications = own_notifications
        self.state: dict[str, Any] = {
            "media": {"track_index": 0, "status": "Playing", "position_us": 42_000_000},
            "battery": {"percentage": 76.0, "charging": False, "time_to_empty": 14_400},
            "network": {"state": 70, "primary_type": "802-11-wireless", "wireless_enabled": True},
            "bluetooth": {"powered": True, "discovering": False, "alias": "SIGV-Mock-BT"},
            "audio": {"volume_percent": 62, "muted": False},
            "tray": ["fcitx5", "nm-applet"],
            "notifications": [],
        }
        self._next_notify_id = 1
        self._owner_ids: list[int] = []

    def _emit_props(self, path: str, iface: str, changed: dict[str, GLib.Variant]) -> None:
        self.bus.emit_signal(
            None,
            path,
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
            GLib.Variant("(sa{sv}as)", (iface, changed, [])),
        )

    def _metadata_variant(self) -> GLib.Variant:
        track = TRACKS[self.state["media"]["track_index"]]
        return GLib.Variant(
            "a{sv}",
            {
                "mpris:trackid": GLib.Variant("o", track["trackid"]),
                "xesam:title": GLib.Variant("s", track["title"]),
                "xesam:artist": GLib.Variant("as", track["artist"]),
                "xesam:album": GLib.Variant("s", track["album"]),
                "mpris:length": GLib.Variant("x", track["length"]),
                "mpris:artUrl": GLib.Variant("s", track["art_url"]),
            },
        )

    def register_all(self) -> None:
        def reg(xml: str, path: str, on_call: Any, on_get: Any, on_set: Any = None) -> None:
            info = Gio.DBusNodeInfo.new_for_xml(xml).interfaces[0]
            self.bus.register_object(path, info, on_call, on_get, on_set)

        reg(MPRIS_PLAYER_XML, "/org/mpris/MediaPlayer2", self._mpris_call, self._mpris_get)
        reg(UPOWER_DEVICE_XML, "/org/freedesktop/UPower/devices/DisplayDevice", None, self._upower_get)
        reg(NM_XML, "/org/freedesktop/NetworkManager", None, self._nm_get, self._nm_set)
        reg(BLUEZ_ADAPTER_XML, "/org/bluez/hci0", None, self._bluez_get, self._bluez_set)
        reg(SNI_WATCHER_XML, "/StatusNotifierWatcher", None, self._sni_get)
        if self.own_notifications:
            reg(NOTIFICATIONS_XML, "/org/freedesktop/Notifications", self._notify_call, None)
        reg(CONTROL_XML, "/dev/sigv/MockControl", self._control_call, None)

        bus_names = [
            "org.mpris.MediaPlayer2.sigv_mock",
            "org.freedesktop.UPower",
            "org.freedesktop.NetworkManager",
            "org.bluez",
            "org.kde.StatusNotifierWatcher",
            "dev.sigv.MockControl",
        ]
        if self.own_notifications:
            bus_names.append("org.freedesktop.Notifications")
        for name in bus_names:
            owner_id = Gio.bus_own_name_on_connection(
                self.bus, name, Gio.BusNameOwnerFlags.NONE, None, None
            )
            self._owner_ids.append(owner_id)

    # --- MPRIS2 ---
    def _mpris_get(self, _conn, _sender, _path, _iface, prop: str) -> GLib.Variant:
        if prop == "PlaybackStatus":
            return GLib.Variant("s", self.state["media"]["status"])
        if prop == "Metadata":
            return self._metadata_variant()
        if prop == "Position":
            return GLib.Variant("x", self.state["media"]["position_us"])
        return GLib.Variant("s", "")

    def _mpris_call(self, _conn, _sender, _path, _iface, method: str, _params, inv) -> None:
        m = self.state["media"]
        if method == "Play":
            m["status"] = "Playing"
        elif method == "Pause":
            m["status"] = "Paused"
        elif method == "PlayPause":
            m["status"] = "Paused" if m["status"] == "Playing" else "Playing"
        elif method == "Next":
            m["track_index"] = (m["track_index"] + 1) % len(TRACKS)
        elif method == "Previous":
            m["track_index"] = (m["track_index"] - 1) % len(TRACKS)
        self._emit_props(
            "/org/mpris/MediaPlayer2",
            "org.mpris.MediaPlayer2.Player",
            {
                "PlaybackStatus": GLib.Variant("s", m["status"]),
                "Metadata": self._metadata_variant(),
            },
        )
        inv.return_value(None)

    # --- UPower ---
    def _upower_get(self, _conn, _sender, _path, _iface, prop: str) -> GLib.Variant:
        b = self.state["battery"]
        if prop == "Percentage":
            return GLib.Variant("d", float(b["percentage"]))
        if prop == "State":
            return GLib.Variant("u", 1 if b["charging"] else 2)
        if prop == "TimeToEmpty":
            return GLib.Variant("x", int(b["time_to_empty"]))
        return GLib.Variant("u", 0)

    # --- NetworkManager ---
    def _nm_get(self, _conn, _sender, _path, _iface, prop: str) -> GLib.Variant:
        n = self.state["network"]
        if prop == "State":
            return GLib.Variant("u", int(n["state"]))
        if prop == "PrimaryConnectionType":
            return GLib.Variant("s", n["primary_type"])
        if prop == "WirelessEnabled":
            return GLib.Variant("b", bool(n["wireless_enabled"]))
        return GLib.Variant("b", False)

    def _nm_set(self, _conn, _sender, _path, _iface, prop: str, val: GLib.Variant) -> bool:
        if prop == "WirelessEnabled":
            self.state["network"]["wireless_enabled"] = bool(val.unpack())
            self._emit_props(
                "/org/freedesktop/NetworkManager",
                "org.freedesktop.NetworkManager",
                {"WirelessEnabled": GLib.Variant("b", self.state["network"]["wireless_enabled"])},
            )
            return True
        return False

    # --- BlueZ ---
    def _bluez_get(self, _conn, _sender, _path, _iface, prop: str) -> GLib.Variant:
        bt = self.state["bluetooth"]
        if prop == "Powered":
            return GLib.Variant("b", bool(bt["powered"]))
        if prop == "Discovering":
            return GLib.Variant("b", bool(bt["discovering"]))
        if prop == "Alias":
            return GLib.Variant("s", bt["alias"])
        return GLib.Variant("b", False)

    def _bluez_set(self, _conn, _sender, _path, _iface, prop: str, val: GLib.Variant) -> bool:
        if prop == "Powered":
            self.state["bluetooth"]["powered"] = bool(val.unpack())
            self._emit_props(
                "/org/bluez/hci0",
                "org.bluez.Adapter1",
                {"Powered": GLib.Variant("b", self.state["bluetooth"]["powered"])},
            )
            return True
        return False

    # --- SNI Watcher ---
    def _sni_get(self, _conn, _sender, _path, _iface, prop: str) -> GLib.Variant:
        if prop == "RegisteredStatusNotifierItems":
            return GLib.Variant("as", list(self.state["tray"]))
        if prop == "IsStatusNotifierHostRegistered":
            return GLib.Variant("b", True)
        return GLib.Variant("b", False)

    # --- Notifications ---
    def _notify_call(self, _conn, _sender, _path, _iface, method: str, params, inv) -> None:
        if method == "Notify":
            app_name, replaces_id, _icon, summary, body, _actions, hints, _timeout = params.unpack()
            nid = replaces_id if replaces_id > 0 else self._next_notify_id
            if replaces_id == 0:
                self._next_notify_id += 1
            urgency = int(hints.get("urgency", 1))
            self.state["notifications"].append(
                {"id": nid, "app": app_name, "summary": summary, "body": body, "urgency": urgency}
            )
            inv.return_value(GLib.Variant("(u)", (nid,)))
        elif method == "CloseNotification":
            (nid,) = params.unpack()
            self.state["notifications"] = [
                n for n in self.state["notifications"] if n["id"] != nid
            ]
            inv.return_value(None)

    # --- Control Plane ---
    def _control_call(self, _conn, _sender, _path, _iface, method: str, params, inv) -> None:
        if method == "SetBattery":
            pct, charging = params.unpack()
            self.state["battery"]["percentage"] = max(0.0, min(100.0, float(pct)))
            self.state["battery"]["charging"] = bool(charging)
            self._emit_props(
                "/org/freedesktop/UPower/devices/DisplayDevice",
                "org.freedesktop.UPower.Device",
                {
                    "Percentage": GLib.Variant("d", self.state["battery"]["percentage"]),
                    "State": GLib.Variant("u", 1 if charging else 2),
                },
            )
            inv.return_value(None)
        elif method == "SetMediaTrack":
            (idx,) = params.unpack()
            self.state["media"]["track_index"] = int(idx) % len(TRACKS)
            self._emit_props(
                "/org/mpris/MediaPlayer2",
                "org.mpris.MediaPlayer2.Player",
                {"Metadata": self._metadata_variant()},
            )
            inv.return_value(None)
        elif method == "SetMediaStatus":
            (status,) = params.unpack()
            self.state["media"]["status"] = status
            self._emit_props(
                "/org/mpris/MediaPlayer2",
                "org.mpris.MediaPlayer2.Player",
                {"PlaybackStatus": GLib.Variant("s", status)},
            )
            inv.return_value(None)
        elif method == "SetAudioVolume":
            pct, muted = params.unpack()
            self.state["audio"]["volume_percent"] = int(pct)
            self.state["audio"]["muted"] = bool(muted)
            inv.return_value(None)
        elif method == "AddTrayItem":
            (item,) = params.unpack()
            if item not in self.state["tray"]:
                self.state["tray"].append(item)
                self.bus.emit_signal(
                    None,
                    "/StatusNotifierWatcher",
                    "org.kde.StatusNotifierWatcher",
                    "StatusNotifierItemRegistered",
                    GLib.Variant("(s)", (item,)),
                )
            inv.return_value(None)
        elif method == "RemoveTrayItem":
            (item,) = params.unpack()
            if item in self.state["tray"]:
                self.state["tray"].remove(item)
                self.bus.emit_signal(
                    None,
                    "/StatusNotifierWatcher",
                    "org.kde.StatusNotifierWatcher",
                    "StatusNotifierItemUnregistered",
                    GLib.Variant("(s)", (item,)),
                )
            inv.return_value(None)
        elif method == "EmitNotify":
            urgency_str, title, body = params.unpack()
            urg_map = {"low": 0, "normal": 1, "critical": 2}
            urg = urg_map.get(urgency_str.lower(), 1)
            nid = self._next_notify_id
            self._next_notify_id += 1
            if not self.own_notifications:
                try:
                    res = self.bus.call_sync(
                        "org.freedesktop.Notifications",
                        "/org/freedesktop/Notifications",
                        "org.freedesktop.Notifications",
                        "Notify",
                        GLib.Variant(
                            "(susssasa{sv}i)",
                            (
                                "sigv-dev",
                                0,
                                "",
                                title,
                                body,
                                [],
                                {"urgency": GLib.Variant("y", urg)},
                                -1,
                            ),
                        ),
                        None,
                        Gio.DBusCallFlags.NO_AUTO_START,
                        1000,
                        None,
                    )
                    (nid,) = res.unpack()
                except Exception:
                    pass
            self.state["notifications"].append(
                {"id": nid, "app": "sigv-dev", "summary": title, "body": body, "urgency": urg}
            )
            inv.return_value(GLib.Variant("(u)", (nid,)))
        elif method == "Inspect":
            inv.return_value(GLib.Variant("(s)", (json.dumps(self.state),)))


def main() -> int:
    if os.environ.get("SIGV_ISOLATED") != "1":
        print(
            "[sigv-mock-bus] refusing to run outside isolated sandbox (SIGV_ISOLATED!=1). "
            "Run via ./dev/sandbox.sh or ./dev/run-nested-niri.sh.",
            file=sys.stderr,
        )
        return 2

    own_notifications = "--own-notifications" in sys.argv[1:]
    ensure_mock_album_covers()
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    cluster = MockBusCluster(bus, own_notifications=own_notifications)
    cluster.register_all()
    print(
        f"[sigv-mock-bus] ready on private session bus (own_notifications={own_notifications})",
        flush=True,
    )

    loop = GLib.MainLoop()

    def stop(_signum: int, _frame: object) -> None:
        loop.quit()

    signal.signal(signal.SIGTERM, stop)
    signal.signal(signal.SIGINT, stop)
    loop.run()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
