//! SIGV IPC wire contracts and live Niri 26.04+ IPC backend:
//! - Compositor abstraction (`CompositorBackend` trait, live `NiriBackend`, and `MockCompositorBackend`)
//! - CLI <-> Daemon JSON-Lines protocol (`$SIGV_RUNTIME_DIR/cli.sock`)
//! - Python Helper <-> Daemon JSON-Lines protocol (`$SIGV_RUNTIME_DIR/widgets.sock`)

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const CLI_SOCKET_NAME: &str = "cli.sock";
pub const WIDGETS_SOCKET_NAME: &str = "widgets.sock";

#[derive(Debug, Error)]
pub enum IpcError {
    #[error("IPC I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("IPC JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("compositor backend error: {0}")]
    Compositor(String),
}

/// Workspace state driving the W4 5-slot Sliding Vernier Aperture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceInfo {
    pub id: u64,
    pub idx: u8,
    pub name: Option<String>,
    pub output: String,
    pub is_active: bool,
    pub is_focused: bool,
    pub window_count: u32,
    #[serde(default)]
    pub active_window_id: Option<u64>,
}

/// Live compositor window entry driving `sigv-launcher v2` (`WS XX · RUNNING`)
/// and `sigv-dashboard` quick workspace cards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowInfo {
    pub id: u64,
    pub title: String,
    pub app_id: String,
    pub workspace_id: Option<u64>,
    pub workspace_idx: Option<u8>,
    pub is_focused: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CompositorSnapshot {
    pub backend_name: String,
    pub workspaces: Vec<WorkspaceInfo>,
    #[serde(default)]
    pub windows: Vec<WindowInfo>,
    pub focused_window_title: Option<String>,
    pub focused_window_app_id: Option<String>,
}

/// Abstract compositor interface so SIGV works natively on Niri 26.04+ and under `--mock-niri`.
pub trait CompositorBackend: Send {
    fn backend_name(&self) -> &'static str;
    fn snapshot(&self) -> CompositorSnapshot;
    fn focus_workspace(&mut self, idx: u8) -> Result<(), IpcError>;
    /// Focus a specific workspace by its globally unique compositor ID (switches monitor focus too).
    fn focus_workspace_id(&mut self, id: u64) -> Result<(), IpcError> {
        if let Some(ws) = self.snapshot().workspaces.into_iter().find(|w| w.id == id) {
            return self.focus_workspace(ws.idx);
        }
        Err(IpcError::Compositor(format!(
            "workspace id {id} not found"
        )))
    }
    fn focus_window(&mut self, id: u64) -> Result<(), IpcError>;
    fn send_raw_action(&mut self, action_json: &serde_json::Value) -> Result<(), IpcError>;
}

/* ---------------------------------------------------------------- Live Niri 26.04+ Backend */

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct NiriWorkspaceWire {
    id: u64,
    idx: u8,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    output: Option<String>,
    #[serde(default)]
    is_active: bool,
    #[serde(default)]
    is_focused: bool,
    #[serde(default)]
    active_window_id: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct NiriWindowWire {
    id: u64,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    app_id: Option<String>,
    #[serde(default)]
    workspace_id: Option<u64>,
    #[serde(default)]
    is_focused: bool,
}

#[derive(Debug, Default)]
struct NiriSharedState {
    workspaces: Vec<NiriWorkspaceWire>,
    windows: BTreeMap<u64, NiriWindowWire>,
    focused_window_id: Option<u64>,
}

impl NiriSharedState {
    fn to_snapshot(&self) -> CompositorSnapshot {
        let mut counts: BTreeMap<u64, u32> = BTreeMap::new();
        for win in self.windows.values() {
            if let Some(ws_id) = win.workspace_id {
                *counts.entry(ws_id).or_insert(0) += 1;
            }
        }

        let mut workspaces: Vec<WorkspaceInfo> = self
            .workspaces
            .iter()
            .map(|w| WorkspaceInfo {
                id: w.id,
                idx: w.idx,
                name: w.name.clone(),
                output: w.output.clone().unwrap_or_else(|| "default".into()),
                is_active: w.is_active,
                is_focused: w.is_focused,
                window_count: counts.get(&w.id).copied().unwrap_or(0),
                active_window_id: w.active_window_id,
            })
            .collect();
        workspaces.sort_by_key(|w| (w.output.clone(), w.idx));

        let ws_idx_by_id: BTreeMap<u64, u8> = self.workspaces.iter().map(|w| (w.id, w.idx)).collect();
        let mut windows: Vec<WindowInfo> = self
            .windows
            .values()
            .map(|w| WindowInfo {
                id: w.id,
                title: w.title.clone().unwrap_or_default(),
                app_id: w.app_id.clone().unwrap_or_default(),
                workspace_id: w.workspace_id,
                workspace_idx: w.workspace_id.and_then(|wid| ws_idx_by_id.get(&wid).copied()),
                is_focused: w.is_focused || self.focused_window_id == Some(w.id),
            })
            .collect();
        windows.sort_by_key(|w| (!w.is_focused, w.workspace_idx.unwrap_or(255), w.id));

        let focused = self
            .focused_window_id
            .and_then(|id| self.windows.get(&id))
            .or_else(|| self.windows.values().find(|w| w.is_focused));

        CompositorSnapshot {
            backend_name: "niri".to_string(),
            workspaces,
            windows,
            focused_window_title: focused.and_then(|w| w.title.clone()),
            focused_window_app_id: focused.and_then(|w| w.app_id.clone()),
        }
    }

    /// Apply one Niri EventStream JSON object and return `true` strictly when tracked
    /// workspace/window/focus state actually changed (prevents idle wakeups on unrelated events).
    fn apply_event(&mut self, event: &serde_json::Value) -> bool {
        let Some(obj) = event.as_object() else {
            return false;
        };

        if let Some(ws_changed) = obj.get("WorkspacesChanged")
            && let Some(arr) = ws_changed.get("workspaces")
            && let Ok(parsed) = serde_json::from_value::<Vec<NiriWorkspaceWire>>(arr.clone())
        {
            if self.workspaces == parsed {
                return false;
            }
            self.workspaces = parsed;
            return true;
        }

        if let Some(act) = obj.get("WorkspaceActivated")
            && let Some(id) = act.get("id").and_then(|v| v.as_u64())
        {
            let focused = act.get("focused").and_then(|v| v.as_bool()).unwrap_or(true);
            let target_output = self
                .workspaces
                .iter()
                .find(|w| w.id == id)
                .and_then(|w| w.output.clone());
            let mut changed = false;
            for ws in &mut self.workspaces {
                if ws.output == target_output {
                    let next_active = ws.id == id;
                    if ws.is_active != next_active {
                        ws.is_active = next_active;
                        changed = true;
                    }
                }
                if focused {
                    let next_focused = ws.id == id;
                    if ws.is_focused != next_focused {
                        ws.is_focused = next_focused;
                        changed = true;
                    }
                }
            }
            return changed;
        }

        if let Some(active_win) = obj.get("WorkspaceActiveWindowChanged")
            && let Some(ws_id) = active_win.get("workspace_id").and_then(|v| v.as_u64())
        {
            let next_win = active_win.get("active_window_id").and_then(|v| v.as_u64());
            if let Some(ws) = self.workspaces.iter_mut().find(|w| w.id == ws_id)
                && ws.active_window_id != next_win
            {
                ws.active_window_id = next_win;
                return true;
            }
            return false;
        }

        if let Some(win_changed) = obj.get("WindowsChanged")
            && let Some(arr) = win_changed.get("windows")
            && let Ok(parsed) = serde_json::from_value::<Vec<NiriWindowWire>>(arr.clone())
        {
            let mut next_windows = BTreeMap::new();
            let mut next_focus = None;
            for w in parsed {
                if w.is_focused {
                    next_focus = Some(w.id);
                }
                next_windows.insert(w.id, w);
            }
            if self.windows == next_windows && self.focused_window_id == next_focus {
                return false;
            }
            self.windows = next_windows;
            self.focused_window_id = next_focus;
            return true;
        }

        if let Some(opened) = obj.get("WindowOpenedOrChanged")
            && let Some(win_val) = opened.get("window")
            && let Ok(w) = serde_json::from_value::<NiriWindowWire>(win_val.clone())
        {
            let mut changed = false;
            if w.is_focused {
                for (wid, existing) in &mut self.windows {
                    if *wid != w.id && existing.is_focused {
                        existing.is_focused = false;
                        changed = true;
                    }
                }
                if self.focused_window_id != Some(w.id) {
                    self.focused_window_id = Some(w.id);
                    changed = true;
                }
            }
            if self.windows.get(&w.id) != Some(&w) {
                self.windows.insert(w.id, w);
                changed = true;
            }
            return changed;
        }

        if let Some(closed) = obj.get("WindowClosed")
            && let Some(id) = closed.get("id").and_then(|v| v.as_u64())
        {
            let removed = self.windows.remove(&id).is_some();
            let focus_cleared = if self.focused_window_id == Some(id) {
                self.focused_window_id = None;
                true
            } else {
                false
            };
            return removed || focus_cleared;
        }

        if let Some(focus) = obj.get("WindowFocusChanged") {
            let new_id = focus.get("id").and_then(|v| v.as_u64());
            let mut changed = self.focused_window_id != new_id;
            self.focused_window_id = new_id;
            for (wid, win) in &mut self.windows {
                let next_focused = Some(*wid) == new_id;
                if win.is_focused != next_focused {
                    win.is_focused = next_focused;
                    changed = true;
                }
            }
            return changed;
        }

        false
    }
}

/// Live Niri 26.04+ IPC backend with zero-poll blocking `EventStream` subscription.
pub struct NiriBackend {
    socket_path: PathBuf,
    shared: Arc<Mutex<NiriSharedState>>,
}

impl NiriBackend {
    /// Connect to `$NIRI_SOCKET` if set and reachable.
    pub fn connect_env() -> Result<Self, IpcError> {
        Self::connect_env_with_wake(None)
    }

    /// Connect to `$NIRI_SOCKET` and invoke `on_event` whenever an EventStream update arrives.
    pub fn connect_env_with_wake(
        on_event: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self, IpcError> {
        let path = std::env::var("NIRI_SOCKET").map_err(|_| {
            IpcError::Compositor("NIRI_SOCKET environment variable is not set".into())
        })?;
        Self::connect_with_wake(&PathBuf::from(path), on_event)
    }

    /// Connect to a specific Niri IPC Unix socket path, load initial snapshots, and spawn
    /// a dedicated zero-poll `EventStream` listener thread.
    pub fn connect(socket_path: &Path) -> Result<Self, IpcError> {
        Self::connect_with_wake(socket_path, None)
    }

    /// Connect to `socket_path` with an optional zero-poll wakeup callback fired on every event.
    pub fn connect_with_wake(
        socket_path: &Path,
        on_event: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self, IpcError> {
        let shared = Arc::new(Mutex::new(NiriSharedState::default()));

        // Seed initial workspace & window snapshots synchronously
        if let Ok(resp) = Self::rpc(socket_path, &serde_json::json!("Workspaces"))
            && let Some(arr) = resp.get("Ok").and_then(|ok| ok.get("Workspaces"))
            && let Ok(parsed) = serde_json::from_value::<Vec<NiriWorkspaceWire>>(arr.clone())
            && let Ok(mut guard) = shared.lock()
        {
            guard.workspaces = parsed;
        }

        if let Ok(resp) = Self::rpc(socket_path, &serde_json::json!("Windows"))
            && let Some(arr) = resp.get("Ok").and_then(|ok| ok.get("Windows"))
            && let Ok(parsed) = serde_json::from_value::<Vec<NiriWindowWire>>(arr.clone())
            && let Ok(mut guard) = shared.lock()
        {
            for w in parsed {
                if w.is_focused {
                    guard.focused_window_id = Some(w.id);
                }
                guard.windows.insert(w.id, w);
            }
        }

        // Open dedicated EventStream socket (blocks in kernel read(); zero idle wakeups)
        let mut ev_stream = UnixStream::connect(socket_path)?;
        let _ = ev_stream.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = ev_stream.set_write_timeout(Some(Duration::from_secs(2)));
        writeln!(ev_stream, "\"EventStream\"")?;
        ev_stream.flush()?;

        let mut reader = BufReader::new(ev_stream);
        let mut ack_line = String::new();
        reader.read_line(&mut ack_line)?;
        let ack: serde_json::Value = serde_json::from_str(ack_line.trim())?;
        if let Some(err) = ack.get("Err") {
            return Err(IpcError::Compositor(format!("Niri EventStream error: {err}")));
        }
        // Clear read timeout after initial ack so the blocking EventStream stays strictly 0Hz idle.
        let _ = reader.get_ref().set_read_timeout(None);

        let shared_bg = Arc::clone(&shared);
        thread::Builder::new()
            .name("sigv-niri-events".into())
            .spawn(move || {
                for line in reader.lines().map_while(Result::ok) {
                    if line.trim().is_empty() {
                        continue;
                    }
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&line)
                        && let Ok(mut guard) = shared_bg.lock()
                    {
                        let changed = guard.apply_event(&val);
                        drop(guard);
                        if changed && let Some(cb) = &on_event {
                            cb();
                        }
                    }
                }
            })?;

        Ok(Self {
            socket_path: socket_path.to_path_buf(),
            shared,
        })
    }

    fn rpc(socket_path: &Path, request: &serde_json::Value) -> Result<serde_json::Value, IpcError> {
        let mut stream = UnixStream::connect(socket_path)?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
        let encoded = serde_json::to_string(request)?;
        writeln!(stream, "{encoded}")?;
        stream.flush()?;

        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line)?;
        if line.trim().is_empty() {
            return Err(IpcError::Compositor("empty IPC response from Niri".into()));
        }
        let val: serde_json::Value = serde_json::from_str(line.trim())?;
        if let Some(err) = val.get("Err") {
            return Err(IpcError::Compositor(format!("Niri rejected request: {err}")));
        }
        Ok(val)
    }
}

impl CompositorBackend for NiriBackend {
    fn backend_name(&self) -> &'static str {
        "niri"
    }

    fn snapshot(&self) -> CompositorSnapshot {
        self.shared
            .lock()
            .map(|g| g.to_snapshot())
            .unwrap_or_default()
    }

    fn focus_workspace(&mut self, idx: u8) -> Result<(), IpcError> {
        let req = serde_json::json!({
            "Action": {
                "FocusWorkspace": {
                    "reference": { "Index": idx }
                }
            }
        });
        Self::rpc(&self.socket_path, &req)?;
        Ok(())
    }

    fn focus_workspace_id(&mut self, id: u64) -> Result<(), IpcError> {
        let req = serde_json::json!({
            "Action": {
                "FocusWorkspace": {
                    "reference": { "Id": id }
                }
            }
        });
        Self::rpc(&self.socket_path, &req)?;
        Ok(())
    }

    fn focus_window(&mut self, id: u64) -> Result<(), IpcError> {
        let req = serde_json::json!({
            "Action": {
                "FocusWindow": { "id": id }
            }
        });
        Self::rpc(&self.socket_path, &req)?;
        Ok(())
    }

    fn send_raw_action(&mut self, action_json: &serde_json::Value) -> Result<(), IpcError> {
        let req = serde_json::json!({ "Action": action_json });
        Self::rpc(&self.socket_path, &req)?;
        Ok(())
    }
}

/* ---------------------------------------------------------------- Mock Backend */

/// In-memory mock compositor backend for KWin direct debugging & headless harness tests.
#[derive(Debug, Clone)]
pub struct MockCompositorBackend {
    workspaces: Vec<WorkspaceInfo>,
    windows: Vec<WindowInfo>,
    focused_window_title: Option<String>,
}

impl Default for MockCompositorBackend {
    fn default() -> Self {
        let workspaces = (1..=7)
            .map(|idx| WorkspaceInfo {
                id: u64::from(idx),
                idx,
                name: None,
                output: "winit-1".to_string(),
                is_active: idx == 1,
                is_focused: idx == 1,
                window_count: if matches!(idx, 1 | 2 | 3 | 5) { 1 } else { 0 },
                active_window_id: match idx {
                    1 => Some(101),
                    2 => Some(102),
                    3 => Some(103),
                    5 => Some(104),
                    _ => None,
                },
            })
            .collect();
        let windows = vec![
            WindowInfo {
                id: 101,
                title: "crates/sigv-render/src/quad.wgsl".to_string(),
                app_id: "zed".to_string(),
                workspace_id: Some(1),
                workspace_idx: Some(1),
                is_focused: true,
            },
            WindowInfo {
                id: 102,
                title: "cargo test --workspace".to_string(),
                app_id: "foot".to_string(),
                workspace_id: Some(2),
                workspace_idx: Some(2),
                is_focused: false,
            },
            WindowInfo {
                id: 103,
                title: "SIGV v2 Design Lab".to_string(),
                app_id: "chromium".to_string(),
                workspace_id: Some(3),
                workspace_idx: Some(3),
                is_focused: false,
            },
            WindowInfo {
                id: 104,
                title: "niri msg outputs".to_string(),
                app_id: "Alacritty".to_string(),
                workspace_id: Some(5),
                workspace_idx: Some(5),
                is_focused: false,
            },
        ];
        Self {
            workspaces,
            windows,
            focused_window_title: Some("crates/sigv-render/src/quad.wgsl".to_string()),
        }
    }
}

impl CompositorBackend for MockCompositorBackend {
    fn backend_name(&self) -> &'static str {
        "mock-niri"
    }

    fn snapshot(&self) -> CompositorSnapshot {
        let focused = self.windows.iter().find(|w| w.is_focused);
        CompositorSnapshot {
            backend_name: self.backend_name().to_string(),
            workspaces: self.workspaces.clone(),
            windows: self.windows.clone(),
            focused_window_title: focused
                .map(|w| w.title.clone())
                .or_else(|| self.focused_window_title.clone()),
            focused_window_app_id: focused
                .map(|w| w.app_id.clone())
                .or_else(|| Some("sigv.mock".into())),
        }
    }

    fn focus_workspace(&mut self, idx: u8) -> Result<(), IpcError> {
        let target_output = self
            .workspaces
            .iter()
            .find(|w| w.is_focused)
            .or_else(|| self.workspaces.first())
            .map(|w| w.output.clone());
        let Some(target_id) = self
            .workspaces
            .iter()
            .find(|w| w.idx == idx && target_output.as_deref() == Some(w.output.as_str()))
            .or_else(|| self.workspaces.iter().find(|w| w.idx == idx))
            .map(|w| w.id)
        else {
            return Err(IpcError::Compositor(format!(
                "workspace index {idx} out of range"
            )));
        };
        self.focus_workspace_id(target_id)
    }

    fn focus_workspace_id(&mut self, id: u64) -> Result<(), IpcError> {
        let Some(target_output) = self
            .workspaces
            .iter()
            .find(|w| w.id == id)
            .map(|w| w.output.clone())
        else {
            return Err(IpcError::Compositor(format!("workspace id {id} out of range")));
        };
        for ws in &mut self.workspaces {
            if ws.output == target_output {
                ws.is_active = ws.id == id;
            }
            ws.is_focused = ws.id == id;
        }
        Ok(())
    }

    fn focus_window(&mut self, id: u64) -> Result<(), IpcError> {
        let mut target_ws = None;
        for win in &mut self.windows {
            win.is_focused = win.id == id;
            if win.is_focused {
                self.focused_window_title = Some(win.title.clone());
                target_ws = win.workspace_idx;
            }
        }
        if let Some(ws_idx) = target_ws {
            let _ = self.focus_workspace(ws_idx);
        }
        Ok(())
    }

    fn send_raw_action(&mut self, _action_json: &serde_json::Value) -> Result<(), IpcError> {
        Ok(())
    }
}

/* ---------------------------------------------------------------- CLI & Helper Wire Types */

/// Zero-Idle & daemon runtime metrics reported over CLI/metrics socket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DaemonMetrics {
    pub backend: String,
    pub headless: bool,
    pub frames_submitted: u64,
    pub wakeups: u64,
    pub active_animations: u32,
    pub mapped_surfaces: Vec<String>,
    pub registered_helpers: Vec<String>,
    #[serde(default)]
    pub active_widgets: Vec<String>,
    #[serde(default)]
    pub helper_restarts: BTreeMap<String, u32>,
    #[serde(default)]
    pub circuit_broken_helpers: Vec<String>,
}

/// CLI -> Daemon JSON-Lines request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CliRequest {
    Ping,
    Status,
    Metrics,
    Workspaces,
    Toggle { surface: String },
    FocusWorkspace { idx: u8 },
    SetTheme {
        #[serde(default)]
        polarity: Option<String>,
        #[serde(default)]
        material: Option<String>,
        #[serde(default)]
        scheme: Option<String>,
        #[serde(default)]
        wallpaper: Option<String>,
        #[serde(default)]
        grain: Option<String>,
        #[serde(default)]
        display_font: Option<String>,
    },
    SetBarEdge { edge: String },
    SetBarForm { form: String },
    SetBarBridge { value: String },
    SetWidgetStyle { style: String },
    Lock,
    ShowOsd {
        kind: String,
        value: u32,
        #[serde(default)]
        muted: bool,
    },
    AdjustOsd {
        kind: String,
        delta: i32,
        #[serde(default)]
        mute_toggle: bool,
    },
    NotifySend {
        #[serde(default)]
        app: String,
        title: String,
        #[serde(default)]
        body: String,
        #[serde(default)]
        urgency: String,
    },
    NotifyClear,
    SetHelperVisibility { id: String, visible: bool, occluded: bool },
    HelperAction {
        id: String,
        action: String,
        #[serde(default)]
        arg: String,
    },
    HelperList,
    RefreshHardware,
    Reload,
    Shutdown,
}

/// Daemon -> CLI JSON-Lines response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum CliResponse {
    Ok {
        message: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        metrics: Option<DaemonMetrics>,
        #[serde(skip_serializing_if = "Option::is_none")]
        compositor: Option<CompositorSnapshot>,
    },
    Error {
        message: String,
    },
}

/// Python Helper -> Daemon JSON-Lines message (`widgets.sock`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HelperToDaemon {
    Register {
        id: String,
        slot: String,
        #[serde(default)]
        capabilities: Vec<String>,
    },
    Data {
        id: String,
        payload: serde_json::Value,
    },
    Heartbeat {
        id: String,
    },
}

/// Daemon -> Python Helper JSON-Lines message (`widgets.sock`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DaemonToHelper {
    Ack {
        id: String,
    },
    Visibility {
        id: String,
        visible: bool,
        occluded: bool,
    },
    Action {
        id: String,
        action: String,
        #[serde(default)]
        arg: String,
    },
    Shutdown,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;
    use std::time::Duration;

    #[test]
    fn mock_compositor_switches_workspace() {
        let mut backend = MockCompositorBackend::default();
        backend.focus_workspace(5).expect("focus ws 5");
        let snap = backend.snapshot();
        assert_eq!(snap.workspaces.len(), 7);
        assert!(snap.workspaces[4].is_focused);
        assert!(!snap.workspaces[0].is_focused);
    }

    #[test]
    fn helper_protocol_jsonl_round_trip() {
        let msg = HelperToDaemon::Register {
            id: "weather-openmeteo".into(),
            slot: "inbox.weather".into(),
            capabilities: vec!["push".into()],
        };
        let line = serde_json::to_string(&msg).expect("encode");
        assert!(!line.contains('\n'));
        let decoded: HelperToDaemon = serde_json::from_str(&line).expect("decode");
        assert_eq!(decoded, msg);
    }

    #[test]
    fn niri_backend_parses_initial_state_event_stream_and_actions() {
        let sock_path = PathBuf::from(format!("/tmp/sigv-mock-niri-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&sock_path);
        let listener = UnixListener::bind(&sock_path).expect("bind fake niri socket");

        // Fake Niri IPC server handling Workspaces, Windows, EventStream, and FocusWorkspace
        let server = thread::spawn(move || {
            for _ in 0..4 {
                let (mut stream, _) = listener.accept().expect("accept");
                let mut line = String::new();
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                reader.read_line(&mut line).expect("read req");
                let req = line.trim();
                if req == "\"Workspaces\"" {
                    let resp = serde_json::json!({
                        "Ok": {
                            "Workspaces": [
                                {"id": 10, "idx": 1, "name": null, "output": "eDP-1", "is_active": true, "is_focused": true},
                                {"id": 20, "idx": 2, "name": "code", "output": "eDP-1", "is_active": false, "is_focused": false}
                            ]
                        }
                    });
                    writeln!(stream, "{resp}").expect("write ws");
                } else if req == "\"Windows\"" {
                    let resp = serde_json::json!({
                        "Ok": {
                            "Windows": [
                                {"id": 99, "title": "Alacritty", "app_id": "Alacritty", "workspace_id": 10, "is_focused": true}
                            ]
                        }
                    });
                    writeln!(stream, "{resp}").expect("write wins");
                } else if req == "\"EventStream\"" {
                    writeln!(stream, "{{\"Ok\":\"Handled\"}}").expect("ack event stream");
                    writeln!(
                        stream,
                        "{{\"WorkspaceActivated\":{{\"id\":20,\"focused\":true}}}}"
                    )
                    .expect("emit ws activated");
                    writeln!(
                        stream,
                        "{{\"WindowOpenedOrChanged\":{{\"window\":{{\"id\":101,\"title\":\"SIGV Editor\",\"app_id\":\"helix\",\"workspace_id\":20,\"is_focused\":true}}}}}}"
                    )
                    .expect("emit win opened");
                    stream.flush().ok();
                } else if req.contains("FocusWorkspace") {
                    writeln!(stream, "{{\"Ok\":\"Handled\"}}").expect("ack action");
                }
            }
        });

        let mut backend = NiriBackend::connect(&sock_path).expect("connect niri backend");
        // Wait briefly for the EventStream events to be applied
        for _ in 0..40 {
            let snap = backend.snapshot();
            if snap.focused_window_title.as_deref() == Some("SIGV Editor") {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }

        let snap = backend.snapshot();
        assert_eq!(snap.backend_name, "niri");
        assert_eq!(snap.workspaces.len(), 2);
        assert!(snap.workspaces[1].is_focused);
        assert_eq!(snap.workspaces[1].window_count, 1);
        assert_eq!(snap.focused_window_title.as_deref(), Some("SIGV Editor"));

        backend.focus_workspace(1).expect("send FocusWorkspace");
        server.join().expect("server thread");
        let _ = std::fs::remove_file(&sock_path);
    }

    #[test]
    fn niri_apply_event_ignores_noop_and_untracked_events() {
        let mut state = NiriSharedState::default();
        assert!(!state.apply_event(&serde_json::json!({ "KeyboardLayoutsChanged": {} })));
        assert!(!state.apply_event(&serde_json::json!({ "OverviewOpenedOrClosed": { "is_open": true } })));

        let ws_ev = serde_json::json!({
            "WorkspacesChanged": {
                "workspaces": [
                    {"id": 1, "idx": 1, "name": null, "output": "eDP-1", "is_active": true, "is_focused": true},
                    {"id": 2, "idx": 2, "name": null, "output": "eDP-1", "is_active": false, "is_focused": false}
                ]
            }
        });
        assert!(state.apply_event(&ws_ev));
        // Duplicate identical payload must not trigger a wakeup.
        assert!(!state.apply_event(&ws_ev));
        // Re-activating the already-focused workspace must not trigger a wakeup.
        assert!(!state.apply_event(&serde_json::json!({
            "WorkspaceActivated": { "id": 1, "focused": true }
        })));
        // Switching to workspace 2 changes state.
        assert!(state.apply_event(&serde_json::json!({
            "WorkspaceActivated": { "id": 2, "focused": true }
        })));
    }

    #[test]
    fn niri_multi_output_workspace_activation_and_active_window_tracking() {
        let mut state = NiriSharedState::default();
        assert!(state.apply_event(&serde_json::json!({
            "WorkspacesChanged": {
                "workspaces": [
                    {"id": 1, "idx": 1, "name": null, "output": "eDP-1", "is_active": true, "is_focused": true, "active_window_id": 10},
                    {"id": 2, "idx": 2, "name": null, "output": "eDP-1", "is_active": false, "is_focused": false, "active_window_id": null},
                    {"id": 3, "idx": 1, "name": null, "output": "HDMI-A-1", "is_active": true, "is_focused": false, "active_window_id": 20},
                    {"id": 4, "idx": 2, "name": null, "output": "HDMI-A-1", "is_active": false, "is_focused": false, "active_window_id": null}
                ]
            }
        })));
        // Activating workspace 4 on HDMI-A-1 keeps eDP-1 ws 1 active (just unfocused).
        assert!(state.apply_event(&serde_json::json!({
            "WorkspaceActivated": { "id": 4, "focused": true }
        })));
        assert!(state.apply_event(&serde_json::json!({
            "WorkspaceActiveWindowChanged": { "workspace_id": 4, "active_window_id": 25 }
        })));
        let snap = state.to_snapshot();
        let edp1 = snap.workspaces.iter().find(|w| w.id == 1).unwrap();
        let hdmi1 = snap.workspaces.iter().find(|w| w.id == 3).unwrap();
        let hdmi2 = snap.workspaces.iter().find(|w| w.id == 4).unwrap();
        assert!(edp1.is_active && !edp1.is_focused);
        assert!(!hdmi1.is_active && !hdmi1.is_focused);
        assert!(hdmi2.is_active && hdmi2.is_focused);
        assert_eq!(hdmi2.active_window_id, Some(25));
    }
}
