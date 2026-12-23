use serde_json::{Map, Value, json};

use super::samples;
use crate::{
    Allowance, Call, Capabilities, ClientKind, Content, DeviceKind, Earlier, Frames, Hello, KnownTab, Limits, Listen,
    NetworkSettings, NewTab, NewWorkspace, Opening, Protocols, TabKind, TerminalProgram, TerminalSpec,
};

/// The calls that only a peer's frame makes, which this build reads but never writes.
pub(super) const NEVER_SENT: [&str; 1] = ["unknown"];

pub(super) fn content(json: &Value) -> Content {
    Content::of(json).unwrap()
}

/// What a newer peer adds, which every side passes on.
pub(super) fn more(name: &str) -> Box<Map<String, Value>> {
    Box::new(Map::from_iter([(name.to_owned(), json!({"depth": 2}))]))
}

pub(super) fn limits() -> Limits {
    Limits {
        message_bytes: Some(16 << 20),
        piece_bytes: Some(1 << 20),
        silence_ms: Some(30_000),
        once_ms: Some(86_400_000),
        more: more("org.example.burst_bytes"),
    }
}

pub(super) fn capabilities() -> Capabilities {
    Capabilities::default().with(&["events", "session", "workspace", "org.example.weather"])
}

pub(super) fn hello() -> Hello {
    Hello {
        kind: ClientKind::Mac,
        version: "1.0.51".into(),
        protocols: Protocols { oldest: 6, newest: 7 },
        now_ms: Some(1_797_684_033_000),
        capabilities: capabilities(),
        limits: limits(),
        more: more("org.example.hint"),
    }
}

pub(super) fn spec() -> TerminalSpec {
    TerminalSpec {
        program: TerminalProgram::Command {
            program: "/usr/bin/top".into(),
            args: vec!["-o".into(), "cpu".into()],
        },
        cwd: "/home/ada/garden".into(),
        columns: 120,
        rows: 40,
        env: vec![("PATH".into(), "/usr/bin:/bin".into())],
        shell_integration: true,
        ssh_integration: true,
        scrollback: 10_000,
        name: Some("watch".into()),
    }
}

/// What `ide_session::PortableLaunch` is on the wire, held as the content it travels as.
pub(super) fn launch() -> Content {
    content(&json!({
        "path": {"claude": {"program": "/usr/local/bin/claude"}},
        "folder": "/home/ada/garden",
        "env": [{"name": "PATH", "value": "/usr/bin:/bin"}],
        "trusted": true
    }))
}

fn new_tab() -> NewTab {
    NewTab {
        once: "1797684033108-81c2".into(),
        workspace: "w7".into(),
        opening: Opening::Agent {
            agent: "claude".into(),
            launch: Some(launch()),
        },
        title: Some("Beds".into()),
        at: Some(2),
    }
}

fn known_tab() -> KnownTab {
    KnownTab {
        workspace: "w7".into(),
        kind: TabKind::Agent,
        title: "Beds".into(),
        agent: Some("claude".into()),
        conversation: Some("c-58".into()),
        session: Some(4001),
        terminal: Some(12),
        launch: Some(launch()),
        opened_once: Some("1797684033108-81c2".into()),
    }
}

/// Samples of calls with a field that is left out where it has its default.
pub(super) fn optional() -> Vec<(&'static str, Call)> {
    let framed = Call::Attach {
        id: 12,
        columns: 48,
        rows: 30,
        frames: Some(Frames { history_bytes: 262_144 }),
    };
    let local = Call::SetNetwork(NetworkSettings {
        listen: Listen::Automatic,
        port: 7419,
        local_network: true,
    });
    vec![("attach_framed", framed), ("set_network_local", local)]
}

/// A sample of every call.
pub(super) fn samples() -> Vec<(&'static str, Call)> {
    samples!(Call {
        "hello": Call::Hello(_) => Call::Hello(hello()),
        "ping": Call::Ping => Call::Ping,
        "after": Call::After(_) => Call::After(Earlier {
            method: "session/send".into(),
            once: "1797684033120-81c3".into(),
        }),
        "status": Call::Status => Call::Status,
        "shutdown": Call::Shutdown => Call::Shutdown,
        "restart": Call::Restart { .. } => Call::Restart { if_idle: true },
        "terminals": Call::Terminals => Call::Terminals,
        "open_terminal": Call::OpenTerminal { .. } => Call::OpenTerminal {
            spec: spec(),
            once: "1797684033200-81c6".into(),
        },
        "attach": Call::Attach { .. } => Call::Attach {
            id: 12,
            columns: 120,
            rows: 40,
            frames: None,
        },
        "resize": Call::Resize { .. } => Call::Resize { id: 12, columns: 100, rows: 30 },
        "close_terminal": Call::CloseTerminal { .. } => Call::CloseTerminal { id: 12 },
        "session_list": Call::SessionList => Call::SessionList,
        "start_session": Call::StartSession { .. } => Call::StartSession {
            launch: launch(),
            once: "1797684033108-81c2".into(),
        },
        "session": Call::Session { .. } => Call::Session {
            id: 4001,
            command: content(&json!({"send": {"message": {"text": "Which beds need water?"}}})),
            once: Some("1797684033120-81c3".into()),
        },
        "session_handle": Call::SessionHandle { .. } => Call::SessionHandle {
            id: 4001,
            call: content(&json!({"act": {"rename": {"title": "Beds", "revision": 2}}})),
            once: Some("1797684033130-81c4".into()),
        },
        "end_session": Call::EndSession { .. } => Call::EndSession { id: 4001 },
        "tabs": Call::Tabs { .. } => Call::Tabs { workspace: Some("w7".into()) },
        "open_tab": Call::OpenTab(_) => Call::OpenTab(new_tab()),
        "start_tab": Call::StartTab { .. } => Call::StartTab {
            once: "1797684033140-81c5".into(),
            tab: "t3".into(),
            launch: Some(launch()),
        },
        "close_tab": Call::CloseTab { .. } => Call::CloseTab { tab: "t3".into() },
        "rename_tab": Call::RenameTab { .. } => Call::RenameTab { tab: "t3".into(), title: "Beds".into(), revision: 4 },
        "move_tab": Call::MoveTab { .. } => Call::MoveTab { tab: "t3".into(), to: 1, revision: 4 },
        "register_tab": Call::RegisterTab(_) => Call::RegisterTab(known_tab()),
        "workspaces": Call::Workspaces => Call::Workspaces,
        "create_workspace": Call::CreateWorkspace(_) => Call::CreateWorkspace(NewWorkspace {
            folder: "garden".into(),
            name: Some("Garden".into()),
            make_folder: true,
            trust: true,
        }),
        "remove_workspace": Call::RemoveWorkspace { .. } => Call::RemoveWorkspace { id: "w7".into(), stop: true },
        "rename_workspace": Call::RenameWorkspace { .. } => Call::RenameWorkspace {
            id: "w7".into(),
            name: "Garden".into(),
            revision: 1,
        },
        "move_workspace": Call::MoveWorkspace { .. } => Call::MoveWorkspace { id: "w7".into(), to: 0, revision: 2 },
        "trust_workspace": Call::TrustWorkspace { .. } => Call::TrustWorkspace { id: "w7".into(), trusted: true },
        "browse_folders": Call::BrowseFolders { .. } => Call::BrowseFolders { folder: Some("/home/ada".into()) },
        "devices": Call::Devices => Call::Devices,
        "pairing_code": Call::PairingCode => Call::PairingCode,
        "enroll_device": Call::EnrollDevice { .. } => Call::EnrollDevice {
            name: "Ada's iPhone".into(),
            public: "MCowBQYDK2VwAyEA".into(),
            kind: DeviceKind::Phone,
            replaces: vec!["d-1".into()],
            allowed: Some(Allowance {
                at_ms: 1_797_684_000_000,
                devices: vec!["d-1".into()],
            }),
        },
        "revoke_device": Call::RevokeDevice { .. } => Call::RevokeDevice { id: "d-1".into() },
        "network": Call::Network => Call::Network,
        "set_network": Call::SetNetwork(_) => Call::SetNetwork(NetworkSettings {
            listen: Listen::Off,
            port: 7419,
            local_network: false,
        }),
        "addon": Call::Addon { .. } => Call::Addon {
            addon: "org.example.weather".into(),
            call: content(&json!({"method": "today", "params": {"city": "Bern"}})),
        },
        "unknown": Call::Unknown(_) => Call::Unknown("org.example.weather/today".into()),
    })
}
