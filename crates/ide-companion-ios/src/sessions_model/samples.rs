//! Sessions for the tests of a workspace's screen.

use ide_companion::{Kind, Session, Status};

pub(crate) fn agent(id: &str) -> Session {
    Session {
        id: id.into(),
        workspace: "app".into(),
        kind: Kind::Agent,
        title: id.into(),
        detail: String::new(),
        status: Status::Idle,
        agent: Some("claude".into()),
        finished: 0,
        thread: None,
        command: None,
        tab: None,
    }
}

pub(crate) fn terminal(id: &str) -> Session {
    Session {
        kind: Kind::Terminal,
        agent: None,
        ..agent(id)
    }
}
