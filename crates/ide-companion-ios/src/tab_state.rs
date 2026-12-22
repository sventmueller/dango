//! How a tab its server keeps stands (docs/phase-30.md, E442): whether something runs behind it, and whether its folder
//! lets anything start. A session of an older server, which names no tab, always runs as it did.

use ide_companion::{Kind, Session};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Standing {
    #[default]
    Runs,
    /// Nothing runs behind it on its server, as after a restart; a prompt starts it again.
    Stopped,
    /// Its folder is not trusted, so nothing starts in it (E22, E441).
    Locked,
}

/// How `session` stands in a workspace that `runs` new work or not.
pub(crate) fn of(session: &Session, runs: bool) -> Standing {
    let Some(tab) = &session.tab else {
        return Standing::Runs;
    };
    if !runs {
        return Standing::Locked;
    }
    // A Mac that shows the tab names its thread, and the server hands what it gets for the tab to that Mac.
    let idle = match session.kind {
        Kind::Agent => session.thread.is_none(),
        Kind::Terminal => session.id.ends_with(&format!("-x{tab}")),
        Kind::Order => false,
    };
    if idle { Standing::Stopped } else { Standing::Runs }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_companion::Status;

    fn session(id: &str, kind: Kind, tab: Option<&str>, thread: Option<&str>) -> Session {
        Session {
            id: id.into(),
            workspace: "m-w1".into(),
            kind,
            title: "t".into(),
            detail: String::new(),
            status: Status::Idle,
            agent: None,
            finished: 0,
            thread: thread.map(str::to_owned),
            command: None,
            tab: tab.map(str::to_owned),
        }
    }

    #[test]
    fn a_tab_stands_by_what_runs_behind_it_and_its_folder() {
        let agent = |tab, thread| session("m-x4", Kind::Agent, tab, thread);
        assert_eq!(of(&agent(None, None), true), Standing::Runs, "an older server's");
        assert_eq!(of(&agent(None, None), false), Standing::Runs, "an older server's");
        assert_eq!(of(&agent(Some("4"), None), true), Standing::Stopped);
        assert_eq!(of(&agent(Some("4"), Some("t-1")), true), Standing::Runs);
        assert_eq!(of(&agent(Some("4"), Some("t-1")), false), Standing::Locked);
        let terminal = |id| session(id, Kind::Terminal, Some("4"), None);
        assert_eq!(of(&terminal("m-x4"), true), Standing::Stopped);
        assert_eq!(of(&terminal("m-t9"), true), Standing::Runs);
        assert_eq!(of(&terminal("m-x4"), false), Standing::Locked);
    }
}
