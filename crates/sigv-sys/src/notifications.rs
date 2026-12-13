//! Native `org.freedesktop.Notifications` D-Bus server (`zbus 5` + `async-io`).
//!
//! Runs zero-poll on a lightweight background thread, forwards incoming desktop notifications
//! into `sigv-daemon`, and emits spec-compliant `ActionInvoked(id, action_key)` and
//! `NotificationClosed(id, reason)` D-Bus signals.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;

use serde::{Deserialize, Serialize};
use zbus::connection;
use zbus::interface;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::OwnedValue;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NotifyUrgency {
    Low,
    #[default]
    Normal,
    Critical,
}

/// Freedesktop Desktop Notifications Specification 1.2 close reason codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum NotificationCloseReason {
    /// The notification expired.
    Expired = 1,
    /// The notification was dismissed by the user.
    DismissedByUser = 2,
    /// The notification was closed by a call to `CloseNotification`.
    ClosedByCall = 3,
    /// Undefined/reserved reasons (e.g. overflow eviction).
    Undefined = 4,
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

#[derive(Debug, Clone)]
enum NotificationSignalCmd {
    ActionInvoked { id: u32, action_key: String },
    Closed { id: u32, reason: NotificationCloseReason },
}

/// Cloneable handle used by `sigv-daemon` to emit `ActionInvoked` and `NotificationClosed`
/// D-Bus signals without touching D-Bus from the Wayland UI thread.
#[derive(Debug, Clone, Default)]
pub struct NotificationEmitter {
    tx: Option<async_channel::Sender<NotificationSignalCmd>>,
}

impl NotificationEmitter {
    pub fn emit_action_invoked(&self, id: u32, action_key: impl Into<String>) {
        if let Some(tx) = &self.tx {
            let _ = tx.try_send(NotificationSignalCmd::ActionInvoked {
                id,
                action_key: action_key.into(),
            });
        }
    }

    pub fn emit_closed(&self, id: u32, reason: NotificationCloseReason) {
        if let Some(tx) = &self.tx {
            let _ = tx.try_send(NotificationSignalCmd::Closed { id, reason });
        }
    }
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

    async fn close_notification(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        id: u32,
    ) {
        (self.on_event)(NotificationBusEvent::Closed(id));
        let _ = Self::notification_closed(
            &emitter,
            id,
            NotificationCloseReason::ClosedByCall as u32,
        )
        .await;
    }

    #[zbus(signal)]
    async fn notification_closed(
        emitter: &SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_invoked(
        emitter: &SignalEmitter<'_>,
        id: u32,
        action_key: &str,
    ) -> zbus::Result<()>;
}

async fn pump_notification_signals(
    conn: &zbus::Connection,
    cmd_rx: async_channel::Receiver<NotificationSignalCmd>,
) {
    while let Ok(cmd) = cmd_rx.recv().await {
        let Ok(iface_ref) = conn
            .object_server()
            .interface::<_, NotificationServer>("/org/freedesktop/Notifications")
            .await
        else {
            break;
        };
        let emitter = iface_ref.signal_emitter();
        match cmd {
            NotificationSignalCmd::ActionInvoked { id, action_key } => {
                let _ = NotificationServer::action_invoked(emitter, id, &action_key).await;
            }
            NotificationSignalCmd::Closed { id, reason } => {
                let _ = NotificationServer::notification_closed(emitter, id, reason as u32).await;
            }
        }
    }
}

/// Spawn the background `org.freedesktop.Notifications` D-Bus daemon thread.
/// Returns a [`NotificationEmitter`] for broadcasting `ActionInvoked` / `NotificationClosed`.
/// If another notification daemon already owns the bus name (e.g. host KDE or mock-bus),
/// logs cleanly and exits without disturbing `sigv-daemon`.
pub fn spawn_notification_daemon(
    on_event: Arc<dyn Fn(NotificationBusEvent) + Send + Sync>,
) -> NotificationEmitter {
    let (cmd_tx, cmd_rx) = async_channel::bounded::<NotificationSignalCmd>(128);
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
                        Ok(conn) => {
                            eprintln!(
                                "[sigv-sys] serving org.freedesktop.Notifications on session D-Bus"
                            );
                            // Zero-poll: blocks in async-io reactor until a signal is queued.
                            pump_notification_signals(&conn, cmd_rx).await;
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

    NotificationEmitter { tx: Some(cmd_tx) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_lite::StreamExt;
    use std::sync::Mutex;
    use std::time::Duration;

    #[test]
    fn emits_action_invoked_and_notification_closed_signals_over_dbus() {
        let Ok(server_conn) =
            futures_lite::future::block_on(connection::Builder::session().unwrap().build())
        else {
            eprintln!("[skip] session D-Bus unavailable in this environment");
            return;
        };
        let Ok(client_conn) =
            futures_lite::future::block_on(connection::Builder::session().unwrap().build())
        else {
            return;
        };
        let Ok(signal_conn) =
            futures_lite::future::block_on(connection::Builder::session().unwrap().build())
        else {
            return;
        };

        let server_dest = server_conn.unique_name().unwrap().to_string();
        let events: Arc<Mutex<Vec<NotificationBusEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let ev_sink = Arc::clone(&events);
        let (cmd_tx, cmd_rx) = async_channel::bounded::<NotificationSignalCmd>(16);
        let emitter = NotificationEmitter { tx: Some(cmd_tx) };

        let srv_conn_bg = server_conn.clone();
        let bg = thread::spawn(move || {
            futures_lite::future::block_on(pump_notification_signals(&srv_conn_bg, cmd_rx));
        });

        futures_lite::future::block_on(async {
            server_conn
                .object_server()
                .at(
                    "/org/freedesktop/Notifications",
                    NotificationServer {
                        next_id: AtomicU32::new(100),
                        on_event: Arc::new(move |ev| {
                            ev_sink.lock().unwrap().push(ev);
                        }),
                    },
                )
                .await
                .unwrap();

            // Subscribe on dedicated signal-only connection (Wave 2.6 invariant).
            let rule = format!(
                "type='signal',interface='org.freedesktop.Notifications',path='/org/freedesktop/Notifications',sender='{server_dest}'"
            );
            signal_conn
                .call_method(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    Some("org.freedesktop.DBus"),
                    "AddMatch",
                    &(rule,),
                )
                .await
                .unwrap();
            let mut stream = zbus::MessageStream::from(&signal_conn);

            let hints: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
            let reply = client_conn
                .call_method(
                    Some(server_dest.as_str()),
                    "/org/freedesktop/Notifications",
                    Some("org.freedesktop.Notifications"),
                    "Notify",
                    &(
                        "Mail",
                        0_u32,
                        "",
                        "New message",
                        "Hello",
                        vec!["reply", "Reply"],
                        hints,
                        5000_i32,
                    ),
                )
                .await
                .unwrap();
            let id: u32 = reply.body().deserialize().unwrap();
            assert_eq!(id, 100);

            emitter.emit_action_invoked(id, "reply");
            emitter.emit_closed(id, NotificationCloseReason::DismissedByUser);

            // Call CloseNotification to also test reason=3 (`ClosedByCall`).
            client_conn
                .call_method(
                    Some(server_dest.as_str()),
                    "/org/freedesktop/Notifications",
                    Some("org.freedesktop.Notifications"),
                    "CloseNotification",
                    &(id,),
                )
                .await
                .unwrap();

            let mut got_action = None;
            let mut closed_reasons = Vec::new();
            for _ in 0..10 {
                let Some(Some(Ok(msg))) =
                    crate::dbusmenu::timeout_future(Duration::from_secs(2), stream.next()).await
                else {
                    break;
                };
                match msg.header().member().map(|m| m.as_str()) {
                    Some("ActionInvoked") => {
                        let (sig_id, key): (u32, String) = msg.body().deserialize().unwrap();
                        got_action = Some((sig_id, key));
                    }
                    Some("NotificationClosed") => {
                        let (sig_id, reason): (u32, u32) = msg.body().deserialize().unwrap();
                        closed_reasons.push((sig_id, reason));
                    }
                    _ => {}
                }
                if got_action.is_some() && closed_reasons.len() >= 2 {
                    break;
                }
            }

            assert_eq!(got_action, Some((100, "reply".into())));
            assert!(closed_reasons.contains(&(100, NotificationCloseReason::DismissedByUser as u32)));
            assert!(closed_reasons.contains(&(100, NotificationCloseReason::ClosedByCall as u32)));
        });

        drop(emitter);
        let _ = bg.join();
    }
}
