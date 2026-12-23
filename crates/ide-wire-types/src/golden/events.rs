use serde_json::json;

use super::calls::content;
use super::samples;
use crate::{ClientInfo, ClientKind, Event, TerminalFront};

/// The events that only a peer's frame brings, which this build reads but never writes.
pub(super) const NEVER_SENT: [&str; 1] = ["unknown"];

/// A sample of every event.
pub(super) fn samples() -> Vec<(&'static str, Event)> {
    samples!(Event {
        "clients": Event::Clients { .. } => Event::Clients {
            clients: vec![
                ClientInfo { kind: ClientKind::Mac, version: "1.0.51".into() },
                ClientInfo { kind: ClientKind::Bridge, version: "1.0.50".into() },
            ],
        },
        "ending": Event::Ending => Event::Ending,
        "terminals_changed": Event::TerminalsChanged { .. } => Event::TerminalsChanged { revision: 5 },
        "terminal_ended": Event::TerminalEnded { .. } => Event::TerminalEnded { id: 12, code: Some(2) },
        "terminal_front": Event::TerminalFront { .. } => Event::TerminalFront {
            id: 12,
            front: TerminalFront::Remote("ssh".into()),
            password: true,
            pid: 4243,
        },
        "sessions_changed": Event::SessionsChanged { .. } => Event::SessionsChanged { revision: 8 },
        "session_fed": Event::SessionFed { .. } => Event::SessionFed { id: 4001 },
        "tabs_changed": Event::TabsChanged { .. } => Event::TabsChanged { workspace: "w7".into(), revision: 4 },
        "workspaces_changed": Event::WorkspacesChanged { .. } => Event::WorkspacesChanged { revision: 2 },
        "devices_changed": Event::DevicesChanged { .. } => Event::DevicesChanged { revision: 3 },
        "addon": Event::Addon { .. } => Event::Addon {
            addon: "org.example.weather".into(),
            event: content(&json!({"method": "changed", "params": {"city": "Bern"}})),
        },
        "unknown": Event::Unknown(_) => Event::Unknown("org.example.weather/changed".into()),
    })
}
