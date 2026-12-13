#!/usr/bin/env python3
"""Official SIGV M5/S3 local JSON & read-only cloud `.ics` agenda helper (`slot = "inbox.agenda"`).

Features:
- Reads and atomically persists local agenda entries in `$SIGV_CONFIG_DIR/agenda.json`.
- Subscribes to optional read-only `.ics` feeds configured in `$SIGV_CONFIG_DIR/widgets.toml`
  (`agenda_ics_urls = ["https://...", "webcal://...", "file:///..."]`) with conditional
  ETag / Last-Modified HTTP requests, 6s timeout, 2 MiB size cap on both HTTP and `file://`,
  and atomic disk cache (`ics_cache.json`).
- Expands RFC 5545 `VEVENT` + `RRULE` recurrences using `icalendar` + `recurring-ical-events`
  when installed (`uv sync --extra ics`), with a built-in zero-dependency stdlib RFC 5545
  fallback parser supporting nested `VALARM` exclusion, `TZID` via `zoneinfo`, and O(1)
  fast-forward expansion for decades-old daily/weekly/monthly/yearly rules.
- Runs all network/CalDAV I/O on a Zero-Idle background worker thread so the IPC reader loop
  never stalls on slow feeds.
"""

from __future__ import annotations

import calendar
import hashlib
import json
import os
import stat
import threading
import time
import tomllib
import urllib.error
import urllib.parse
import urllib.request
from datetime import date, datetime, timedelta, timezone
from pathlib import Path
from typing import Any
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

from sigv_helper import SigvHelperClient, append_trace, resolve_config_dir

ICS_HTTP_TIMEOUT_SECS = 6.0
ICS_MAX_BYTES = 2 * 1024 * 1024
ICS_WINDOW_PAST_DAYS = 1
ICS_WINDOW_FUTURE_DAYS = 31
ICS_MAX_EVENTS_PER_FEED = 64
RRULE_WINDOW_SAFETY_ITERS = 4096

WEEKDAY_MAP = {
    "MO": 0,
    "TU": 1,
    "WE": 2,
    "TH": 3,
    "FR": 4,
    "SA": 5,
    "SU": 6,
}


def agenda_file_path() -> Path:
    return resolve_config_dir() / "agenda.json"


def ics_cache_path() -> Path:
    return resolve_config_dir() / "ics_cache.json"


def widgets_toml_path() -> Path:
    return resolve_config_dir() / "widgets.toml"


def _atomic_write_json(path: Path, data: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.parent / f".{path.name}.{os.getpid()}.{threading.get_ident()}.tmp"
    try:
        tmp.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
        tmp.replace(path)
    finally:
        if tmp.exists():
            try:
                tmp.unlink()
            except OSError:
                pass


def load_local_events(path: Path) -> list[dict[str, str]]:
    # Never invent demo events: an absent or corrupt agenda is an honest empty agenda.
    # The file is still created so `add_quick` has a stable target and watchers see changes.
    if not path.exists():
        save_local_events(path, [])
        return []
    try:
        raw = json.loads(path.read_text(encoding="utf-8"))
        if isinstance(raw, list):
            return [ev for ev in raw if isinstance(ev, dict)]
    except (OSError, ValueError):
        pass
    return []


def save_local_events(path: Path, events: list[dict[str, str]]) -> None:
    _atomic_write_json(path, events)


def load_ics_config() -> tuple[list[str], int]:
    """Read `agenda_ics_urls` and `agenda_ics_refresh_mins` from `widgets.toml` or env."""
    urls: list[str] = []
    refresh_mins = 30

    cfg_path = widgets_toml_path()
    if cfg_path.exists():
        try:
            data = tomllib.loads(cfg_path.read_text(encoding="utf-8"))
            raw_urls = data.get("agenda_ics_urls", [])
            if isinstance(raw_urls, list):
                urls = [str(u).strip() for u in raw_urls if str(u).strip()]
            raw_mins = data.get("agenda_ics_refresh_mins")
            if isinstance(raw_mins, int) and raw_mins > 0:
                refresh_mins = max(5, min(raw_mins, 1440))
        except (OSError, ValueError):
            pass

    if not urls:
        env_raw = os.environ.get("SIGV_AGENDA_ICS_URLS", "").strip()
        if env_raw:
            urls = [line.strip() for line in env_raw.splitlines() if line.strip()]

    return urls, refresh_mins


def normalize_ics_url(raw_url: str) -> str:
    trimmed = raw_url.strip()
    if trimmed.lower().startswith("webcal://"):
        return "https://" + trimmed[9:]
    if trimmed.lower().startswith("webcals://"):
        return "https://" + trimmed[10:]
    return trimmed


def load_ics_cache(path: Path) -> dict[str, Any]:
    if not path.exists():
        return {}
    try:
        raw = json.loads(path.read_text(encoding="utf-8"))
        if isinstance(raw, dict):
            return raw
    except (OSError, ValueError):
        pass
    return {}


def save_ics_cache(path: Path, cache: dict[str, Any]) -> None:
    _atomic_write_json(path, cache)


def load_cached_ics_events() -> list[dict[str, str]]:
    """Return cached `.ics` events from disk with zero network/file-feed I/O."""
    urls, _ = load_ics_config()
    if not urls:
        return []
    cache = load_ics_cache(ics_cache_path())
    out: list[dict[str, str]] = []
    for raw_url in urls:
        url = normalize_ics_url(raw_url)
        entry = cache.get(url)
        if isinstance(entry, dict) and isinstance(entry.get("events"), list):
            out.extend(ev for ev in entry["events"] if isinstance(ev, dict))
    return out


def _unescape_ics_text(value: str) -> str:
    return (
        value.replace("\\n", " ")
        .replace("\\N", " ")
        .replace("\\,", ",")
        .replace("\\;", ";")
        .replace("\\\\", "\\")
        .strip()
    )


def _resolve_tzid(raw_tzid: str) -> ZoneInfo | None:
    cleaned = raw_tzid.strip().strip('"').strip()
    if not cleaned:
        return None
    candidates = [cleaned]
    if cleaned.startswith("/") and cleaned.count("/") >= 3:
        # Handle Thunderbird/Mozilla-prefixed TZIDs such as `/mozilla.org/20070129_1/America/New_York`.
        parts = cleaned.split("/")
        candidates.append("/".join(parts[-2:]))
    for cand in candidates:
        try:
            return ZoneInfo(cand)
        except (ZoneInfoNotFoundError, ValueError):
            continue
    return None


def _parse_ics_datetime(raw_value: str, params: dict[str, str]) -> tuple[date, str, datetime | None] | None:
    """Parse an RFC 5545 DATE or DATE-TIME value into `(local_date, HH:MM | All day, local_naive_dt)`."""
    val = raw_value.strip()
    if not val:
        return None
    is_date_only = params.get("VALUE", "").upper() == "DATE" or (len(val) == 8 and val.isdigit())
    if is_date_only and len(val) >= 8:
        try:
            d = date(int(val[0:4]), int(val[4:6]), int(val[6:8]))
            return d, "All day", None
        except ValueError:
            return None

    # Handle YYYYMMDDTHHMMSS[Z]
    is_utc = val.endswith("Z") or val.endswith("z")
    core = val[:-1] if is_utc else val
    if len(core) < 15 or core[8] not in ("T", "t"):
        return None
    try:
        dt = datetime(
            int(core[0:4]),
            int(core[4:6]),
            int(core[6:8]),
            int(core[9:11]),
            int(core[11:13]),
            int(core[13:15]),
        )
    except ValueError:
        return None

    if is_utc:
        dt_local = dt.replace(tzinfo=timezone.utc).astimezone()
        return dt_local.date(), dt_local.strftime("%H:%M"), dt_local.replace(tzinfo=None)

    tzid = params.get("TZID", "")
    if tzid:
        tz = _resolve_tzid(tzid)
        if tz is not None:
            dt_local = dt.replace(tzinfo=tz).astimezone()
            return dt_local.date(), dt_local.strftime("%H:%M"), dt_local.replace(tzinfo=None)

    return dt.date(), dt.strftime("%H:%M"), dt


def _parse_rrule(raw: str) -> dict[str, str]:
    out: dict[str, str] = {}
    for part in raw.strip().split(";"):
        if "=" in part:
            k, v = part.split("=", 1)
            out[k.strip().upper()] = v.strip().upper()
    return out


def _add_months(d: date, months: int) -> date:
    total = (d.year * 12 + (d.month - 1)) + months
    year = total // 12
    month = (total % 12) + 1
    day = min(d.day, calendar.monthrange(year, month)[1])
    return date(year, month, day)


def _expand_rrule_dates(
    start_date: date,
    rrule_raw: str,
    window_start: date,
    window_end: date,
    exdates: set[date],
) -> list[date]:
    rule = _parse_rrule(rrule_raw)
    freq = rule.get("FREQ", "")
    if freq not in ("DAILY", "WEEKLY", "MONTHLY", "YEARLY"):
        return [start_date] if window_start <= start_date <= window_end and start_date not in exdates else []

    try:
        interval = max(1, int(rule.get("INTERVAL", "1")))
    except ValueError:
        interval = 1

    count_limit: int | None = None
    if "COUNT" in rule:
        try:
            count_limit = max(1, int(rule["COUNT"]))
        except ValueError:
            count_limit = None

    until_date = window_end
    if "UNTIL" in rule:
        parsed_until = _parse_ics_datetime(rule["UNTIL"], {})
        if parsed_until is not None and parsed_until[0] < until_date:
            until_date = parsed_until[0]

    if start_date > until_date:
        return []

    byday_raw = rule.get("BYDAY", "")
    byday_nums: list[int] = []
    if byday_raw:
        for tok in byday_raw.split(","):
            code = tok.strip()[-2:]
            if code in WEEKDAY_MAP:
                byday_nums.append(WEEKDAY_MAP[code])
        byday_nums = sorted(set(byday_nums))

    occurrences: list[date] = []
    generated = 0

    if freq == "DAILY":
        skip_steps = 0
        if start_date < window_start:
            skip_steps = (window_start - start_date).days // interval
        if count_limit is not None and skip_steps >= count_limit:
            return []
        generated = skip_steps
        cur = start_date + timedelta(days=skip_steps * interval)
        for _ in range(RRULE_WINDOW_SAFETY_ITERS):
            if cur > until_date or (count_limit is not None and generated >= count_limit):
                break
            generated += 1
            if cur >= window_start and cur not in exdates:
                occurrences.append(cur)
            cur += timedelta(days=interval)
    elif freq == "WEEKLY":
        days = byday_nums if byday_nums else [start_date.weekday()]
        start_monday = start_date - timedelta(days=start_date.weekday())
        week_monday = start_monday
        if start_date < window_start:
            weeks_behind = (window_start - start_monday).days // 7
            skip_intervals = max(0, (weeks_behind // interval) - 1)
            if skip_intervals > 0:
                first_week_count = sum(
                    1 for wd in days if start_monday + timedelta(days=wd) >= start_date
                )
                generated = first_week_count + (skip_intervals - 1) * len(days)
                if count_limit is not None and generated >= count_limit:
                    return []
                week_monday = start_monday + timedelta(weeks=skip_intervals * interval)
        for _ in range(RRULE_WINDOW_SAFETY_ITERS):
            if week_monday > until_date or (count_limit is not None and generated >= count_limit):
                break
            for wd in days:
                cand = week_monday + timedelta(days=wd)
                if cand < start_date:
                    continue
                if cand > until_date or (count_limit is not None and generated >= count_limit):
                    break
                generated += 1
                if cand >= window_start and cand not in exdates:
                    occurrences.append(cand)
            week_monday += timedelta(weeks=interval)
    elif freq == "MONTHLY":
        step = 0
        if start_date < window_start:
            months_behind = (window_start.year - start_date.year) * 12 + (
                window_start.month - start_date.month
            )
            step = max(0, (months_behind // interval) - 1)
            generated = step
            if count_limit is not None and generated >= count_limit:
                return []
        for _ in range(RRULE_WINDOW_SAFETY_ITERS):
            cand = _add_months(start_date, step * interval)
            if cand > until_date or (count_limit is not None and generated >= count_limit):
                break
            generated += 1
            if cand >= window_start and cand not in exdates:
                occurrences.append(cand)
            step += 1
    elif freq == "YEARLY":
        step = 0
        if start_date < window_start:
            years_behind = window_start.year - start_date.year
            step = max(0, (years_behind // interval) - 1)
            generated = step
            if count_limit is not None and generated >= count_limit:
                return []
        for _ in range(RRULE_WINDOW_SAFETY_ITERS):
            cand = _add_months(start_date, step * interval * 12)
            if cand > until_date or (count_limit is not None and generated >= count_limit):
                break
            generated += 1
            if cand >= window_start and cand not in exdates:
                occurrences.append(cand)
            step += 1

    return occurrences


def _parse_ics_with_optional_libs(
    ics_text: str,
    window_start: date,
    window_end: date,
    feed_tag: str,
) -> list[dict[str, str]] | None:
    """Use `icalendar` + `recurring_ical_events` when installed for full RFC 5545 coverage."""
    try:
        import icalendar  # type: ignore[import-not-found]
        import recurring_ical_events  # type: ignore[import-not-found]
    except ImportError:
        return None

    try:
        cal = icalendar.Calendar.from_ical(ics_text)
        matched = recurring_ical_events.of(cal).between(window_start, window_end)
    except Exception:
        return None

    events: list[dict[str, str]] = []
    for comp in matched[:ICS_MAX_EVENTS_PER_FEED]:
        dt_prop = comp.get("DTSTART")
        if dt_prop is None:
            continue
        dt_val = dt_prop.dt
        if isinstance(dt_val, datetime):
            if dt_val.tzinfo is not None:
                dt_val = dt_val.astimezone()
            ev_date = dt_val.date()
            hm = dt_val.strftime("%H:%M")
        elif isinstance(dt_val, date):
            ev_date = dt_val
            hm = "All day"
        else:
            continue

        summary = str(comp.get("SUMMARY", "Event")).strip() or "Event"
        uid = str(comp.get("UID", "")).strip() or hashlib.sha1(summary.encode("utf-8")).hexdigest()[:8]
        events.append(
            {
                "id": f"ics-{feed_tag}-{uid[:16]}-{ev_date.isoformat()}-{hm}",
                "date": ev_date.isoformat(),
                "time": hm,
                "title": summary,
                "accent": "secondary",
            }
        )
    return events


def parse_ics_events(
    ics_text: str,
    reference_today: date | None = None,
    feed_tag: str = "feed",
) -> list[dict[str, str]]:
    """Parse RFC 5545 `.ics` text into SIGV agenda events within `[-1d, +31d]`."""
    today = reference_today or date.today()
    window_start = today - timedelta(days=ICS_WINDOW_PAST_DAYS)
    window_end = today + timedelta(days=ICS_WINDOW_FUTURE_DAYS)

    lib_events = _parse_ics_with_optional_libs(ics_text, window_start, window_end, feed_tag)
    if lib_events is not None:
        return lib_events

    return _parse_ics_events_stdlib(ics_text, window_start, window_end, feed_tag)


def _parse_ics_events_stdlib(
    ics_text: str,
    window_start: date,
    window_end: date,
    feed_tag: str,
) -> list[dict[str, str]]:
    """Zero-dependency stdlib RFC 5545 parser with nested-subcomponent (`VALARM`) depth tracking."""
    # Unfold folded RFC 5545 lines (`CRLF + space/tab`).
    raw_lines = ics_text.replace("\r\n", "\n").replace("\r", "\n").split("\n")
    unfolded: list[str] = []
    for line in raw_lines:
        if line and line[0] in (" ", "\t") and unfolded:
            unfolded[-1] += line[1:]
        else:
            unfolded.append(line)

    in_event = False
    subcomponent_depth = 0
    cur_uid = ""
    cur_summary = ""
    cur_dtstart: tuple[date, str, datetime | None] | None = None
    cur_rrule = ""
    cur_exdates: set[date] = set()
    cur_status = ""
    events: list[dict[str, str]] = []

    def flush_event() -> None:
        if cur_dtstart is None or cur_status.upper() == "CANCELLED":
            return
        start_d, hm, _ = cur_dtstart
        summary = cur_summary or "Event"
        uid = cur_uid or hashlib.sha1(summary.encode("utf-8")).hexdigest()[:8]
        if cur_rrule:
            dates = _expand_rrule_dates(start_d, cur_rrule, window_start, window_end, cur_exdates)
        elif window_start <= start_d <= window_end and start_d not in cur_exdates:
            dates = [start_d]
        else:
            dates = []
        for ev_d in dates:
            if len(events) >= ICS_MAX_EVENTS_PER_FEED:
                break
            events.append(
                {
                    "id": f"ics-{feed_tag}-{uid[:16]}-{ev_d.isoformat()}-{hm}",
                    "date": ev_d.isoformat(),
                    "time": hm,
                    "title": summary,
                    "accent": "secondary",
                }
            )

    for line in unfolded:
        upper = line.strip().upper()
        if upper == "BEGIN:VEVENT":
            in_event = True
            subcomponent_depth = 0
            cur_uid = ""
            cur_summary = ""
            cur_dtstart = None
            cur_rrule = ""
            cur_exdates = set()
            cur_status = ""
            continue
        if upper == "END:VEVENT":
            if in_event:
                flush_event()
            in_event = False
            subcomponent_depth = 0
            continue
        if not in_event:
            continue
        if upper.startswith("BEGIN:"):
            subcomponent_depth += 1
            continue
        if upper.startswith("END:"):
            subcomponent_depth = max(0, subcomponent_depth - 1)
            continue
        if subcomponent_depth > 0 or ":" not in line:
            continue

        head, value = line.split(":", 1)
        head_parts = head.split(";")
        prop = head_parts[0].strip().upper()
        params: dict[str, str] = {}
        for p in head_parts[1:]:
            if "=" in p:
                pk, pv = p.split("=", 1)
                params[pk.strip().upper()] = pv.strip()

        if prop == "UID":
            cur_uid = value.strip()
        elif prop == "SUMMARY":
            cur_summary = _unescape_ics_text(value)
        elif prop == "STATUS":
            cur_status = value.strip()
        elif prop == "DTSTART":
            cur_dtstart = _parse_ics_datetime(value, params)
        elif prop == "RRULE":
            cur_rrule = value.strip()
        elif prop == "EXDATE":
            for item in value.split(","):
                parsed = _parse_ics_datetime(item, params)
                if parsed is not None:
                    cur_exdates.add(parsed[0])

    return events


def _read_bounded_local_ics(local_path: Path) -> str:
    st = local_path.stat()
    if not stat.S_ISREG(st.st_mode):
        raise OSError(f"refusing non-regular ICS file: {local_path}")
    with local_path.open("rb") as fh:
        raw_bytes = fh.read(ICS_MAX_BYTES)
    return raw_bytes.decode("utf-8", errors="replace")


def fetch_ics_subscriptions(force_refresh: bool = False) -> list[dict[str, str]]:
    """Fetch and cache all configured read-only `.ics` subscription feeds."""
    urls, refresh_mins = load_ics_config()
    if not urls:
        return []

    cache_file = ics_cache_path()
    cache = load_ics_cache(cache_file)
    cache_dirty = False
    now_ts = time.time()
    ttl_secs = refresh_mins * 60
    isolated_or_offline = (
        os.environ.get("SIGV_ISOLATED") == "1" or os.environ.get("SIGV_OFFLINE") == "1"
    )

    merged: list[dict[str, str]] = []
    for raw_url in urls:
        url = normalize_ics_url(raw_url)
        feed_tag = hashlib.sha1(url.encode("utf-8")).hexdigest()[:6]
        entry = cache.get(url, {})
        if not isinstance(entry, dict):
            entry = {}

        if url.lower().startswith("file://"):
            parsed = urllib.parse.urlparse(url)
            local_path = Path(urllib.parse.unquote(parsed.path))
            try:
                ics_text = _read_bounded_local_ics(local_path)
                evs = parse_ics_events(ics_text, feed_tag=feed_tag)
                cache[url] = {
                    "fetched_at": now_ts,
                    "events": evs,
                }
                cache_dirty = True
                merged.extend(evs)
            except OSError:
                cached = entry.get("events", [])
                if isinstance(cached, list):
                    merged.extend(ev for ev in cached if isinstance(ev, dict))
            continue

        cached_events = entry.get("events", [])
        fetched_at = float(entry.get("fetched_at", 0.0) or 0.0)
        cache_fresh = (not force_refresh) and (now_ts - fetched_at < ttl_secs) and isinstance(cached_events, list)

        if isolated_or_offline or cache_fresh:
            if isinstance(cached_events, list):
                merged.extend(ev for ev in cached_events if isinstance(ev, dict))
            continue

        if not (url.lower().startswith("https://") or url.lower().startswith("http://")):
            continue

        headers = {"User-Agent": "SIGV-Agenda/2.0"}
        if isinstance(entry.get("etag"), str) and entry["etag"]:
            headers["If-None-Match"] = entry["etag"]
        if isinstance(entry.get("last_modified"), str) and entry["last_modified"]:
            headers["If-Modified-Since"] = entry["last_modified"]

        req = urllib.request.Request(url, headers=headers, method="GET")
        try:
            with urllib.request.urlopen(req, timeout=ICS_HTTP_TIMEOUT_SECS) as resp:
                raw_bytes = resp.read(ICS_MAX_BYTES)
                ics_text = raw_bytes.decode("utf-8", errors="replace")
                evs = parse_ics_events(ics_text, feed_tag=feed_tag)
                cache[url] = {
                    "fetched_at": now_ts,
                    "etag": resp.headers.get("ETag", ""),
                    "last_modified": resp.headers.get("Last-Modified", ""),
                    "events": evs,
                }
                cache_dirty = True
                merged.extend(evs)
                append_trace("ics_synced", feed=feed_tag, count=len(evs))
        except urllib.error.HTTPError as err:
            if err.code == 304:
                entry["fetched_at"] = now_ts
                cache[url] = entry
                cache_dirty = True
            if isinstance(cached_events, list):
                merged.extend(ev for ev in cached_events if isinstance(ev, dict))
        except Exception:
            if isinstance(cached_events, list):
                merged.extend(ev for ev in cached_events if isinstance(ev, dict))

    if cache_dirty:
        try:
            save_ics_cache(cache_file, cache)
        except OSError:
            pass
    return merged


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


def merge_and_sort_events(*groups: list[dict[str, str]]) -> list[dict[str, str]]:
    seen: set[tuple[str, str, str]] = set()
    out: list[dict[str, str]] = []
    for grp in groups:
        for ev in grp:
            key = (str(ev.get("date", "")), str(ev.get("time", "")), str(ev.get("title", "")))
            if key in seen:
                continue
            seen.add(key)
            out.append(ev)
    out.sort(key=lambda e: (str(e.get("date", "")), str(e.get("time", "")), str(e.get("title", ""))))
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

    state_lock = threading.Lock()
    events: list[dict[str, str]] = load_local_events(store_path)
    remote_ics: list[dict[str, str]] = load_cached_ics_events()
    remote_caldav: list[dict[str, str]] = []

    sync_lock = threading.Lock()
    sync_needed = False
    sync_force_ics = False
    sync_force_send = False

    def push_cached_snapshot(force_send: bool = False) -> None:
        with state_lock:
            merged = merge_and_sort_events(events, remote_ics, remote_caldav)
            ics_count = len(remote_ics)
        payload: dict[str, Any] = {"events": merged}
        if client.send_data(payload, force=force_send):
            append_trace("agenda_pushed", count=len(merged), ics_count=ics_count)

    def schedule_remote_sync(*, force_ics: bool = False, force_send: bool = False) -> None:
        nonlocal sync_needed, sync_force_ics, sync_force_send
        with sync_lock:
            sync_needed = True
            sync_force_ics = sync_force_ics or force_ics
            sync_force_send = sync_force_send or force_send
        client.wake()

    def remote_sync_worker() -> None:
        nonlocal sync_needed, sync_force_ics, sync_force_send, remote_ics, remote_caldav
        while not client.stopped:
            with sync_lock:
                run_now = sync_needed
                do_force_ics = sync_force_ics
                do_force_send = sync_force_send
                sync_needed = False
                sync_force_ics = False
                sync_force_send = False
            if not run_now:
                # Zero-Idle kernel sleep until ack / visibility wake / refresh action.
                client.wait_for_wake(timeout=None)
                continue
            ics_events = fetch_ics_subscriptions(force_refresh=do_force_ics)
            caldav_events = fetch_optional_caldav_events()
            with state_lock:
                remote_ics = ics_events
                remote_caldav = caldav_events
            push_cached_snapshot(force_send=do_force_send)

    def handle_ack() -> None:
        append_trace("ack", id=helper_id)
        # Immediate non-blocking push of local + disk-cached items, then async network refresh.
        push_cached_snapshot(force_send=True)
        schedule_remote_sync(force_ics=False, force_send=False)

    def handle_visibility(visible: bool, occluded: bool) -> None:
        sleeping = (not visible) or occluded
        append_trace("visibility", id=helper_id, visible=visible, occluded=occluded, sleeping=sleeping)
        if not sleeping:
            # Refresh stale `.ics` cache asynchronously off the IPC reader thread.
            schedule_remote_sync(force_ics=False, force_send=False)

    def handle_action(action: str, arg: str) -> None:
        nonlocal events
        if action == "add_quick":
            target_date = arg.strip() or date.today().isoformat()
            with state_lock:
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
                snapshot = list(events)
            save_local_events(store_path, snapshot)
            append_trace("agenda_added", date=target_date, total=len(snapshot))
            push_cached_snapshot(force_send=True)
        elif action == "refresh":
            reloaded = load_local_events(store_path)
            with state_lock:
                events = reloaded
            push_cached_snapshot(force_send=True)
            schedule_remote_sync(force_ics=True, force_send=True)

    client.on_ack = handle_ack
    client.on_visibility = handle_visibility
    client.on_action = handle_action
    client.connect()

    bg = threading.Thread(target=remote_sync_worker, daemon=True)
    bg.start()
    client.run_reader_loop()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
