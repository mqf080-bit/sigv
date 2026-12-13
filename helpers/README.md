# SIGV Python Helpers & `sigv-widget-*` SDK

All SIGV Python helpers run inside the isolated `helpers/.venv` environment managed by `uv` and speak newline-delimited JSON (**JSON-Lines**) over `$SIGV_RUNTIME_DIR/widgets.sock`.

## Included Official Helpers

| Script | Helper ID | Slot | Purpose |
|---|---|---|---|
| `weather_openmeteo.py` | `weather-openmeteo` | `inbox.weather` | Live Open-Meteo current temp, hi/lo, sunrise/sunset & 12-bucket hourly histogram; null-safe parser, boot offline backoff retry, re-reads `widgets.toml` location each fetch (0 wakeups/s while `sigv-inbox` is closed) |
| `agenda_local.py` | `agenda-local` | `inbox.agenda` | Local `$XDG_CONFIG_HOME/sigv/agenda.json` + read-only `.ics` feeds (`TZID`/`RRULE`/`VALARM`-safe, async background sync, 2 MiB cap) + optional CalDAV (`uv sync --extra caldav`) feeding `sigv-inbox` event dots & `.cal-slot` quick-add `+` |
| `lyrics_widget.py` | `lyrics` | `widget:lyrics` | Standalone `sigv-widget-lyrics` desktop card syncing live MPRIS2 playback with local `.lrc` files or cached `lrclib.net` lyrics, `Prev`/`Next`/`Sync` actions & workspace occlusion sleep |
| `custom_widget_template.py` | `custom-template` | `widget:custom` | Minimal starter template for user-authored `sigv-widget-*` surfaces |

## Enabling a Standalone Widget in `widgets.toml`

```toml
auto_start_helpers = true
occluded_auto_sleep = true
max_restart_attempts = 5
panel_slots = ["inbox.weather", "inbox.agenda"]

[[standalone]]
id = "lyrics"
enabled = true
layer = "bottom"
provider = "lyrics"
occluded_auto_sleep = true
anchor = "bottom-left"
margin = [20, 20, 56, 20]
width = 336
height = 134
```

Toggle any widget live at runtime:
```bash
sigv toggle widget:lyrics
sigv helper action lyrics next_line
sigv helper list
```
