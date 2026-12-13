#!/usr/bin/env python3
"""Official SIGV M5 Open-Meteo weather helper (`slot = "inbox.weather"`).

Features:
- Fetches live current temperature, condition code, hi/lo range, sunrise/sunset, and 12-bucket
  hourly temperature profile from Open-Meteo (zero API key required, pure stdlib `urllib`).
- Guards against Open-Meteo JSON `null` values and missing fields without crashing.
- Falls back cleanly to a deterministic local diurnal profile when offline or `SIGV_ISOLATED=1`,
  and retries sooner with bounded exponential backoff after a transient boot-time offline fallback.
- Strict Zero-Idle sleep: blocks completely while `sigv-inbox` is hidden (`0 wakeups/s`),
  and keeps all network I/O on a single worker thread (never double-fetching on startup).
"""

from __future__ import annotations

import json
import os
import threading
import time
import tomllib
import urllib.error
import urllib.request
from datetime import datetime
from typing import Any

from sigv_helper import SigvHelperClient, append_trace, resolve_config_dir

REFRESH_INTERVAL_SECS = 20 * 60
OFFLINE_RETRY_INITIAL_SECS = 30.0
OFFLINE_RETRY_MAX_SECS = 300.0


def wmo_condition_label(code: int) -> str:
    if code == 0:
        return "Clear"
    if code in (1, 2):
        return "Partly Cloudy"
    if code == 3:
        return "Overcast"
    if code in (45, 48):
        return "Fog"
    if code in (51, 53, 55, 56, 57):
        return "Drizzle"
    if code in (61, 63, 65, 66, 67, 80, 81, 82):
        return "Rain"
    if code in (71, 73, 75, 77, 85, 86):
        return "Snow"
    if code in (95, 96, 99):
        return "Storm"
    return "Clear"


def _safe_dict(val: Any) -> dict[str, Any]:
    return val if isinstance(val, dict) else {}


def _safe_list(val: Any) -> list[Any]:
    return val if isinstance(val, list) else []


def _safe_float(val: Any, default: float) -> float:
    if val is None or isinstance(val, bool):
        return default
    try:
        return float(val)
    except (TypeError, ValueError):
        return default


def _safe_int(val: Any, default: int) -> int:
    if val is None or isinstance(val, bool):
        return default
    try:
        return int(val)
    except (TypeError, ValueError):
        return default


def _first_non_null(items: list[Any]) -> Any:
    for item in items:
        if item is not None:
            return item
    return None


def load_location(default_city: str, default_lat: float, default_lon: float) -> tuple[str, float, float]:
    """Read `widgets.toml` on every fetch so Settings changes apply without a helper restart."""
    try:
        path = resolve_config_dir() / "widgets.toml"
        cfg = tomllib.loads(path.read_text(encoding="utf-8"))
        city = str(cfg.get("weather_city", default_city)).strip() or default_city
        lat = _safe_float(cfg.get("weather_lat"), default_lat)
        lon = _safe_float(cfg.get("weather_lon"), default_lon)
        if not (-90.0 <= lat <= 90.0 and -180.0 <= lon <= 180.0):
            return default_city, default_lat, default_lon
        return city, lat, lon
    except (OSError, ValueError, TypeError, tomllib.TOMLDecodeError):
        return default_city, default_lat, default_lon


def hhmm_to_minutes(hhmm: str, default_min: int) -> int:
    try:
        parts = hhmm.split(":")
        return int(parts[0]) * 60 + int(parts[1])
    except (ValueError, IndexError):
        return default_min


def offline_profile(city: str) -> dict[str, Any]:
    """Deterministic zero-network diurnal profile for offline & isolated sandbox sessions."""
    hour = datetime.now().hour
    bucket = min(11, hour // 2)
    norm = [0.22, 0.18, 0.16, 0.26, 0.44, 0.68, 0.86, 0.98, 0.82, 0.62, 0.42, 0.28]
    low_c = 11.0
    high_c = 18.0
    temp_c = round(low_c + norm[bucket] * (high_c - low_c), 1)
    is_day = 7 <= hour < 18
    return {
        "city": city,
        "temp_c": temp_c,
        "cond": "Clear" if is_day else "Clear Night",
        "low_c": low_c,
        "high_c": high_c,
        "sunrise": "07:12",
        "sunset": "17:48",
        "sunrise_min": 7 * 60 + 12,
        "sunset_min": 17 * 60 + 48,
        "hourly_norm": norm,
        "source": "offline-profile",
    }


def parse_open_meteo_payload(data: Any, city: str) -> dict[str, Any]:
    """Parse an Open-Meteo JSON object safely even when fields contain JSON `null`s."""
    root = _safe_dict(data)
    if not root:
        return offline_profile(city)

    cur = _safe_dict(root.get("current"))
    daily = _safe_dict(root.get("daily"))
    hourly_obj = _safe_dict(root.get("hourly"))
    hourly = _safe_list(hourly_obj.get("temperature_2m"))

    temp_c = _safe_float(cur.get("temperature_2m"), 14.0)
    cond = wmo_condition_label(_safe_int(cur.get("weather_code"), 0))
    low_c = _safe_float(_first_non_null(_safe_list(daily.get("temperature_2m_min"))), 11.0)
    high_c = _safe_float(_first_non_null(_safe_list(daily.get("temperature_2m_max"))), 18.0)
    if high_c < low_c:
        low_c, high_c = high_c, low_c

    sr_val = _first_non_null(_safe_list(daily.get("sunrise")))
    ss_val = _first_non_null(_safe_list(daily.get("sunset")))
    sr_raw = str(sr_val) if sr_val is not None else "2026-01-01T07:12"
    ss_raw = str(ss_val) if ss_val is not None else "2026-01-01T17:48"
    sunrise = sr_raw.split("T")[-1][:5] or "07:12"
    sunset = ss_raw.split("T")[-1][:5] or "17:48"

    # Collapse 24 hourly points into 12 crisp 2-hour normalized histogram buckets, skipping JSON nulls.
    buckets: list[float] = []
    span = max(1.0, high_c - low_c)
    if len(hourly) >= 24:
        valid_pairs = 0
        for i in range(12):
            v0 = hourly[i * 2]
            v1 = hourly[i * 2 + 1]
            nums = [
                _safe_float(v, float("nan"))
                for v in (v0, v1)
                if v is not None and not isinstance(v, bool)
            ]
            nums = [x for x in nums if x == x]  # filter NaN
            if nums:
                valid_pairs += 1
                avg = sum(nums) / len(nums)
            else:
                avg = temp_c
            buckets.append(round(max(0.14, min(1.0, (avg - low_c) / span)), 3))
        if valid_pairs == 0:
            buckets = offline_profile(city)["hourly_norm"]
    else:
        buckets = offline_profile(city)["hourly_norm"]

    return {
        "city": city,
        "temp_c": round(temp_c, 1),
        "cond": cond,
        "low_c": round(low_c, 1),
        "high_c": round(high_c, 1),
        "sunrise": sunrise,
        "sunset": sunset,
        "sunrise_min": hhmm_to_minutes(sunrise, 7 * 60 + 12),
        "sunset_min": hhmm_to_minutes(sunset, 17 * 60 + 48),
        "hourly_norm": buckets,
        "source": "open-meteo",
    }


def fetch_open_meteo(lat: float, lon: float, city: str) -> dict[str, Any]:
    if os.environ.get("SIGV_ISOLATED") == "1" or os.environ.get("SIGV_OFFLINE") == "1":
        return offline_profile(city)

    url = (
        "https://api.open-meteo.com/v1/forecast"
        f"?latitude={lat:.4f}&longitude={lon:.4f}"
        "&current=temperature_2m,weather_code"
        "&hourly=temperature_2m"
        "&daily=sunrise,sunset,temperature_2m_min,temperature_2m_max"
        "&forecast_days=1&timezone=auto"
    )
    req = urllib.request.Request(url, headers={"User-Agent": "sigv-weather-helper/0.1"})
    try:
        with urllib.request.urlopen(req, timeout=3.0) as resp:
            data = json.loads(resp.read(512 * 1024).decode("utf-8", errors="replace"))
    except (urllib.error.URLError, TimeoutError, ValueError, OSError):
        return offline_profile(city)

    try:
        return parse_open_meteo_payload(data, city)
    except (TypeError, ValueError, KeyError, IndexError):
        return offline_profile(city)


def main() -> int:
    helper_id = os.environ.get("SIGV_HELPER_ID", "weather-openmeteo")
    slot = os.environ.get("SIGV_HELPER_SLOT", "inbox.weather")
    default_city = os.environ.get("SIGV_WEATHER_CITY", "Local")
    default_lat = _safe_float(os.environ.get("SIGV_WEATHER_LAT"), 52.5200)
    default_lon = _safe_float(os.environ.get("SIGV_WEATHER_LON"), 13.4050)

    client = SigvHelperClient(
        helper_id=helper_id,
        slot=slot,
        capabilities=["push", "visibility-sleep", "action"],
    )
    client.install_signal_handlers()

    state_lock = threading.Lock()
    last_fetch_ts = 0.0
    acked = False
    retry_interval = float(REFRESH_INTERVAL_SECS)
    offline_backoff = OFFLINE_RETRY_INITIAL_SECS
    force_refresh = threading.Event()

    def current_refresh_interval() -> float:
        with state_lock:
            return retry_interval

    def push_weather(force_send: bool = False) -> None:
        nonlocal last_fetch_ts, retry_interval, offline_backoff
        city, lat, lon = load_location(default_city, default_lat, default_lon)
        payload = fetch_open_meteo(lat, lon, city)
        now = time.monotonic()
        intentionally_offline = (
            os.environ.get("SIGV_ISOLATED") == "1" or os.environ.get("SIGV_OFFLINE") == "1"
        )
        with state_lock:
            last_fetch_ts = now
            if payload.get("source") == "open-meteo" or intentionally_offline:
                offline_backoff = OFFLINE_RETRY_INITIAL_SECS
                retry_interval = float(REFRESH_INTERVAL_SECS)
            else:
                # Boot/offline transient failure: retry sooner when visible (30s -> 60s -> 120s -> 300s).
                retry_interval = offline_backoff
                offline_backoff = min(OFFLINE_RETRY_MAX_SECS, offline_backoff * 2.0)

        if client.send_data(payload, force=force_send):
            append_trace("weather_pushed", source=payload["source"], temp_c=payload["temp_c"])

    def handle_ack() -> None:
        nonlocal acked
        append_trace("ack", id=helper_id)
        # Delegate the single initial fetch to `worker()` so startup never double-fetches
        # and network I/O never stalls `run_reader_loop()`.
        with state_lock:
            acked = True
        force_refresh.set()
        client.wake()

    def handle_visibility(visible: bool, occluded: bool) -> None:
        sleeping = (not visible) or occluded
        append_trace("visibility", id=helper_id, visible=visible, occluded=occluded, sleeping=sleeping)
        if not sleeping:
            with state_lock:
                stale = acked and (time.monotonic() - last_fetch_ts) >= retry_interval
            if stale:
                force_refresh.set()
                client.wake()

    def handle_action(action: str, _arg: str) -> None:
        if action == "refresh":
            force_refresh.set()
            client.wake()

    def worker() -> None:
        while not client.stopped:
            with state_lock:
                is_acked = acked
            if not is_acked:
                client.wait_for_wake(timeout=None)
                continue
            if force_refresh.is_set():
                force_refresh.clear()
                push_weather(force_send=True)
                continue
            if client.is_sleeping:
                # Infinite kernel sleep while sigv-inbox is closed (0 wakeups/s!).
                client.wait_for_wake(timeout=None)
                continue
            with state_lock:
                elapsed = time.monotonic() - last_fetch_ts
                interval = retry_interval
            remaining = max(1.0, interval - elapsed)
            client.wait_for_wake(timeout=remaining)
            if not client.stopped and not client.is_sleeping and not force_refresh.is_set():
                with state_lock:
                    due = (time.monotonic() - last_fetch_ts) >= retry_interval
                if due:
                    push_weather(force_send=False)

    client.on_ack = handle_ack
    client.on_visibility = handle_visibility
    client.on_action = handle_action
    client.connect()

    bg = threading.Thread(target=worker, daemon=True)
    bg.start()
    client.run_reader_loop()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
