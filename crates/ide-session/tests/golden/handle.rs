use std::time::{Duration, UNIX_EPOCH};

use ide_agent_core::{AgentError, ErrorKind};
use ide_core::explain::Explained;
use ide_session::manage::model::Account;
use ide_session::manage::{ActCall, Acted, ManageCall, ManageReply, PlaceSpec};
use ide_session::{HandleCall, HandleReply, Pairing, RemoteControl, UsageWindow};
use serde_json::json;

pub(crate) fn place() -> PlaceSpec {
    PlaceSpec {
        cwd: "/home/ada/garden".into(),
        styles: Some(("Explanatory".into(), vec!["Default".into(), "Explanatory".into()])),
    }
}

/// A sample of every call on a session's handle.
pub(crate) fn calls() -> Vec<(&'static str, HandleCall)> {
    samples!(HandleCall {
        "is_ready": HandleCall::IsReady => HandleCall::IsReady,
        "is_ended": HandleCall::IsEnded => HandleCall::IsEnded,
        "session_id": HandleCall::SessionId => HandleCall::SessionId,
        "remote_control": HandleCall::RemoteControl => HandleCall::RemoteControl,
        "set_remote_control": HandleCall::SetRemoteControl(_) => HandleCall::SetRemoteControl(true),
        "usage": HandleCall::Usage => HandleCall::Usage,
        "refresh_context": HandleCall::RefreshContext => HandleCall::RefreshContext,
        "task_output": HandleCall::TaskOutput(_) => HandleCall::TaskOutput("task-3".into()),
        "background": HandleCall::Background(_) => HandleCall::Background("tool-9".into()),
        "set_permission_mode": HandleCall::SetPermissionMode(_) => HandleCall::SetPermissionMode("acceptEdits".into()),
        "set_effort": HandleCall::SetEffort(_) => HandleCall::SetEffort("high".into()),
        "authenticate": HandleCall::Authenticate(_) => HandleCall::Authenticate("oauth-personal".into()),
        "has_process_work": HandleCall::HasProcessWork => HandleCall::HasProcessWork,
        "release": HandleCall::Release => HandleCall::Release,
        "shares_remote": HandleCall::SharesRemote => HandleCall::SharesRemote,
        "pair_phone": HandleCall::PairPhone => HandleCall::PairPhone,
        "commands": HandleCall::Commands => HandleCall::Commands,
        "run_command": HandleCall::RunCommand { .. } => HandleCall::RunCommand {
            name: "review".into(),
            text: "the valves".into(),
        },
        "revert": HandleCall::Revert(_) => HandleCall::Revert("m-7".into()),
        "rewind_files": HandleCall::RewindFiles(_) => HandleCall::RewindFiles("m-7".into()),
        "act": HandleCall::Act(_) => HandleCall::Act(ActCall::Rename {
            title: "Beds".into(),
            revision: 2,
        }),
        "codex_threads": HandleCall::CodexThreads(_) => HandleCall::CodexThreads("/home/ada/garden".into()),
        "manage": HandleCall::Manage { .. } => HandleCall::Manage {
            place: place(),
            call: Box::new(ManageCall::SetGoal {
                objective: Some("Water every bed".into()),
                status: None,
            }),
        },
    })
}

fn explained() -> Explained {
    Explained("the agent is not signed in".into())
}

/// A sample of every reply of a session's handle.
pub(crate) fn replies() -> Vec<(&'static str, HandleReply)> {
    samples!(HandleReply {
        "flag": HandleReply::Flag(_) => HandleReply::Flag(true),
        "text": HandleReply::Text(_) => HandleReply::Text(Some("c-58".into())),
        "remote_control": HandleReply::RemoteControl(_) => HandleReply::RemoteControl(RemoteControl::Connected(
            "https://claude.ai/code/s-1".into(),
        )),
        "usage": HandleReply::Usage(_) => HandleReply::Usage(Some(vec![UsageWindow {
            name: "five_hour".into(),
            utilization: Some(42.5),
            resets_at: Some(UNIX_EPOCH + Duration::from_secs(1_797_700_000)),
        }])),
        "done": HandleReply::Done => HandleReply::Done,
        "refused": HandleReply::Refused(_) => HandleReply::Refused("this agent cannot do that".into()),
        "agent": HandleReply::Agent(_) => HandleReply::Agent(Err(AgentError::new(ErrorKind::Busy, "a turn runs"))),
        "pairing": HandleReply::Pairing(_) => HandleReply::Pairing(Ok(Pairing {
            code: "482913".into(),
            expires: UNIX_EPOCH + Duration::from_secs(1_797_684_300),
        })),
        "outcome": HandleReply::Outcome(_) => HandleReply::Outcome(Err(explained())),
        "commands": HandleReply::Commands(_) => HandleReply::Commands(Some(vec![(
            "compact".into(),
            "Compacts the conversation".into(),
        )])),
        "ran": HandleReply::Ran(_) => HandleReply::Ran(Some(Ok(()))),
        "files": HandleReply::Files(_) => HandleReply::Files(Ok(vec!["beds.md".into(), "valves.rs".into()])),
        "manage": HandleReply::Manage(_) => HandleReply::Manage(ManageReply::Account(Ok(Account {
            signed_in: true,
            method: "Claude account".into(),
            name: Some("ada@example.com".into()),
        }))),
        "acted": HandleReply::Acted(_) => HandleReply::Acted(Ok(Acted {
            conversation: Some("c-59".into()),
            title: Some("Beds (fork)".into()),
            notices: vec!["forked".into()],
            prompts: vec!["/compact".into()],
        })),
        "threads": HandleReply::Threads(_) => HandleReply::Threads(Some(vec![json!({"id": "c-58", "title": "Beds"})])),
    })
}

/// A sample of every action command.
pub(crate) fn actions() -> Vec<(&'static str, ActCall)> {
    samples!(ActCall {
        "compact": ActCall::Compact => ActCall::Compact,
        "fork": ActCall::Fork => ActCall::Fork,
        "rename": ActCall::Rename { .. } => ActCall::Rename {
            title: "Beds".into(),
            revision: 2,
        },
        "archive": ActCall::Archive => ActCall::Archive,
        "delete": ActCall::Delete => ActCall::Delete,
        "init": ActCall::Init => ActCall::Init,
        "plan": ActCall::Plan(_) => ActCall::Plan("water the beds".into()),
    })
}
