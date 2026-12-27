use std::collections::BTreeMap;

use ide_base::actor::Actor;
use serde_json::json;

use super::calls::{capabilities, content, hello, launch, limits, more, spec};
use super::samples;
use crate::{
    Call, ClientInfo, ClientKind, DeviceInfo, DeviceKind, DeviceList, EnrolledDevice, FolderList, Listen,
    NetworkSettings, NetworkState, NewTab, NewWorkspace, OpenedTerminal, Opening, PairingCode, Refusal, Reply,
    RevokedDevice, SessionEntry, SessionList, Status, TabEntry, TabKind, TabList, TerminalFront, TerminalInfo,
    TerminalList, Welcome, WorkspaceEntry, WorkspaceList, refusal,
};

/// The replies the server never keeps on its disk, as they only stand on the wire.
pub(super) const NEVER_KEPT: [&str; 1] = ["fields"];

fn tab() -> TabEntry {
    TabEntry {
        id: "t3".into(),
        kind: TabKind::Agent,
        title: "Beds".into(),
        agent: Some("claude".into()),
        conversation: Some("c-58".into()),
        session: Some(4001),
        terminal: Some(12),
        trusted: true,
        once: Some("1797684033108-81c2".into()),
        led: false,
    }
}

fn workspace() -> WorkspaceEntry {
    WorkspaceEntry {
        id: "w7".into(),
        folder: "/home/ada/garden".into(),
        name: "Garden".into(),
        shown: "~/garden".into(),
        trusted: true,
        trusted_by: Some(Actor {
            kind: "phone".into(),
            device: Some("d-2".into()),
            name: Some("Ada's iPhone".into()),
            more: *more("org.example.seat"),
        }),
    }
}

fn status() -> Status {
    Status {
        instance: "5f1c".into(),
        version: "1.0.51".into(),
        pid: 4242,
        started_ms: 1_797_684_000_000,
        now_ms: 1_797_684_033_000,
        clients: vec![ClientInfo {
            kind: ClientKind::Phone,
            version: "1.0.50".into(),
        }],
        build: "b-17".into(),
        running: vec!["claude in Garden".into()],
        unknown: true,
        addons: BTreeMap::from([("cloud".into(), content(&json!({"available": false})))]),
    }
}

fn network() -> NetworkState {
    NetworkState {
        settings: NetworkSettings {
            listen: Listen::Automatic,
            port: 7419,
            local_network: false,
        },
        listening: vec!["100.64.0.7:7419".into()],
        fingerprint: "ab12cd34".into(),
        pairing: Some(PairingCode {
            code: "482913".into(),
            until_ms: 1_797_684_300_000,
        }),
        revoked: vec![RevokedDevice {
            id: "d-1".into(),
            revoked_ms: 1_797_680_000_000,
        }],
    }
}

/// A sample of every reply.
pub(super) fn samples() -> Vec<(&'static str, Reply)> {
    samples!(Reply {
        "done": Reply::Done => Reply::Done,
        "refused": Reply::Refused(_) => Reply::Refused(
            Refusal::coded(refusal::RUNNING, "the call still runs").with(refusal::REVISION, 3)
        ),
        "welcome": Reply::Welcome(_) => Reply::Welcome(Welcome {
            instance: "5f1c".into(),
            version: "1.0.51".into(),
            protocol: 6,
            capabilities: capabilities(),
            limits: limits(),
            more: more("org.example.hint"),
        }),
        "pong": Reply::Pong { .. } => Reply::Pong { instance: "5f1c".into() },
        "status": Reply::Status(_) => Reply::Status(status()),
        "terminals": Reply::Terminals(_) => Reply::Terminals(TerminalList {
            revision: 5,
            terminals: vec![TerminalInfo {
                id: 12,
                cwd: "/home/ada/garden".into(),
                title: "top".into(),
                front: TerminalFront::Agent("claude".into()),
                password: true,
                running: true,
                name: Some("watch".into()),
                pid: 4243,
            }],
        }),
        "attached": Reply::Attached { .. } => Reply::Attached { protocol: 6 },
        "terminal": Reply::Terminal(_) => Reply::Terminal(OpenedTerminal { id: 12, pid: 4243 }),
        "session_list": Reply::SessionList(_) => Reply::SessionList(SessionList {
            revision: 8,
            sessions: vec![SessionEntry {
                id: 4001,
                resume: Some("c-58".into()),
                title: Some("Beds".into()),
                parked: true,
            }],
        }),
        "started": Reply::Started { .. } => Reply::Started { session: 4001 },
        "answer": Reply::Answer(_) => Reply::Answer(Some(content(&json!({"forecast": "rain"})))),
        "fields": Reply::Fields(_) => Reply::Fields(content(&json!({
            "kind": "claude",
            "ended": false,
            "ready": true,
            "takes_prompts": true,
            "replay": false
        }))),
        "tabs": Reply::Tabs(_) => Reply::Tabs(vec![TabList {
            workspace: "w7".into(),
            revision: 4,
            tabs: vec![tab()],
            epoch: "e-2".into(),
        }]),
        "tab": Reply::Tab(_) => Reply::Tab(tab()),
        "workspaces": Reply::Workspaces(_) => Reply::Workspaces(WorkspaceList {
            revision: 2,
            workspaces: vec![workspace()],
        }),
        "workspace": Reply::Workspace(_) => Reply::Workspace(workspace()),
        "folders": Reply::Folders(_) => Reply::Folders(FolderList {
            folder: "/home/ada".into(),
            shown: "~".into(),
            parent: Some("/home".into()),
            folders: vec!["garden".into(), "notes".into()],
        }),
        "devices": Reply::Devices(_) => Reply::Devices(DeviceList {
            revision: 3,
            devices: vec![DeviceInfo {
                id: "d-2".into(),
                name: "Ada's iPhone".into(),
                paired_ms: 1_797_600_000_000,
                seen_ms: Some(1_797_684_000_000),
                lapsed: true,
            }],
        }),
        "pairing_code": Reply::PairingCode(_) => Reply::PairingCode(PairingCode {
            code: "482913".into(),
            until_ms: 1_797_684_300_000,
        }),
        "enrolled": Reply::Enrolled(_) => Reply::Enrolled(EnrolledDevice {
            device: "d-2".into(),
            fingerprint: "ab12cd34".into(),
            port: 7419,
        }),
        "network": Reply::Network(_) => Reply::Network(network()),
    })
}

/// The call `reply` answers, which tells how its result reads.
pub(super) fn asked(reply: &Reply) -> Call {
    match reply {
        Reply::Done | Reply::Refused(_) => Call::RenameTab {
            tab: "t3".into(),
            title: "Beds".into(),
            revision: 4,
        },
        Reply::Welcome(_) => Call::Hello(hello()),
        Reply::Pong { .. } => Call::Ping,
        Reply::Status(_) => Call::Status,
        Reply::Terminals(_) => Call::Terminals,
        Reply::Attached { .. } => Call::Attach {
            id: 12,
            columns: 120,
            rows: 40,
            frames: None,
        },
        Reply::Terminal(_) => Call::OpenTerminal {
            spec: spec(),
            once: "1797684033200-81c6".into(),
        },
        Reply::SessionList(_) => Call::SessionList,
        Reply::Started { .. } => Call::StartSession {
            launch: launch(),
            once: "1797684033108-81c2".into(),
        },
        Reply::Answer(_) => Call::Addon {
            addon: "org.example.weather".into(),
            call: content(&json!({"method": "today", "params": {}})),
        },
        Reply::Fields(_) => Call::Session {
            id: 4001,
            command: content(&json!("state")),
            once: None,
        },
        Reply::Tabs(_) => Call::Tabs { workspace: None },
        Reply::Tab(_) => Call::OpenTab(NewTab {
            once: "1797684033108-81c2".into(),
            workspace: "w7".into(),
            opening: Opening::Terminal { spec: None },
            title: None,
            at: None,
        }),
        Reply::Workspaces(_) => Call::Workspaces,
        Reply::Workspace(_) => Call::CreateWorkspace(NewWorkspace {
            folder: "garden".into(),
            name: None,
            make_folder: false,
            trust: false,
        }),
        Reply::Folders(_) => Call::BrowseFolders { folder: None },
        Reply::Devices(_) => Call::Devices,
        Reply::PairingCode(_) => Call::PairingCode,
        Reply::Enrolled(_) => Call::EnrollDevice {
            name: "Ada's iPhone".into(),
            public: "MCowBQYDK2VwAyEA".into(),
            kind: DeviceKind::Phone,
            replaces: Vec::new(),
            allowed: None,
        },
        Reply::Network(_) => Call::Network,
    }
}
