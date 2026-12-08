#!/usr/bin/env python3
"""Official SIGV M5 Open-Meteo weather helper (`slot = "inbox.weather"`).

Features:
- Fetches live current temperature, condition code, hi/lo range, sunrise/sunset, and 12-bucket
  hourly temperature profile from Open-Meteo (zero API key required, pure stdlib `urllib`).
- Falls back cleanly to a deterministic local diurnal profile when offline or `SIGV_ISOLATED=1`.
- Strict Zero-Idle sleep: blocks completely while `sigv-inbox` is hidden (`0 wakeups/s`),
  refreshing only when `sigv-inbox` opens and cache age exceeds 20 minutes or on `"refresh"`.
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


def load_location(default_city: str, default_lat: float, default_lon: float) -> tuple[str, float, float]:
    """Read `widgets.toml` on every fetch so Settings changes apply without a helper restart."""
    try:
        path = resolve_config_dir() / "widgets.toml"
        cfg = tomllib.loads(path.read_text(encoding="utf-8"))
        city = str(cfg.get("weather_city", default_city)).strip() or default_city
        lat = float(cfg.get("weather_lat", default_lat))
        lon = float(cfg.get("weather_lon", default_lon))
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
            data = json.loads(resp.read().decode("utf-8"))
    except (urllib.error.URLError, TimeoutError, ValueError, OSError):
        return offline_profile(city)

    cur = data.get("current", {})
    daily = data.get("daily", {})
    hourly = data.get("hourly", {}).get("temperature_2m", [])

    temp_c = float(cur.get("temperature_2m", 14.0))
    cond = wmo_condition_label(int(cur.get("weather_code", 0)))
    low_c = float((daily.get("temperature_2m_min") or [11.0])[0])
    high_c = float((daily.get("temperature_2m_max") or [18.0])[0])

    sr_raw = str((daily.get("sunrise") or ["2026-01-01T07:12"])[0])
    ss_raw = str((daily.get("sunset") or ["2026-01-01T17:48"])[0])
    sunrise = sr_raw.split("T")[-1][:5]
    sunset = ss_raw.split("T")[-1][:5]

    # Collapse 24 hourly points into 12 crisp 2-hour normalized histogram buckets.
    buckets: list[float] = []
    span = max(1.0, high_c - low_c)
    if len(hourly) >= 24:
        for i in range(12):
            avg = (float(hourly[i * 2]) + float(hourly[i * 2 + 1])) * 0.5
            buckets.append(round(max(0.14, min(1.0, (avg - low_c) / span)), 3))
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


def main() -> int:
    helper_id = os.environ.get("SIGV_HELPER_ID", "weather-openmeteo")
    slot = os.environ.get("SIGV_HELPER_SLOT", "inbox.weather")
    default_city = os.environ.get("SIGV_WEATHER_CITY", "Local")
    default_lat = float(os.environ.get("SIGV_WEATHER_LAT", "52.5200"))
    default_lon = float(os.environ.get("SIGV_WEATHER_LON", "13.4050"))

    client = SigvHelperClient(
        helper_id=helper_id,
        slot=slot,
        capabilities=["push", "visibility-sleep", "action"],
    )
    client.install_signal_handlers()

    last_fetch_ts = 0.0
    force_refresh = threading.Event()

    def push_weather(force_send: bool = False) -> None:
        nonlocal last_fetch_ts
        city, lat, lon = load_location(default_city, default_lat, default_lon)
        payload = fetch_open_meteo(lat, lon, city)
        last_fetch_ts = time.monotonic()
        if client.send_data(payload, force=force_send):
            append_trace("weather_pushed", source=payload["source"], temp_c=payload["temp_c"])

    def handle_ack() -> None:
        append_trace("ack", id=helper_id)
        # Seed initial weather snapshot once so sigv-inbox opens with live data immediately.
        push_weather(force_send=True)

    def handle_visibility(visible: bool, occluded: bool) -> None:
        sleeping = (not visible) or occluded
        append_trace("visibility", id=helper_id, visible=visible, occluded=occluded, sleeping=sleeping)
        if not sleeping and (time.monotonic() - last_fetch_ts) >= REFRESH_INTERVAL_SECS:
            force_refresh.set()

    def handle_action(action: str, _arg: str) -> None:
        if action == "refresh":
            force_refresh.set()

    def worker() -> None:
        while not client.stopped:
            if client.is_sleeping and not force_refresh.is_set():
                # Infinite kernel sleep while sigv-inbox is closed (0 wakeups/s!).
                client.wait_for_wake(timeout=None)
                continue
            if force_refresh.is_set():
                force_refresh.clear()
                push_weather(force_send=True)
                continue
            elapsed = time.monotonic() - last_fetch_ts
            remaining = max(1.0, REFRESH_INTERVAL_SECS - elapsed)
            client.wait_for_wake(timeout=remaining)
            if not client.stopped and not client.is_sleeping:
                if (time.monotonic() - last_fetch_ts) >= REFRESH_INTERVAL_SECS:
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
