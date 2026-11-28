//! SIGV IPC wire contracts:
//! - Compositor abstraction (`CompositorBackend` trait + `MockCompositorBackend`)
//! - CLI <-> Daemon JSON-Lines protocol (`$SIGV_RUNTIME_DIR/cli.sock`)
//! - Python Helper <-> Daemon JSON-Lines protocol (`$SIGV_RUNTIME_DIR/widgets.sock`)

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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CompositorSnapshot {
    pub backend_name: String,
    pub workspaces: Vec<WorkspaceInfo>,
    pub focused_window_title: Option<String>,
}

/// Abstract compositor interface so SIGV works natively on Niri 26.04+ and under `--mock-niri`.
pub trait CompositorBackend: Send {
    fn backend_name(&self) -> &'static str;
    fn snapshot(&self) -> CompositorSnapshot;
    fn focus_workspace(&mut self, idx: u8) -> Result<(), IpcError>;
}

/// In-memory mock compositor backend for KWin direct debugging & headless harness tests.
#[derive(Debug, Clone)]
pub struct MockCompositorBackend {
    workspaces: Vec<WorkspaceInfo>,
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
                window_count: if idx <= 3 { 2 } else { 0 },
            })
            .collect();
        Self {
            workspaces,
            focused_window_title: Some("SIGV Mock Workspace".to_string()),
        }
    }
}

impl CompositorBackend for MockCompositorBackend {
    fn backend_name(&self) -> &'static str {
        "mock-niri"
    }

    fn snapshot(&self) -> CompositorSnapshot {
        CompositorSnapshot {
            backend_name: self.backend_name().to_string(),
            workspaces: self.workspaces.clone(),
            focused_window_title: self.focused_window_title.clone(),
        }
    }

    fn focus_workspace(&mut self, idx: u8) -> Result<(), IpcError> {
        if !self.workspaces.iter().any(|w| w.idx == idx) {
            return Err(IpcError::Compositor(format!(
                "workspace index {idx} out of range"
            )));
        }
        for ws in &mut self.workspaces {
            ws.is_active = ws.idx == idx;
            ws.is_focused = ws.idx == idx;
        }
        Ok(())
    }
}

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
}

/// CLI -> Daemon JSON-Lines request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CliRequest {
    Ping,
    Status,
    Metrics,
    Toggle { surface: String },
    FocusWorkspace { idx: u8 },
    SetHelperVisibility { id: String, visible: bool, occluded: bool },
    Reload,
    Shutdown,
}

/// Daemon -> CLI JSON-Lines response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CliResponse {
    Ok {
        message: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        metrics: Option<DaemonMetrics>,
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
}
