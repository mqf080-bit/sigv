#!/usr/bin/env python3
"""Official SIGV M5 local JSON & optional CalDAV agenda helper (`slot = "inbox.agenda"`).

Features:
- Reads and atomically persists agenda entries in `$SIGV_CONFIG_DIR/agenda.json`.
- Optionally syncs read-only events from a CalDAV endpoint when `SIGV_CALDAV_URL` is set and
  the optional `caldav` extra is installed (`uv sync --extra caldav`).
- Handles interactive `"add_quick"` actions triggered by `sigv-inbox`'s `+` button.
- Strict Zero-Idle: blocks completely inside `run_reader_loop()` (0 wakeups/s at rest).
"""

from __future__ import annotations

import json
import os
from datetime import date, timedelta
from pathlib import Path
from typing import Any

from sigv_helper import SigvHelperClient, append_trace, resolve_config_dir


def agenda_file_path() -> Path:
    return resolve_config_dir() / "agenda.json"


def seed_default_events() -> list[dict[str, str]]:
    today = date.today()
    tomorrow = today + timedelta(days=1)
    next_week = today + timedelta(days=3)
    return [
        {
            "id": "ev-focus-01",
            "date": today.isoformat(),
            "time": "14:00",
            "title": "Architecture Review",
            "accent": "vivid",
        },
        {
            "id": "ev-sync-02",
            "date": tomorrow.isoformat(),
            "time": "10:30",
            "title": "Niri Shell Profiling",
            "accent": "secondary",
        },
        {
            "id": "ev-rel-03",
            "date": next_week.isoformat(),
            "time": "16:00",
            "title": "Release Cut",
            "accent": "vivid",
        },
    ]


def load_local_events(path: Path) -> list[dict[str, str]]:
    if not path.exists():
        events = seed_default_events()
        save_local_events(path, events)
        return events
    try:
        raw = json.loads(path.read_text(encoding="utf-8"))
        if isinstance(raw, list):
            return [ev for ev in raw if isinstance(ev, dict)]
    except (OSError, ValueError):
        pass
    return seed_default_events()


def save_local_events(path: Path, events: list[dict[str, str]]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".json.tmp")
    tmp.write_text(json.dumps(events, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    tmp.replace(path)


def fetch_optional_caldav_events() -> list[dict[str, str]]:
    """Best-effort optional CalDAV pull when configured and online."""
    url = os.environ.get("SIGV_CALDAV_URL")
    if not url or os.environ.get("SIGV_ISOLATED") == "1" or os.environ.get("SIGV_OFFLINE") == "1":
        return []
    try:
        import caldav  # type: ignore[import-not-found]
    except ImportError:
        return []

    user = os.environ.get("SIGV_CALDAV_USER", "")
    password = os.environ.get("SIGV_CALDAV_PASS", "")
    out: list[dict[str, str]] = []
    try:
        with caldav.DAVClient(url=url, username=user, password=password) as dav:
            principal = dav.principal()
            for cal in principal.calendars()[:3]:
                for ev in cal.events()[:20]:
                    vobj = getattr(ev, "vobject_instance", None)
                    vev = getattr(vobj, "vevent", None) if vobj else None
                    if vev is None:
                        continue
                    dt = vev.dtstart.value
                    iso_d = dt.date().isoformat() if hasattr(dt, "date") else dt.isoformat()
                    hm = dt.strftime("%H:%M") if hasattr(dt, "strftime") else "All day"
                    summary = str(getattr(vev, "summary", None).value if hasattr(vev, "summary") else "Event")
                    out.append(
                        {
                            "id": f"caldav-{iso_d}-{hm}",
                            "date": iso_d,
                            "time": hm,
                            "title": summary,
                            "accent": "secondary",
                        }
                    )
    except Exception:
        return []
    return out


def main() -> int:
    helper_id = os.environ.get("SIGV_HELPER_ID", "agenda-local")
    slot = os.environ.get("SIGV_HELPER_SLOT", "inbox.agenda")
    store_path = agenda_file_path()

    client = SigvHelperClient(
        helper_id=helper_id,
        slot=slot,
        capabilities=["push", "visibility-sleep", "action"],
    )
    client.install_signal_handlers()

    events: list[dict[str, str]] = load_local_events(store_path)

    def push_agenda(force_send: bool = False) -> None:
        merged = events + fetch_optional_caldav_events()
        payload: dict[str, Any] = {"events": merged}
        if client.send_data(payload, force=force_send):
            append_trace("agenda_pushed", count=len(merged))

    def handle_ack() -> None:
        append_trace("ack", id=helper_id)
        push_agenda(force_send=True)

    def handle_visibility(visible: bool, occluded: bool) -> None:
        sleeping = (not visible) or occluded
        append_trace("visibility", id=helper_id, visible=visible, occluded=occluded, sleeping=sleeping)

    def handle_action(action: str, arg: str) -> None:
        nonlocal events
        if action == "add_quick":
            target_date = arg.strip() or date.today().isoformat()
            same_day = sum(1 for ev in events if ev.get("date") == target_date)
            hour = min(22, 15 + same_day)
            new_ev = {
                "id": f"ev-quick-{target_date}-{same_day + 1}",
                "date": target_date,
                "time": f"{hour:02d}:00",
                "title": f"Focus Block #{same_day + 1}",
                "accent": "vivid",
            }
            events.append(new_ev)
            save_local_events(store_path, events)
            append_trace("agenda_added", date=target_date, total=len(events))
            push_agenda(force_send=True)
        elif action == "refresh":
            events = load_local_events(store_path)
            push_agenda(force_send=True)

    client.on_ack = handle_ack
    client.on_visibility = handle_visibility
    client.on_action = handle_action
    client.connect()
    client.run_reader_loop()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
