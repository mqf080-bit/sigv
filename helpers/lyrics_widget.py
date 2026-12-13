#!/usr/bin/env python3
"""Official SIGV M5 desktop lyrics widget (`slot = "widget:lyrics"`).

Renders into the `sigv-widget-lyrics` Wayland Layer-Shell surface with:
- Live MPRIS2 track detection (`playerctl` with bounded timeout) + synced `.lrc` playback
  (local sibling `.lrc`, `~/.local/share/lyrics/`, or cached `lrclib.net` lookup)
- Honest live state when no player is active or no synced lyrics exist (never faking a static song
  on a live desktop; deterministic sample lines are kept strictly for `SIGV_ISOLATED=1` harnesses)
- Interactive `Prev` / `Next` / `Sync` buttons routed via `DaemonToHelper::Action`
- Strict Zero-Idle occlusion sleep (0 wakeups/s whenever a window covers the workspace or closed)
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import stat
import subprocess
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from sigv_helper import SigvHelperClient, append_trace

SAMPLE_LYRICS: list[tuple[str, float]] = [
    ("♪ Instrumental cadence · warm Rhodes chords", 0.14),
    ("Drifting through twilight frequencies in 0px space", 0.36),
    ("Steady breakbeat pulse · zero overshoot rhythm", 0.62),
    ("Quiet nocturnal horizon · RC6 deep sleep ahead", 0.88),
]

LRC_TS_RE = re.compile(r"\[(\d{1,3}):(\d{2})(?:[.:](\d{1,3}))?\]")
MAX_LRC_BYTES = 256 * 1024
NEG_CACHE_TTL_SECS = 24 * 3600


@dataclass(frozen=True)
class TrackState:
    status: str
    artist: str
    title: str
    album: str
    length_secs: float
    position_secs: float
    url: str


def lyrics_cache_dir() -> Path:
    xdg = os.environ.get("XDG_CACHE_HOME")
    base = Path(xdg) if xdg else (Path.home() / ".cache")
    return base / "sigv" / "lyrics"


def parse_lrc(lrc_text: str) -> list[tuple[float, str]]:
    """Parse `[mm:ss.xx]` synced LRC lines sorted chronologically."""
    parsed: list[tuple[float, str]] = []
    for raw_line in lrc_text.replace("\r\n", "\n").splitlines():
        matches = list(LRC_TS_RE.finditer(raw_line))
        if not matches:
            continue
        lyric = LRC_TS_RE.sub("", raw_line).strip()
        if not lyric:
            continue
        for m in matches:
            mins = int(m.group(1))
            secs = int(m.group(2))
            frac_raw = m.group(3) or "0"
            if len(frac_raw) == 1:
                frac = int(frac_raw) / 10.0
            elif len(frac_raw) == 2:
                frac = int(frac_raw) / 100.0
            else:
                frac = int(frac_raw[:3]) / 1000.0
            parsed.append((mins * 60.0 + secs + frac, lyric))
    parsed.sort(key=lambda item: item[0])
    return parsed


def _read_bounded_text(path: Path) -> str | None:
    try:
        st = path.stat()
        if not stat.S_ISREG(st.st_mode):
            return None
        with path.open("rb") as fh:
            return fh.read(MAX_LRC_BYTES).decode("utf-8", errors="replace")
    except OSError:
        return None


def _sanitize_filename(raw: str) -> str:
    return re.sub(r'[\\/:*?"<>|\r\n]+', "_", raw).strip()


def _find_local_lrc(track: TrackState) -> list[tuple[float, str]]:
    candidates: list[Path] = []
    if track.url.lower().startswith("file://"):
        parsed = urllib.parse.urlparse(track.url)
        media_path = Path(urllib.parse.unquote(parsed.path))
        candidates.append(media_path.with_suffix(".lrc"))

    safe_artist = _sanitize_filename(track.artist)
    safe_title = _sanitize_filename(track.title)
    lyrics_dirs = [Path.home() / ".local/share/lyrics", lyrics_cache_dir()]
    for base in lyrics_dirs:
        if safe_artist and safe_title:
            candidates.append(base / f"{safe_artist} - {safe_title}.lrc")
        if safe_title:
            candidates.append(base / f"{safe_title}.lrc")

    for cand in candidates:
        text = _read_bounded_text(cand)
        if text:
            lines = parse_lrc(text)
            if lines:
                return lines
    return []


def _fetch_lrclib_cached(track: TrackState) -> tuple[list[tuple[float, str]], list[str]]:
    """Fetch synced/plain lyrics once per `(artist, title)` from lrclib.net with disk cache."""
    if (
        not track.title
        or os.environ.get("SIGV_ISOLATED") == "1"
        or os.environ.get("SIGV_OFFLINE") == "1"
        or os.environ.get("SIGV_LYRICS_ONLINE") == "0"
    ):
        return [], []

    key_src = f"{track.artist.lower().strip()}\0{track.title.lower().strip()}"
    cache_file = lyrics_cache_dir() / f"{hashlib.sha1(key_src.encode('utf-8')).hexdigest()[:16]}.json"

    if cache_file.exists():
        try:
            cached = json.loads(cache_file.read_text(encoding="utf-8"))
            if isinstance(cached, dict):
                synced_raw = str(cached.get("synced") or "")
                plain_raw = str(cached.get("plain") or "")
                if synced_raw:
                    return parse_lrc(synced_raw), []
                if plain_raw:
                    return [], [ln.strip() for ln in plain_raw.splitlines() if ln.strip()]
                fetched_at = float(cached.get("fetched_at") or 0.0)
                if (time.time() - fetched_at) < NEG_CACHE_TTL_SECS:
                    return [], []
        except (OSError, ValueError, TypeError):
            pass

    params: dict[str, str] = {"track_name": track.title}
    if track.artist:
        params["artist_name"] = track.artist
    if track.album:
        params["album_name"] = track.album
    if track.length_secs > 1.0:
        params["duration"] = str(int(round(track.length_secs)))

    url = "https://lrclib.net/api/get?" + urllib.parse.urlencode(params)
    req = urllib.request.Request(url, headers={"User-Agent": "SIGV-Lyrics/0.1"})
    synced_raw = ""
    plain_raw = ""
    should_cache = False
    try:
        with urllib.request.urlopen(req, timeout=2.5) as resp:
            data = json.loads(resp.read(MAX_LRC_BYTES).decode("utf-8", errors="replace"))
            if isinstance(data, dict):
                synced_raw = str(data.get("syncedLyrics") or "")
                plain_raw = str(data.get("plainLyrics") or "")
                should_cache = True
    except urllib.error.HTTPError as err:
        if err.code == 404:
            should_cache = True
    except (urllib.error.URLError, TimeoutError, ValueError, OSError):
        return [], []

    if should_cache:
        try:
            cache_file.parent.mkdir(parents=True, exist_ok=True)
            tmp = cache_file.with_suffix(f".{os.getpid()}.tmp")
            tmp.write_text(
                json.dumps(
                    {"fetched_at": time.time(), "synced": synced_raw, "plain": plain_raw},
                    ensure_ascii=False,
                ),
                encoding="utf-8",
            )
            tmp.replace(cache_file)
        except OSError:
            pass

    if synced_raw:
        return parse_lrc(synced_raw), []
    if plain_raw:
        return [], [ln.strip() for ln in plain_raw.splitlines() if ln.strip()]
    return [], []


def query_mpris_track() -> TrackState | None:
    """Query active MPRIS2 player state via `playerctl` with a strict 1.5s timeout."""
    env = {**os.environ, "LC_ALL": "C"}
    fmt = "{{status}}\t{{artist}}\t{{title}}\t{{album}}\t{{mpris:length}}\t{{position}}\t{{xesam:url}}"
    try:
        proc = subprocess.run(
            ["playerctl", "metadata", "--format", fmt],
            env=env,
            capture_output=True,
            text=True,
            timeout=1.5,
            check=False,
        )
    except (OSError, subprocess.SubprocessError):
        return None
    if proc.returncode != 0:
        return None
    line = proc.stdout.strip().splitlines()
    if not line:
        return None
    parts = line[0].split("\t")
    while len(parts) < 7:
        parts.append("")
    status, artist, title, album, len_raw, pos_raw, url = parts[:7]
    if not title.strip() and status.lower() == "stopped":
        return None
    try:
        length_secs = max(0.0, float(len_raw) / 1_000_000.0) if len_raw.strip() else 0.0
    except ValueError:
        length_secs = 0.0
    try:
        position_secs = max(0.0, float(pos_raw) / 1_000_000.0) if pos_raw.strip() else 0.0
    except ValueError:
        position_secs = 0.0
    return TrackState(
        status=status.strip() or "Stopped",
        artist=artist.strip(),
        title=title.strip() or "Unknown Track",
        album=album.strip(),
        length_secs=length_secs,
        position_secs=position_secs,
        url=url.strip(),
    )


def select_synced_index(synced: list[tuple[float, str]], pos_secs: float) -> int:
    idx = 0
    for i, (ts, _) in enumerate(synced):
        if ts <= pos_secs + 0.15:
            idx = i
        else:
            break
    return idx


def build_isolated_payload(line_idx: int, sleeping: bool) -> dict[str, Any]:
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


def build_live_payload(
    track: TrackState | None,
    synced: list[tuple[float, str]],
    plain: list[str],
    line_offset: int,
    sleeping: bool,
) -> tuple[dict[str, Any], float | None]:
    actions = [
        {"id": "prev_line", "label": "‹ Prev"},
        {"id": "next_line", "label": "Next ›"},
        {"id": "refresh", "label": "Sync"},
    ]
    if track is None:
        return (
            {
                "title": "LYRICS · IDLE",
                "subtitle": "No active MPRIS2 player",
                "lines": ["Start playback to sync lyrics", "Local .lrc & lrclib.net ready"],
                "badge": "SLEEP" if sleeping else "IDLE",
                "progress": 0.0,
                "accent": "secondary",
                "anchor": "bottom-left",
                "width": 336,
                "height": 134,
                "actions": actions,
            },
            3.0,
        )

    progress = (
        max(0.0, min(1.0, track.position_secs / track.length_secs))
        if track.length_secs > 0.5
        else 0.0
    )
    playing = track.status.lower() == "playing"
    badge = "SLEEP" if sleeping else ("SYNC" if playing else "PAUSED")
    subtitle = " · ".join(p for p in (track.artist, track.album) if p) or "MPRIS2"
    next_wake: float | None = 3.0 if playing else 5.0

    if synced:
        base_idx = select_synced_index(synced, track.position_secs)
        idx = max(0, min(len(synced) - 1, base_idx + line_offset))
        cur_line = synced[idx][1]
        next_line = synced[idx + 1][1] if idx + 1 < len(synced) else "♪"
        lines = [cur_line, f"Next: {next_line}"]
        if playing and idx + 1 < len(synced):
            delta = synced[idx + 1][0] - track.position_secs
            next_wake = max(0.35, min(2.5, delta))
    elif plain:
        idx = max(0, min(len(plain) - 1, line_offset))
        cur_line = plain[idx]
        next_line = plain[idx + 1] if idx + 1 < len(plain) else "♪"
        lines = [cur_line, f"Next: {next_line}"]
    else:
        lines = ["No synced lyrics found for this track", "Place a .lrc in ~/.local/share/lyrics/"]

    return (
        {
            "title": f"LYRICS · {track.title.upper()[:28]}",
            "subtitle": subtitle[:42],
            "lines": lines,
            "badge": badge,
            "progress": round(progress, 3),
            "accent": "vivid" if playing else "secondary",
            "anchor": "bottom-left",
            "width": 336,
            "height": 134,
            "actions": actions,
        },
        next_wake,
    )


def main() -> int:
    helper_id = os.environ.get("SIGV_HELPER_ID", "lyrics")
    slot = os.environ.get("SIGV_HELPER_SLOT", "widget:lyrics")
    isolated = os.environ.get("SIGV_ISOLATED") == "1"

    client = SigvHelperClient(
        helper_id=helper_id,
        slot=slot,
        capabilities=["push", "visibility-sleep", "action"],
    )
    client.install_signal_handlers()

    state_lock = threading.Lock()
    line_offset = 0
    force_refresh = threading.Event()
    acked = False
    cached_key: tuple[str, str, str] | None = None
    cached_synced: list[tuple[float, str]] = []
    cached_plain: list[str] = []

    def push_isolated(force_send: bool) -> None:
        with state_lock:
            idx = line_offset
        client.send_data(build_isolated_payload(idx, sleeping=client.is_sleeping), force=force_send)

    def push_live(force_send: bool) -> float | None:
        nonlocal cached_key, cached_synced, cached_plain
        track = query_mpris_track()
        if track is not None:
            key = (track.artist, track.title, track.url)
            if key != cached_key:
                synced = _find_local_lrc(track)
                plain: list[str] = []
                if not synced:
                    synced, plain = _fetch_lrclib_cached(track)
                cached_key = key
                cached_synced = synced
                cached_plain = plain
        with state_lock:
            off = line_offset
        payload, next_wake = build_live_payload(
            track, cached_synced, cached_plain, off, sleeping=client.is_sleeping
        )
        client.send_data(payload, force=force_send)
        return next_wake

    def handle_ack() -> None:
        nonlocal acked
        append_trace("ack", id=helper_id)
        with state_lock:
            acked = True
        if isolated:
            push_isolated(force_send=True)
        else:
            force_refresh.set()
            client.wake()

    def handle_visibility(visible: bool, occluded: bool) -> None:
        sleeping = (not visible) or occluded
        append_trace("visibility", id=helper_id, visible=visible, occluded=occluded, sleeping=sleeping)
        if not sleeping:
            if isolated:
                push_isolated(force_send=False)
            else:
                force_refresh.set()
                client.wake()

    def handle_action(action: str, _arg: str) -> None:
        nonlocal line_offset, cached_key
        with state_lock:
            if action == "next_line":
                line_offset += 1
            elif action == "prev_line":
                line_offset -= 1
            elif action == "refresh":
                line_offset = 0
                cached_key = None
            idx = line_offset
        append_trace("action", id=helper_id, action=action, line_idx=idx)
        if isolated:
            push_isolated(force_send=True)
        else:
            force_refresh.set()
            client.wake()

    def live_worker() -> None:
        while not client.stopped:
            with state_lock:
                is_acked = acked
            if not is_acked or (client.is_sleeping and not force_refresh.is_set()):
                # Strict Zero-Idle when hidden or occluded (0 wakeups/s).
                client.wait_for_wake(timeout=None)
                continue
            forced = force_refresh.is_set()
            force_refresh.clear()
            next_wake = push_live(force_send=forced)
            if not client.stopped and not force_refresh.is_set():
                client.wait_for_wake(timeout=None if client.is_sleeping else next_wake)

    client.on_ack = handle_ack
    client.on_visibility = handle_visibility
    client.on_action = handle_action
    client.connect()

    if not isolated:
        bg = threading.Thread(target=live_worker, daemon=True)
        bg.start()
    client.run_reader_loop()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
