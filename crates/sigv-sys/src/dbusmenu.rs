//! `com.canonical.dbusmenu` client for native SIGV `0px` SNI tray context menus.
//!
//! Fetches structured menu layouts (`AboutToShow` + `GetLayout`) and dispatches
//! `Event("clicked")` activations over the session D-Bus without external UI toolkits.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use zbus::Connection;
use zbus::zvariant::{OwnedValue, Value};

const DBUSMENU_IFACE: &str = "com.canonical.dbusmenu";
const ABOUT_TO_SHOW_TIMEOUT: Duration = Duration::from_millis(400);
const DBUSMENU_CALL_TIMEOUT: Duration = Duration::from_millis(1200);
const DBUSMENU_TOTAL_BUDGET: Duration = Duration::from_millis(2500);
const MAX_LAZY_SUBMENUS: usize = 8;

struct TimerCancelGuard(Arc<(Mutex<bool>, Condvar)>);

impl Drop for TimerCancelGuard {
    fn drop(&mut self) {
        if let Ok(mut done) = self.0.0.lock() {
            *done = true;
            self.0.1.notify_one();
        }
    }
}

/// Race a D-Bus future against a hard wall-clock timeout without leaking sleeping threads once
/// the call completes.
pub(crate) async fn timeout_future<T, F>(dur: Duration, fut: F) -> Option<T>
where
    F: Future<Output = T>,
{
    let (tx, rx) = async_channel::bounded::<()>(1);
    let cancel = Arc::new((Mutex::new(false), Condvar::new()));
    let cancel_bg = Arc::clone(&cancel);
    let _guard = TimerCancelGuard(cancel);
    let _ = std::thread::Builder::new()
        .name("sigv-dbusmenu-tmo".into())
        .spawn(move || {
            let (lock, cv) = &*cancel_bg;
            let Ok(mut done) = lock.lock() else {
                return;
            };
            let deadline = Instant::now() + dur;
            while !*done {
                let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                    break;
                };
                if rem.is_zero() {
                    break;
                }
                match cv.wait_timeout(done, rem) {
                    Ok((g, _)) => done = g,
                    Err(_) => return,
                }
            }
            if !*done {
                let _ = tx.try_send(());
            }
        });

    futures_lite::future::or(
        async move { Some(fut.await) },
        async move {
            let _ = rx.recv().await;
            None
        },
    )
    .await
}

/// Single item inside a `com.canonical.dbusmenu` tree (top-level or 1st-level submenu).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrayMenuEntry {
    pub id: i32,
    pub label: String,
    pub enabled: bool,
    pub is_separator: bool,
    /// Optional toggle style (`"checkmark"` or `"radio"`).
    pub toggle_type: Option<String>,
    /// `1` = checked, `0` = unchecked, `-1` = indeterminate.
    pub toggle_state: i32,
    pub has_submenu: bool,
    pub children: Vec<TrayMenuEntry>,
}

/// Fetched menu snapshot for a specific SNI tray item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrayMenuSnapshot {
    pub item_id: String,
    pub service: String,
    pub menu_path: String,
    pub entries: Vec<TrayMenuEntry>,
    /// Monotonic fetch sequence incremented on every completed `TrayMenuFetch`.
    pub revision: u64,
}

type RawLayoutNode = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

/// Strip GTK/Qt mnemonic underscores (`"_Quit"` -> `"Quit"`, `"A__B"` -> `"A_B"`).
pub fn clean_menu_label(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '_' {
            if chars.peek() == Some(&'_') {
                let _ = chars.next();
                out.push('_');
            }
            // Single underscore is a mnemonic prefix; skip it.
        } else {
            out.push(ch);
        }
    }
    out.trim().to_string()
}

fn collapse_separators(mut entries: Vec<TrayMenuEntry>) -> Vec<TrayMenuEntry> {
    let mut out: Vec<TrayMenuEntry> = Vec::with_capacity(entries.len());
    for entry in entries.drain(..) {
        if entry.is_separator {
            if out.is_empty() || out.last().is_some_and(|e| e.is_separator) {
                continue;
            }
            out.push(entry);
        } else {
            out.push(entry);
        }
    }
    while out.last().is_some_and(|e| e.is_separator) {
        out.pop();
    }
    out
}

fn unwrap_variant<'a>(mut v: &'a Value<'a>) -> &'a Value<'a> {
    while let Value::Value(inner) = v {
        v = inner.as_ref();
    }
    v
}

fn value_as_str(v: &Value<'_>) -> Option<String> {
    match unwrap_variant(v) {
        Value::Str(s) => Some(s.as_str().to_string()),
        _ => None,
    }
}

fn value_as_bool(v: &Value<'_>) -> Option<bool> {
    match unwrap_variant(v) {
        Value::Bool(b) => Some(*b),
        Value::I32(n) => Some(*n != 0),
        Value::U32(n) => Some(*n != 0),
        _ => None,
    }
}

fn value_as_i32(v: &Value<'_>) -> Option<i32> {
    match unwrap_variant(v) {
        Value::I32(n) => Some(*n),
        Value::U32(n) => i32::try_from(*n).ok(),
        Value::I16(n) => Some(i32::from(*n)),
        Value::U16(n) => Some(i32::from(*n)),
        Value::U8(n) => Some(i32::from(*n)),
        _ => None,
    }
}

fn prop_str(props: &HashMap<String, OwnedValue>, key: &str) -> Option<String> {
    let raw: &Value<'_> = props.get(key)?;
    value_as_str(raw)
}

fn prop_bool(props: &HashMap<String, OwnedValue>, key: &str, default: bool) -> bool {
    props
        .get(key)
        .and_then(|v| value_as_bool(v))
        .unwrap_or(default)
}

fn prop_i32(props: &HashMap<String, OwnedValue>, key: &str, default: i32) -> i32 {
    props
        .get(key)
        .and_then(|v| value_as_i32(v))
        .unwrap_or(default)
}

fn parse_value_node(val: &Value<'_>, depth: u8) -> Option<TrayMenuEntry> {
    let Value::Structure(st) = unwrap_variant(val) else {
        return None;
    };
    let fields = st.fields();
    if fields.len() < 3 {
        return None;
    }
    let id = value_as_i32(&fields[0])?;

    let mut props: HashMap<String, OwnedValue> = HashMap::new();
    if let Value::Dict(dict) = unwrap_variant(&fields[1]) {
        for (k, v) in dict.iter() {
            if let Some(key) = value_as_str(k)
                && let Ok(owned) = unwrap_variant(v).try_to_owned()
            {
                props.insert(key, owned);
            }
        }
    }

    if !prop_bool(&props, "visible", true) {
        return None;
    }

    let item_type = prop_str(&props, "type").unwrap_or_default();
    let is_separator = item_type.eq_ignore_ascii_case("separator");
    if is_separator {
        return Some(TrayMenuEntry {
            id,
            label: String::new(),
            enabled: false,
            is_separator: true,
            toggle_type: None,
            toggle_state: -1,
            has_submenu: false,
            children: Vec::new(),
        });
    }

    let label = prop_str(&props, "label")
        .map(|s| clean_menu_label(&s))
        .unwrap_or_default();
    if label.is_empty() {
        return None;
    }

    let enabled = prop_bool(&props, "enabled", true);
    let toggle_type = prop_str(&props, "toggle-type")
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let toggle_state = prop_i32(&props, "toggle-state", -1);

    let mut children = Vec::new();
    if depth < 2
        && let Value::Array(arr) = unwrap_variant(&fields[2])
    {
        for child_val in arr.iter() {
            if let Some(parsed) = parse_value_node(child_val, depth + 1) {
                children.push(parsed);
            }
        }
    }
    children = collapse_separators(children);

    let children_display = prop_str(&props, "children-display").unwrap_or_default();
    let has_submenu =
        children_display.eq_ignore_ascii_case("submenu") || !children.is_empty();

    Some(TrayMenuEntry {
        id,
        label,
        enabled,
        is_separator: false,
        toggle_type,
        toggle_state,
        has_submenu,
        children,
    })
}

async fn fetch_layout_children(
    session: &Connection,
    service: &str,
    menu_path: &str,
    parent_id: i32,
    recursion_depth: i32,
) -> Vec<TrayMenuEntry> {
    let _ = timeout_future(
        ABOUT_TO_SHOW_TIMEOUT,
        session.call_method(
            Some(service),
            menu_path,
            Some(DBUSMENU_IFACE),
            "AboutToShow",
            &(parent_id,),
        ),
    )
    .await;

    let empty_props: Vec<&str> = Vec::new();
    let reply = match timeout_future(
        DBUSMENU_CALL_TIMEOUT,
        session.call_method(
            Some(service),
            menu_path,
            Some(DBUSMENU_IFACE),
            "GetLayout",
            &(parent_id, recursion_depth, empty_props),
        ),
    )
    .await
    {
        Some(Ok(r)) => r,
        Some(Err(err)) => {
            eprintln!("[sigv-dbusmenu] GetLayout failed on {service}{menu_path}: {err}");
            return Vec::new();
        }
        None => {
            eprintln!("[sigv-dbusmenu] GetLayout timed out on {service}{menu_path}");
            return Vec::new();
        }
    };

    let (_rev, (_root_id, _root_props, root_children)) =
        match reply.body().deserialize::<(u32, RawLayoutNode)>() {
            Ok(parsed) => parsed,
            Err(err) => {
                eprintln!(
                    "[sigv-dbusmenu] GetLayout deserialize failed on {service}{menu_path}: {err}"
                );
                return Vec::new();
            }
        };

    let mut entries = Vec::with_capacity(root_children.len());
    for child in &root_children {
        let raw: &Value<'_> = child;
        if let Some(parsed) = parse_value_node(raw, 0) {
            entries.push(parsed);
        }
    }
    collapse_separators(entries)
}

/// Fetch top-level (and 1st-level submenu) entries from a `com.canonical.dbusmenu` object.
pub async fn fetch_dbus_menu(
    session: &Connection,
    service: &str,
    menu_path: &str,
) -> Vec<TrayMenuEntry> {
    if service.is_empty() || menu_path.is_empty() {
        return Vec::new();
    }

    let deadline = Instant::now() + DBUSMENU_TOTAL_BUDGET;
    let mut entries = fetch_layout_children(session, service, menu_path, 0, 2).await;

    // Hydrate lazy submenus (e.g. Fcitx5 IM scheme submenus that only populate after AboutToShow),
    // strictly bounded in count and wall-clock budget so a slow tray app cannot stall menu open.
    let mut hydrated = 0usize;
    for entry in &mut entries {
        if hydrated >= MAX_LAZY_SUBMENUS || Instant::now() >= deadline {
            break;
        }
        if entry.has_submenu && entry.children.is_empty() {
            entry.children =
                fetch_layout_children(session, service, menu_path, entry.id, 1).await;
            hydrated += 1;
        }
    }
    entries
}

/// Dispatch a `"clicked"` event to a `com.canonical.dbusmenu` item ID.
pub async fn trigger_dbus_menu_item(
    session: &Connection,
    service: &str,
    menu_path: &str,
    menu_item_id: i32,
) {
    if service.is_empty() || menu_path.is_empty() {
        return;
    }
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as u32)
        .unwrap_or(0);
    if timeout_future(
        DBUSMENU_CALL_TIMEOUT,
        session.call_method(
            Some(service),
            menu_path,
            Some(DBUSMENU_IFACE),
            "Event",
            &(menu_item_id, "clicked", Value::from(""), timestamp),
        ),
    )
    .await
    .is_none()
    {
        eprintln!("[sigv-dbusmenu] Event({menu_item_id}) timed out on {service}{menu_path}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_mnemonics_and_preserves_escaped_underscores() {
        assert_eq!(clean_menu_label("_Quit"), "Quit");
        assert_eq!(clean_menu_label("Input _Method..."), "Input Method...");
        assert_eq!(clean_menu_label("proxy__rule_1"), "proxy_rule1");
    }

    #[test]
    fn collapses_leading_trailing_and_duplicate_separators() {
        let sep = TrayMenuEntry {
            id: 0,
            label: String::new(),
            enabled: false,
            is_separator: true,
            toggle_type: None,
            toggle_state: -1,
            has_submenu: false,
            children: Vec::new(),
        };
        let item = |id: i32, label: &str| TrayMenuEntry {
            id,
            label: label.into(),
            enabled: true,
            is_separator: false,
            toggle_type: None,
            toggle_state: -1,
            has_submenu: false,
            children: Vec::new(),
        };
        let collapsed = collapse_separators(vec![
            sep.clone(),
            item(1, "Open"),
            sep.clone(),
            sep.clone(),
            item(2, "Quit"),
            sep,
        ]);
        assert_eq!(collapsed.len(), 3);
        assert!(!collapsed[0].is_separator);
        assert!(collapsed[1].is_separator);
        assert!(!collapsed[2].is_separator);
    }

    #[test]
    fn parses_nested_variant_dbusmenu_wire_structure() {
        use zbus::zvariant::{Array, Dict, StructureBuilder};

        let mut props = Dict::new(
            &zbus::zvariant::Signature::Str,
            &zbus::zvariant::Signature::Variant,
        );
        props
            .append(
                Value::from("label"),
                Value::Value(Box::new(Value::from("_Rime"))),
            )
            .unwrap();
        props
            .append(
                Value::from("toggle-type"),
                Value::Value(Box::new(Value::from("radio"))),
            )
            .unwrap();
        props
            .append(
                Value::from("toggle-state"),
                Value::Value(Box::new(Value::I32(1))),
            )
            .unwrap();
        props
            .append(
                Value::from("visible"),
                Value::Value(Box::new(Value::Bool(true))),
            )
            .unwrap();

        let empty_children = Array::new(&zbus::zvariant::Signature::Variant);
        let node_struct = StructureBuilder::new()
            .add_field(7_i32)
            .add_field(Value::Dict(props))
            .add_field(Value::Array(empty_children))
            .build()
            .unwrap();
        let boxed_variant = Value::Value(Box::new(Value::Structure(node_struct)));

        let parsed = parse_value_node(&boxed_variant, 0).expect("must unwrap nested variant");
        assert_eq!(parsed.id, 7);
        assert_eq!(parsed.label, "Rime");
        assert_eq!(parsed.toggle_type.as_deref(), Some("radio"));
        assert_eq!(parsed.toggle_state, 1);
        assert!(parsed.enabled);
    }
}
