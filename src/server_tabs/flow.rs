//! What the Mac does with the tabs of a server, decided from what it knows: how the shell of a terminal view starts,
//! what follows the server's answer to it, and where a list the server sent goes.

use std::collections::HashMap;
use std::hash::Hash;
use std::path::PathBuf;

use ide_ui_agent::Unreached;

use super::plan::Step;
use crate::server_agents::{Answered, Joined};

/// What a terminal view that is to start its shell knows of the server.
#[derive(Default)]
pub(super) struct Starts {
    /// It starts already, or waits for the server's list as its terminal there is lost.
    pub(super) waits: bool,
    /// The server's tab it shows.
    pub(super) tab: Option<String>,
    /// The stand-ins folder of the machine whose server keeps that tab.
    pub(super) host: Option<PathBuf>,
    /// The app's server keeps tabs.
    pub(super) keeps: bool,
    /// It joins the server's terminal it showed before a restart, or started without a tab before.
    pub(super) apart: bool,
    /// The server's workspace of its window.
    pub(super) listed: Option<String>,
}

/// How the shell of a terminal view starts.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Start {
    /// Nothing is to do now.
    Waits,
    /// As this tab of the server of the machine with this stand-ins folder.
    There(String, PathBuf),
    /// In the server without a tab, in a new terminal only where `opens`.
    Apart { opens: bool },
    /// As this tab of the app's server.
    Tab(String),
    /// As a new tab of this workspace of the server.
    New(String),
}

impl Starts {
    pub(super) fn how(self) -> Start {
        match self {
            Starts { waits: true, .. } => Start::Waits,
            Starts {
                tab: Some(tab),
                host: Some(host),
                ..
            } => Start::There(tab, host),
            Starts { keeps: false, .. } => Start::Apart { opens: true },
            Starts { tab: Some(tab), .. } => Start::Tab(tab),
            Starts {
                apart: true, listed, ..
            } => Start::Apart {
                opens: listed.is_none(),
            },
            Starts {
                listed: Some(workspace),
                ..
            } => Start::New(workspace),
            Starts { listed: None, .. } => Start::Apart { opens: true },
        }
    }
}

/// Whether the server may have done what it was asked although no answer came.
pub(super) fn is_open(why: Unreached) -> bool {
    matches!(why, Unreached::Unanswered | Unreached::Unknowable)
}

/// What follows the server's answer to the start of a terminal's tab.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Came {
    /// The view joins the terminal of this id.
    Runs(u64),
    /// The view shows locked until its folder is trusted (E441).
    Locked,
    /// The server may have opened the tab, so no other shell starts: the view asks again under the same key.
    Unanswered,
    /// The server did not take it: the shell starts without a tab.
    Apart,
}

/// What follows `answered` in a folder the user `trusted`.
pub(super) fn came(answered: &Answered, trusted: impl FnOnce() -> bool) -> Came {
    match answered {
        Ok(Ok(entry)) => entry.terminal.map_or(Came::Locked, Came::Runs),
        Ok(Err(_)) if !trusted() => Came::Locked,
        Err(why) if is_open(*why) => Came::Unanswered,
        Ok(Err(_)) | Err(_) => Came::Apart,
    }
}

/// What follows the server's answer to a terminal without a tab.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum CameApart {
    /// The view joins the terminal of this id, whose shell has this process number.
    Runs(u64, u32),
    /// The server lost the terminal the view showed: the view waits for the server's list, which may keep its tab.
    Lost,
    Locked,
    Unanswered,
    /// None can run in the server, so the shell starts here.
    Here,
}

/// What follows `joined` in a folder the user `distrusted`.
pub(super) fn came_apart(joined: &Joined, distrusted: impl FnOnce() -> bool) -> CameApart {
    match joined {
        Ok(Some((terminal, pid))) => CameApart::Runs(*terminal, *pid),
        Ok(None) => CameApart::Lost,
        Err(why) if is_open(*why) => CameApart::Unanswered,
        Err(_) if distrusted() => CameApart::Locked,
        Err(_) => CameApart::Here,
    }
}

/// Where the list of a workspace's tabs goes.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Goes {
    /// To the window that shows the workspace.
    Window,
    /// Nowhere yet: a launch still puts the workspace back and reads the lists again after it.
    Later,
    /// To a window that opens behind the others for the tabs the list has.
    Behind,
    Nowhere,
}

/// Where a list goes whose workspace has a window if `shown`, is still put back if `coming`, and has tabs this Mac does
/// not show if `opens`.
pub(super) fn goes(shown: bool, coming: impl FnOnce() -> bool, opens: impl FnOnce() -> bool) -> Goes {
    if shown {
        Goes::Window
    } else if coming() {
        Goes::Later
    } else if opens() {
        Goes::Behind
    } else {
        Goes::Nowhere
    }
}

/// `steps` as those that wait for the end of a drag and those carried out now: while the button is `held` it may drag a
/// tab, whose place is not settled and whose tab bar must not change under it.
pub(super) fn held_back(steps: Vec<Step>, held: bool) -> (Vec<Step>, Vec<Step>) {
    let places = |step: &Step| matches!(step, Step::Move(..) | Step::Reorder(_));
    steps.into_iter().partition(|step| held && places(step))
}

/// How many of the documents with unsaved text `now`, each at a revision, were changed since they were as in `before`.
pub(super) fn edited_since<K: Eq + Hash, R: PartialEq>(before: &HashMap<K, R>, now: &HashMap<K, R>) -> usize {
    now.iter()
        .filter(|(document, revision)| before.get(document) != Some(*revision))
        .count()
}

#[cfg(test)]
mod tests {
    use ide_session::LaunchError;
    use ide_wire::{TabEntry, TabKind};

    use super::*;

    fn entry(terminal: Option<u64>) -> TabEntry {
        TabEntry {
            id: "t1".into(),
            kind: TabKind::Terminal,
            title: String::new(),
            agent: None,
            conversation: None,
            session: None,
            terminal,
            trusted: true,
            once: None,
        }
    }

    fn kept(tab: Option<&str>, listed: Option<&str>) -> Starts {
        Starts {
            keeps: true,
            tab: tab.map(str::to_owned),
            listed: listed.map(str::to_owned),
            ..Starts::default()
        }
    }

    #[test]
    fn a_terminal_starts_as_its_tab_where_that_is_kept_else_as_a_new_one() {
        assert_eq!(kept(Some("t"), Some("w")).how(), Start::Tab("t".into()));
        assert_eq!(kept(None, Some("w")).how(), Start::New("w".into()));
        assert_eq!(kept(None, None).how(), Start::Apart { opens: true });
        let there = Starts {
            host: Some("/bin".into()),
            keeps: false,
            ..kept(Some("t"), None)
        };
        assert_eq!(
            there.how(),
            Start::There("t".into(), "/bin".into()),
            "without the app's server"
        );
    }

    #[test]
    fn a_terminal_does_not_start_twice() {
        let starts = Starts {
            waits: true,
            ..kept(Some("t"), Some("w"))
        };
        assert_eq!(starts.how(), Start::Waits);
    }

    #[test]
    fn a_restored_terminal_waits_for_the_list_that_may_keep_its_tab() {
        let restored = |listed| Starts {
            apart: true,
            ..kept(None, listed)
        };
        assert_eq!(restored(Some("w")).how(), Start::Apart { opens: false });
        assert_eq!(restored(None).how(), Start::Apart { opens: true });
        let older = Starts {
            keeps: false,
            ..restored(Some("w"))
        };
        assert_eq!(
            older.how(),
            Start::Apart { opens: true },
            "a server without tabs sends no list"
        );
    }

    #[test]
    fn a_start_without_an_answer_starts_no_second_shell() {
        for why in [Unreached::Unanswered, Unreached::Unknowable] {
            assert_eq!(came(&Err(why), || false), Came::Unanswered);
            assert_eq!(came_apart(&Err(why), || true), CameApart::Unanswered);
        }
        assert_eq!(came(&Err(Unreached::Mismatch), || true), Came::Apart);
        assert_eq!(came_apart(&Err(Unreached::Mismatch), || false), CameApart::Here);
    }

    #[test]
    fn a_terminal_in_a_folder_that_is_not_trusted_shows_locked() {
        let refused = || Ok(Err(LaunchError::Start("no".into())));
        assert_eq!(came(&refused(), || false), Came::Locked);
        assert_eq!(came(&refused(), || true), Came::Apart);
        assert_eq!(came(&Ok(Ok(entry(None))), || true), Came::Locked);
        assert_eq!(came(&Ok(Ok(entry(Some(4)))), || true), Came::Runs(4));
        assert_eq!(came_apart(&Err(Unreached::Gone), || true), CameApart::Locked);
        assert_eq!(came_apart(&Ok(None), || true), CameApart::Lost);
        assert_eq!(came_apart(&Ok(Some((4, 9))), || true), CameApart::Runs(4, 9));
    }

    #[test]
    fn a_list_opens_a_window_only_for_tabs_no_other_window_shows_or_will_show() {
        assert_eq!(goes(true, || true, || true), Goes::Window);
        assert_eq!(goes(false, || true, || true), Goes::Later);
        assert_eq!(goes(false, || false, || true), Goes::Behind);
        assert_eq!(goes(false, || false, || false), Goes::Nowhere);
    }

    #[test]
    fn places_wait_for_the_end_of_a_drag_and_nothing_else_does() {
        let steps = || {
            vec![
                Step::Move("t1".into(), 0, 1),
                Step::Open(entry(None)),
                Step::Reorder(Vec::new()),
            ]
        };
        let (later, now) = held_back(steps(), true);
        assert_eq!((later.len(), now.len()), (2, 1));
        assert!(matches!(now[0], Step::Open(_)));
        let (later, now) = held_back(steps(), false);
        assert_eq!((later.len(), now.len()), (0, 3));
    }

    #[test]
    fn a_document_counts_as_edited_when_its_text_is_not_the_one_the_user_gave_up() {
        let before = HashMap::from([(1, 10), (2, 20), (3, 30)]);
        let now = HashMap::from([(1, 10), (2, 21), (4, 1)]);
        assert_eq!(edited_since(&before, &now), 2);
        assert_eq!(edited_since(&before, &before), 0);
    }
}
