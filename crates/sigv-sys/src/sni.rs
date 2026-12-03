//! Full freedesktop / KDE `StatusNotifierItem` (SNI) client hydration, ARGB32 pixmap decoding,
//! and built-in `org.kde.StatusNotifierWatcher` host for standalone Niri sessions.
//!
//! - When another watcher already owns `org.kde.StatusNotifierWatcher` (e.g. host KDE Plasma
//!   under `--live=tray` or `mock_bus.py` in isolated sandbox), SIGV never hijacks it — it
//!   registers as a passive host and hydrates items cleanly.
//! - When no watcher exists (standalone Niri / Arch VM), SIGV serves `org.kde.StatusNotifierWatcher`
//!   at `/StatusNotifierWatcher` so Fcitx5, Clash/Mihomo, Telegram, Steam, Discord, etc. all work.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use zbus::zvariant::{OwnedObjectPath, OwnedValue, Structure};
use zbus::{Connection, interface};

use crate::TrayItem;

/// Parse a raw watcher entry (`"service/path"`, `":1.42/StatusNotifierItem"`, or `"service"`)
/// into `(service_name, object_path)`.
pub fn parse_sni_service_and_path(raw: &str) -> (String, String) {
    let trimmed = raw.trim();
    if let Some(slash) = trimmed.find('/') {
        let svc = trimmed[..slash].to_string();
        let path = trimmed[slash..].to_string();
        if !svc.is_empty() && path.starts_with('/') {
            return (svc, path);
        }
    }
    (trimmed.to_string(), "/StatusNotifierItem".to_string())
}

/// Convert SNI network-byte-order `ARGB32` pixels into straight-alpha `RGBA8`.
pub fn argb32_to_rgba8(width: u32, height: u32, argb: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if width == 0 || height == 0 || width > 512 || height > 512 {
        return None;
    }
    let expected = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
    if argb.len() != expected {
        return None;
    }
    let mut rgba = Vec::with_capacity(expected);
    for &[a, r, g, b] in argb.as_chunks::<4>().0 {
        // SNI IconPixmap wire order: [A, R, G, B] (network/big-endian ARGB32)
        rgba.push(r);
        rgba.push(g);
        rgba.push(b);
        rgba.push(a);
    }
    Some((width, height, rgba))
}

/// Pick the best pixmap candidate closest to `target_px` (preferring `>= target_px` to avoid upscaling).
fn pick_best_pixmap(
    pixmaps: Vec<(i32, i32, Vec<u8>)>,
    target_px: i32,
) -> Option<(u32, u32, Arc<Vec<u8>>)> {
    let mut best: Option<(i32, u32, u32, Vec<u8>)> = None;
    for (w, h, bytes) in pixmaps {
        if w <= 0 || h <= 0 || w > 512 || h > 512 {
            continue;
        }
        let Some((uw, uh, rgba)) = argb32_to_rgba8(w as u32, h as u32, &bytes) else {
            continue;
        };
        let dim = w.min(h);
        // Score: prefer smallest icon >= target_px; otherwise largest icon < target_px.
        let score = if dim >= target_px {
            dim - target_px
        } else {
            10_000 + (target_px - dim)
        };
        if best.as_ref().is_none_or(|(bs, _, _, _)| score < *bs) {
            best = Some((score, uw, uh, rgba));
        }
    }
    best.map(|(_, w, h, rgba)| (w, h, Arc::new(rgba)))
}

fn decode_pixmap_array(val: &OwnedValue) -> Vec<(i32, i32, Vec<u8>)> {
    let Ok(arr) = Vec::<OwnedValue>::try_from(val.try_clone().unwrap_or_else(|_| OwnedValue::from(0u8))) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr {
        let Ok(st) = Structure::try_from(item) else {
            continue;
        };
        let fields = st.fields();
        if fields.len() < 3 {
            continue;
        }
        let Ok(w) = i32::try_from(&fields[0]) else {
            continue;
        };
        let Ok(h) = i32::try_from(&fields[1]) else {
            continue;
        };
        let Ok(bytes) = Vec::<u8>::try_from(fields[2].try_clone().unwrap_or_else(|_| zbus::zvariant::Value::from(0u8))) else {
            continue;
        };
        out.push((w, h, bytes));
    }
    out
}

fn clean_fallback_label(raw: &str) -> String {
    raw.split('/')
        .next()
        .unwrap_or(raw)
        .rsplit('.')
        .next()
        .unwrap_or(raw)
        .to_string()
}

/// Hydrate a single SNI item's properties (`Id`, `Title`, `IconName`, `IconThemePath`,
/// `IconPixmap`, `Status`, `Menu`) in one `Properties.GetAll` D-Bus call.
async fn hydrate_sni_item(session: &Connection, raw_id: String) -> TrayItem {
    let (service, object_path) = parse_sni_service_and_path(&raw_id);
    let fallback_label = clean_fallback_label(&raw_id);

    let props = fetch_sni_props(session, &service, &object_path, "org.kde.StatusNotifierItem")
        .await
        .or_else(|| None);
    let props = match props {
        Some(p) => Some(p),
        None => {
            fetch_sni_props(
                session,
                &service,
                &object_path,
                "org.freedesktop.StatusNotifierItem",
            )
            .await
        }
    };

    let Some(map) = props else {
        let app_key = if !service.is_empty() && !service.starts_with(':') {
            service.to_ascii_lowercase()
        } else {
            fallback_label.trim().to_ascii_lowercase()
        };
        return TrayItem {
            id: raw_id,
            app_key,
            service,
            object_path,
            label: fallback_label,
            icon_name: None,
            icon_theme_path: None,
            icon_rgba: None,
            menu_path: None,
            active: true,
        };
    };

    let get_str = |key: &str| -> Option<String> {
        let v = map.get(key)?.try_clone().ok()?;
        let s = String::try_from(v).ok()?;
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    };

    let status = get_str("Status").unwrap_or_else(|| "Active".into());
    let active = !status.eq_ignore_ascii_case("Passive");
    let attention = status.eq_ignore_ascii_case("NeedsAttention");

    let title = get_str("Title");
    let app_id = get_str("Id");
    let label = title
        .clone()
        .or_else(|| app_id.clone())
        .unwrap_or_else(|| fallback_label.clone());

    let icon_name = if attention {
        get_str("AttentionIconName").or_else(|| get_str("IconName"))
    } else {
        get_str("IconName")
    };
    let icon_theme_path = get_str("IconThemePath");

    let app_key = app_id
        .or_else(|| (!service.is_empty() && !service.starts_with(':')).then(|| service.clone()))
        .or(title)
        .or_else(|| icon_name.clone())
        .unwrap_or(fallback_label)
        .trim()
        .to_ascii_lowercase();

    let pix_val = if attention {
        map.get("AttentionIconPixmap")
            .or_else(|| map.get("IconPixmap"))
    } else {
        map.get("IconPixmap")
    };
    let icon_rgba = pix_val
        .map(decode_pixmap_array)
        .and_then(|arr| pick_best_pixmap(arr, 24));

    let menu_path = map
        .get("Menu")
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| {
            OwnedObjectPath::try_from(v.try_clone().ok()?)
                .map(|p| p.as_str().to_string())
                .or_else(|_| String::try_from(v))
                .ok()
        })
        .filter(|p| !p.is_empty() && p != "/");

    TrayItem {
        id: raw_id,
        app_key,
        service,
        object_path,
        label,
        icon_name,
        icon_theme_path,
        icon_rgba,
        menu_path,
        active,
    }
}

async fn fetch_sni_props(
    session: &Connection,
    service: &str,
    object_path: &str,
    iface: &str,
) -> Option<HashMap<String, OwnedValue>> {
    if let Ok(reply) = session
        .call_method(
            Some(service),
            object_path,
            Some("org.freedesktop.DBus.Properties"),
            "GetAll",
            &(iface,),
        )
        .await
        && let Ok(map) = reply.body().deserialize::<HashMap<String, OwnedValue>>()
        && !map.is_empty()
    {
        return Some(map);
    }

    // Fallback for Electron/AppIndicator trays that fail `GetAll`: query essential keys individually.
    let mut map = HashMap::new();
    for prop in [
        "Id",
        "Title",
        "Status",
        "IconName",
        "IconThemePath",
        "IconPixmap",
        "AttentionIconName",
        "AttentionIconPixmap",
        "Menu",
    ] {
        if let Ok(reply) = session
            .call_method(
                Some(service),
                object_path,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &(iface, prop),
            )
            .await
            && let Ok(val) = reply.body().deserialize::<OwnedValue>()
        {
            map.insert(prop.to_string(), val);
        }
    }
    if map.is_empty() { None } else { Some(map) }
}

/// Read all registered SNI items from `org.kde.StatusNotifierWatcher` and hydrate their icons & labels.
pub async fn read_all_sni_items(
    session: &Connection,
    local_watcher: Option<&Arc<Mutex<Vec<String>>>>,
) -> Option<Vec<TrayItem>> {
    let raw_ids: Vec<String> = if let Some(store) = local_watcher {
        store.lock().ok().map(|g| g.clone()).unwrap_or_default()
    } else {
        let reply = session
            .call_method(
                Some("org.kde.StatusNotifierWatcher"),
                "/StatusNotifierWatcher",
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &(
                    "org.kde.StatusNotifierWatcher",
                    "RegisteredStatusNotifierItems",
                ),
            )
            .await
            .ok()?;
        let val = reply.body().deserialize::<OwnedValue>().ok()?;
        Vec::<String>::try_from(val).ok()?
    };

    let mut out = Vec::with_capacity(raw_ids.len());
    for raw_id in raw_ids {
        out.push(hydrate_sni_item(session, raw_id).await);
    }
    Some(out)
}

/// Activate an SNI tray item (`Activate` for primary click; `ContextMenu` with `SecondaryActivate` fallback for right-click).
pub async fn activate_sni_item(
    session: &Connection,
    service: &str,
    object_path: &str,
    x: i32,
    y: i32,
    secondary: bool,
) {
    let (primary_method, fallback_method) = if secondary {
        ("ContextMenu", "SecondaryActivate")
    } else {
        ("Activate", "ContextMenu")
    };
    let res = session
        .call_method(
            Some(service),
            object_path,
            Some("org.kde.StatusNotifierItem"),
            primary_method,
            &(x, y),
        )
        .await;
    if res.is_err() {
        let _ = session
            .call_method(
                Some(service),
                object_path,
                Some("org.kde.StatusNotifierItem"),
                fallback_method,
                &(x, y),
            )
            .await;
    }
}

/* ---------------------------------------------------------------- Built-in StatusNotifierWatcher */

struct SigvStatusNotifierWatcher {
    items: Arc<Mutex<Vec<String>>>,
    on_change: Arc<dyn Fn() + Send + Sync>,
}

#[interface(name = "org.kde.StatusNotifierWatcher")]
impl SigvStatusNotifierWatcher {
    async fn register_status_notifier_item(
        &self,
        service: &str,
        #[zbus(header)] hdr: zbus::message::Header<'_>,
        #[zbus(signal_emitter)] ctxt: zbus::object_server::SignalEmitter<'_>,
    ) {
        let full_id = if service.starts_with('/') {
            let sender = hdr
                .sender()
                .map(|s| s.as_str())
                .unwrap_or_default();
            if sender.is_empty() {
                return;
            }
            format!("{sender}{service}")
        } else if service.contains('/') {
            service.to_string()
        } else {
            format!("{service}/StatusNotifierItem")
        };

        let inserted = if let Ok(mut guard) = self.items.lock() {
            if !guard.iter().any(|x| x == &full_id) {
                guard.push(full_id.clone());
                true
            } else {
                false
            }
        } else {
            false
        };
        if inserted {
            let _ = Self::status_notifier_item_registered(&ctxt, &full_id).await;
            (self.on_change)();
        }
    }

    async fn register_status_notifier_host(
        &self,
        _service: &str,
        #[zbus(signal_emitter)] ctxt: zbus::object_server::SignalEmitter<'_>,
    ) {
        let _ = Self::status_notifier_host_registered(&ctxt).await;
    }

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        self.items
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }

    #[zbus(signal)]
    async fn status_notifier_item_registered(
        ctxt: &zbus::object_server::SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_item_unregistered(
        ctxt: &zbus::object_server::SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_host_registered(
        ctxt: &zbus::object_server::SignalEmitter<'_>,
    ) -> zbus::Result<()>;
}

/// Attempt to host `org.kde.StatusNotifierWatcher` on `session` ONLY when no existing watcher
/// (such as KDE Plasma or `mock_bus.py`) owns it.
///
/// Returns `Some(items_store)` when SIGV became the active watcher; `None` when yielding to an
/// existing watcher (after registering ourselves as a passive `StatusNotifierHost`).
pub async fn maybe_host_sni_watcher(
    session: &Connection,
    on_change: Arc<dyn Fn() + Send + Sync>,
) -> Option<Arc<Mutex<Vec<String>>>> {
    let proxy = zbus::fdo::DBusProxy::new(session).await.ok()?;
    let watcher_name =
        zbus::names::WellKnownName::try_from("org.kde.StatusNotifierWatcher").ok()?;

    if proxy.name_has_owner(watcher_name.clone().into()).await.unwrap_or(false) {
        // Yield gracefully to existing watcher (host KDE or mock_bus) and announce SIGV as a host.
        let host_name = format!("org.sigv.StatusNotifierHost-{}", std::process::id());
        let _ = session
            .call_method(
                Some("org.kde.StatusNotifierWatcher"),
                "/StatusNotifierWatcher",
                Some("org.kde.StatusNotifierWatcher"),
                "RegisterStatusNotifierHost",
                &(host_name.as_str(),),
            )
            .await;
        return None;
    }

    let items = Arc::new(Mutex::new(Vec::new()));
    let iface = SigvStatusNotifierWatcher {
        items: Arc::clone(&items),
        on_change,
    };
    if session
        .object_server()
        .at("/StatusNotifierWatcher", iface)
        .await
        .is_err()
    {
        return None;
    }
    if session.request_name(watcher_name).await.is_err() {
        return None;
    }
    eprintln!("[sigv-sys] serving built-in org.kde.StatusNotifierWatcher on session D-Bus");
    Some(items)
}

/// Remove any registered SNI items owned by a vanished D-Bus name (`NameOwnerChanged` with empty new owner).
pub fn prune_vanished_sni_owner(store: &Arc<Mutex<Vec<String>>>, vanished_name: &str) -> bool {
    if vanished_name.is_empty() {
        return false;
    }
    let Ok(mut guard) = store.lock() else {
        return false;
    };
    let before = guard.len();
    guard.retain(|raw| {
        let (svc, _) = parse_sni_service_and_path(raw);
        svc != vanished_name
    });
    guard.len() != before
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sni_service_and_path_variants() {
        assert_eq!(
            parse_sni_service_and_path(":1.84/StatusNotifierItem"),
            (":1.84".into(), "/StatusNotifierItem".into())
        );
        assert_eq!(
            parse_sni_service_and_path(":1.99/org/ayatana/NotificationItem/clash_verge"),
            (
                ":1.99".into(),
                "/org/ayatana/NotificationItem/clash_verge".into()
            )
        );
        assert_eq!(
            parse_sni_service_and_path("org.fcitx.Fcitx5"),
            ("org.fcitx.Fcitx5".into(), "/StatusNotifierItem".into())
        );
    }

    #[test]
    fn converts_argb32_network_bytes_to_rgba8() {
        // 1x1 pixel: A=0xFF, R=0x11, G=0x22, B=0x33
        let (w, h, rgba) = argb32_to_rgba8(1, 1, &[0xFF, 0x11, 0x22, 0x33]).expect("valid argb");
        assert_eq!((w, h), (1, 1));
        assert_eq!(rgba, vec![0x11, 0x22, 0x33, 0xFF]);
        assert!(argb32_to_rgba8(0, 1, &[]).is_none());
        assert!(argb32_to_rgba8(2, 2, &[0; 8]).is_none());
    }
}
