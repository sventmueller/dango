//! Which thread an open thread screen follows once its session leaves the snapshot (E404, E417): the server keeps a
//! thread's id; where an older one still renames it, the session with the same thread id takes its place. Only where
//! the snapshot names no thread id at all, as an older Mac's, the one new thread of the same agent counts, and only
//! while a prompt this screen sent has not shown in the thread yet, which is what starts the session that renames it.

use std::collections::HashSet;

use crate::{Kind, Session, mac_prefix};

/// The session that takes the place of `last`, which the workspace's sessions `now` no longer list: the one of the
/// same server tab (docs/phase-30.md, E442), else the one with the same thread id; where neither names one and a prompt from this screen still `waits`, the only agent thread of the
/// same agent and Mac that the sessions `before`, when `last` was still listed, did not have. Two such new threads
/// leave the screen where it is.
pub fn successor(last: &Session, before: &HashSet<String>, now: &[Session], waits: bool) -> Option<String> {
    if now.iter().any(|session| session.id == last.id) {
        return None;
    }
    if let Some(tab) = &last.tab {
        return (now.iter())
            .find(|session| session.tab.as_ref() == Some(tab))
            .map(|same| same.id.clone());
    }
    if let Some(thread) = &last.thread {
        return (now.iter())
            .find(|session| session.thread.as_ref() == Some(thread))
            .map(|same| same.id.clone());
    }
    if !waits || now.iter().any(|session| session.thread.is_some()) {
        return None;
    }
    let mut new = now.iter().filter(|session| {
        session.kind == Kind::Agent
            && session.agent == last.agent
            && !before.contains(&session.id)
            && mac_prefix(&session.id) == mac_prefix(&last.id)
    });
    let only = new.next()?;
    new.next().is_none().then(|| only.id.clone())
}

/// Whether `last`, a tab its server keeps, was closed: the workspace's sessions `now` list neither it nor its tab. A
/// session of an older server, which names no tab, is never known closed this way.
pub fn closed(last: &Session, now: &[Session]) -> bool {
    let Some(tab) = &last.tab else { return false };
    !now.iter()
        .any(|session| session.id == last.id || session.tab.as_ref() == Some(tab))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Status;

    fn thread(id: &str, agent: &str) -> Session {
        Session {
            id: id.into(),
            workspace: "m.1.0-w1".into(),
            kind: Kind::Agent,
            title: "Fix the build".into(),
            detail: String::new(),
            status: Status::Idle,
            agent: Some(agent.into()),
            finished: 0,
            thread: None,
            command: None,
            tab: None,
        }
    }

    fn successor_of(last: &Session, before: &HashSet<String>, now: &[Session]) -> Option<String> {
        successor(last, before, now, true)
    }

    #[test]
    fn a_thread_renamed_by_its_server_is_followed_when_it_is_the_only_new_one() {
        let last = thread("m.1.0-c00ff", "claude");
        let before: HashSet<String> = ["m.1.0-c00ff".into(), "m.1.0-a1".into()].into();
        let other = thread("m.1.0-a1", "claude");
        assert_eq!(
            successor_of(&last, &before, &[other.clone(), last.clone()]),
            None,
            "still listed"
        );
        assert_eq!(
            successor_of(&last, &before, &[other.clone(), thread("m.1.0-a2", "claude")]),
            Some("m.1.0-a2".into())
        );
        assert_eq!(
            successor_of(&last, &before, std::slice::from_ref(&other)),
            None,
            "nothing new yet"
        );
        assert_eq!(
            successor_of(&last, &before, &[thread("m.1.0-a2", "codex")]),
            None,
            "another agent"
        );
        assert_eq!(
            successor_of(&last, &before, &[thread("n.2.0-a2", "claude")]),
            None,
            "another Mac"
        );
        let two = [thread("m.1.0-a2", "claude"), thread("m.1.0-a3", "claude")];
        assert_eq!(
            successor_of(&last, &before, &two),
            None,
            "two new ones leave it open which"
        );
        let terminal = Session {
            kind: Kind::Terminal,
            ..thread("m.1.0-t4", "claude")
        };
        assert_eq!(successor_of(&last, &before, &[terminal]), None);
        assert_eq!(
            successor(&last, &before, &[other, thread("m.1.0-a2", "claude")], false),
            None,
            "no prompt of this screen waits, so nothing ties the new thread to it"
        );
    }

    #[test]
    fn a_thread_id_names_the_successor_even_among_several_new_threads() {
        let named = |id: &str, thread: &str| Session {
            thread: Some(thread.into()),
            ..thread_of(id)
        };
        let last = named("m.1.0-c00ff", "t-1");
        let before: HashSet<String> = ["m.1.0-c00ff".into()].into();
        let now = [named("m.1.0-a2", "t-2"), named("m.1.0-a3", "t-1")];
        assert_eq!(successor_of(&last, &before, &now), Some("m.1.0-a3".into()));
        let others = [named("m.1.0-a2", "t-2")];
        assert_eq!(
            successor_of(&last, &before, &others),
            None,
            "another thread is no successor"
        );
        assert_eq!(
            successor_of(&last, &before, &[thread_of("m.1.0-a4")]),
            None,
            "a thread with an id follows only that id, not a new thread without one"
        );
    }

    fn thread_of(id: &str) -> Session {
        thread(id, "claude")
    }

    #[test]
    fn a_server_tab_is_followed_by_its_tab_and_known_closed_once_it_is_gone() {
        let tab = |id: &str, tab: &str, thread: Option<&str>| Session {
            tab: Some(tab.into()),
            thread: thread.map(str::to_owned),
            ..thread_of(id)
        };
        let last = tab("m.1.0-x7", "7", None);
        let before: HashSet<String> = ["m.1.0-x7".into()].into();
        let now = [tab("m.1.0-a3", "3", Some("t-3")), tab("m.1.0-a9", "7", Some("t-9"))];
        assert_eq!(successor_of(&last, &before, &now), Some("m.1.0-a9".into()));
        assert!(!closed(&last, &now));
        let other = [tab("m.1.0-a3", "3", Some("t-3")), thread_of("m.1.0-a4")];
        assert_eq!(
            successor_of(&last, &before, &other),
            None,
            "a new thread of the same agent is not the tab's"
        );
        assert!(closed(&last, &other));
        assert!(!closed(&last, std::slice::from_ref(&last)));
        assert!(!closed(&thread_of("m.1.0-a1"), &[]), "an older server names no tab");
    }
}
