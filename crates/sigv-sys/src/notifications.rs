//! Native `org.freedesktop.Notifications` D-Bus server (`zbus 5` + `async-io`).
//!
//! Runs zero-poll on a lightweight background thread and forwards incoming desktop
//! notifications (from `notify-send` or any Wayland/GTK/Qt app) into `sigv-daemon`.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;

use serde::{Deserialize, Serialize};
use zbus::connection;
use zbus::interface;
use zbus::zvariant::OwnedValue;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NotifyUrgency {
    Low,
    #[default]
    Normal,
    Critical,
}

/// Normalized notification event delivered to `sigv-daemon` for `sigv-notify` + `sigv-inbox`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IncomingNotification {
    pub id: u32,
    pub app_name: String,
    pub summary: String,
    pub body: String,
    pub urgency: NotifyUrgency,
    pub actions: Vec<(String, String)>,
    pub expire_timeout_ms: i32,
}

#[derive(Debug, Clone)]
pub enum NotificationBusEvent {
    Received(IncomingNotification),
    Closed(u32),
}

struct NotificationServer {
    next_id: AtomicU32,
    on_event: Arc<dyn Fn(NotificationBusEvent) + Send + Sync>,
}

#[interface(name = "org.freedesktop.Notifications")]
impl NotificationServer {
    fn get_capabilities(&self) -> Vec<String> {
        vec![
            "body".into(),
            "actions".into(),
            "persistence".into(),
            "action-icons".into(),
        ]
    }

    fn get_server_information(&self) -> (String, String, String, String) {
        (
            "sigv-notify".into(),
            "SIGV".into(),
            "0.1.0".into(),
            "1.2".into(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        _app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        expire_timeout: i32,
    ) -> u32 {
        let id = if replaces_id > 0 {
            replaces_id
        } else {
            self.next_id.fetch_add(1, Ordering::Relaxed)
        };

        let urgency = hints
            .get("urgency")
            .and_then(|v| u8::try_from(v).ok())
            .map(|u| match u {
                0 => NotifyUrgency::Low,
                2 => NotifyUrgency::Critical,
                _ => NotifyUrgency::Normal,
            })
            .unwrap_or(NotifyUrgency::Normal);

        let action_pairs: Vec<(String, String)> = actions
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[key, label]| (key.clone(), label.clone()))
            .collect();

        (self.on_event)(NotificationBusEvent::Received(IncomingNotification {
            id,
            app_name: if app_name.trim().is_empty() {
                "System".into()
            } else {
                app_name
            },
            summary,
            body,
            urgency,
            actions: action_pairs,
            expire_timeout_ms: expire_timeout,
        }));

        id
    }

    fn close_notification(&self, id: u32) {
        (self.on_event)(NotificationBusEvent::Closed(id));
    }
}

/// Spawn the background `org.freedesktop.Notifications` D-Bus daemon thread.
/// If another notification daemon already owns the bus name (e.g. host KDE or mock-bus),
/// logs cleanly and exits without disturbing `sigv-daemon`.
pub fn spawn_notification_daemon(on_event: Arc<dyn Fn(NotificationBusEvent) + Send + Sync>) {
    let _ = thread::Builder::new()
        .name("sigv-dbus-notify".into())
        .spawn(move || {
            futures_lite::future::block_on(async move {
                let server = NotificationServer {
                    next_id: AtomicU32::new(100),
                    on_event,
                };
                let conn_res = connection::Builder::session()
                    .and_then(|b| b.name("org.freedesktop.Notifications"))
                    .and_then(|b| b.serve_at("/org/freedesktop/Notifications", server));

                match conn_res {
                    Ok(builder) => match builder.build().await {
                        Ok(_conn) => {
                            eprintln!(
                                "[sigv-sys] serving org.freedesktop.Notifications on session D-Bus"
                            );
                            // Sleep forever in async-io reactor (0 wakeups at rest).
                            std::future::pending::<()>().await;
                        }
                        Err(err) => {
                            eprintln!(
                                "[sigv-sys] org.freedesktop.Notifications unavailable ({err}); CLI notifications remain active"
                            );
                        }
                    },
                    Err(err) => {
                        eprintln!("[sigv-sys] D-Bus session unavailable ({err})");
                    }
                }
            });
        });
}
