//! What a path or a tapped notification opens from the first screen, which waits until the snapshots were read once.

use ide_companion::{Notice, Source, Workspace};

/// What is to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Opening {
    /// The path of a launch argument: `<workspace>[/<session>]` or `settings[/accounts]`.
    Path(String),
    /// What a tapped notification is about.
    Notice(Notice),
}

/// The screens an opening leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Shown {
    Settings {
        accounts: bool,
    },
    /// The workspace and what lies over it, put there without animation.
    Workspace(Workspace, Option<String>),
    /// The workspace, or the session over the list alone, sliding in.
    Reveal(Workspace, Option<String>),
    /// A thread whose workspace no snapshot lists.
    Thread(String),
    /// An order whose workspace no snapshot lists.
    Order(String),
    /// The list itself.
    List,
}

/// Whether the snapshots were read, and what waits for them.
#[derive(Debug)]
pub(crate) enum Openings {
    Awaits(Option<Opening>),
    Read,
}

impl Openings {
    /// Whether the snapshots were read once, so that a missing workspace or session is really missing.
    pub(crate) fn read(&self) -> bool {
        matches!(self, Openings::Read)
    }

    /// The snapshots are there; gives what waited for them.
    pub(crate) fn arrived(&mut self) -> Option<Opening> {
        match std::mem::replace(self, Openings::Read) {
            Openings::Awaits(waiting) => waiting,
            Openings::Read => None,
        }
    }

    /// The snapshots could not be read: a thread or order a notification is about opens all the same.
    pub(crate) fn unread(&mut self) -> Option<Shown> {
        let Openings::Awaits(waiting) = self else {
            return None;
        };
        match waiting.take()? {
            Opening::Notice(notice) => alone(&notice),
            Opening::Path(_) => None,
        }
    }

    /// What `opening` leads to among the workspaces of `source`, while `front` is the session the screen in front shows;
    /// before the snapshots were read it waits for them.
    pub(crate) fn open(&mut self, opening: Opening, source: &dyn Source, front: Option<&str>) -> Option<Shown> {
        let shown = match &opening {
            Opening::Path(path) => at(path, source),
            Opening::Notice(notice) if self.read() => about(notice, source, front),
            Opening::Notice(_) => None,
        };
        if shown.is_none()
            && let Openings::Awaits(waiting) = self
        {
            *waiting = Some(opening);
        }
        shown
    }
}

fn at(path: &str, source: &dyn Source) -> Option<Shown> {
    let (first, rest) = path
        .split_once('/')
        .map_or((path, None), |(first, rest)| (first, Some(rest)));
    if first == "settings" {
        return Some(Shown::Settings {
            accounts: rest == Some("accounts"),
        });
    }
    let workspace = source.workspaces().into_iter().find(|w| w.id == first)?;
    Some(Shown::Workspace(workspace, rest.map(str::to_owned)))
}

fn about(notice: &Notice, source: &dyn Source, front: Option<&str>) -> Option<Shown> {
    let workspaces = source.workspaces();
    match notice {
        Notice::Waits(session) | Notice::Done(session) | Notice::Order(session) => {
            if front == Some(session.as_str()) {
                return None;
            }
            let home = (workspaces.into_iter()).find(|w| source.sessions(&w.id).iter().any(|s| s.id == *session));
            match home {
                Some(workspace) => Some(Shown::Reveal(workspace, Some(session.clone()))),
                None => alone(notice),
            }
        }
        Notice::Ci(id) => (workspaces.into_iter())
            .find(|w| w.id == *id)
            .map(|workspace| Shown::Reveal(workspace, None)),
        Notice::Many(_) => alone(notice),
    }
}

/// What `notice` opens without the workspace it is in.
fn alone(notice: &Notice) -> Option<Shown> {
    match notice {
        Notice::Waits(session) | Notice::Done(session) => Some(Shown::Thread(session.clone())),
        Notice::Order(session) => Some(Shown::Order(session.clone())),
        Notice::Ci(_) => None,
        Notice::Many(_) => Some(Shown::List),
    }
}

#[cfg(test)]
mod tests {
    use ide_companion::{Snapshots, Status};

    use super::super::samples::{machine, session, shown, workspace};
    use super::*;

    fn source() -> Snapshots {
        let sessions = vec![session("a-1", "a-1-7", Status::Waiting)];
        shown(&[machine("a", 1.0, vec![workspace("a-1")], sessions)])
    }

    fn waits(id: &str) -> Opening {
        Opening::Notice(Notice::Waits(id.into()))
    }

    #[test]
    fn a_tapped_notification_waits_for_the_snapshots_and_then_opens_its_session() {
        let mut openings = Openings::Awaits(None);
        assert_eq!(openings.open(waits("a-1-7"), &Snapshots::default(), None), None);
        assert!(!openings.read());
        let waiting = openings.arrived().unwrap();
        assert!(openings.read());
        let shown = openings.open(waiting, &source(), None);
        assert!(matches!(shown, Some(Shown::Reveal(w, Some(s))) if w.id == "a-1" && s == "a-1-7"));
        assert_eq!(openings.arrived(), None, "it opens once");
    }

    #[test]
    fn a_notification_opens_its_thread_alone_when_nothing_lists_it_or_nothing_could_be_read() {
        let mut openings = Openings::Awaits(None);
        openings.open(waits("b-9"), &Snapshots::default(), None);
        assert_eq!(openings.unread(), Some(Shown::Thread("b-9".into())));
        assert_eq!(openings.unread(), None);
        let mut read = Openings::Read;
        let mut open = |notice| read.open(Opening::Notice(notice), &source(), None);
        assert_eq!(open(Notice::Done("b-9".into())), Some(Shown::Thread("b-9".into())));
        assert_eq!(open(Notice::Order("b-8".into())), Some(Shown::Order("b-8".into())));
        assert_eq!(open(Notice::Ci("gone".into())), None);
    }

    #[test]
    fn a_session_already_in_front_opens_nothing_again() {
        let mut openings = Openings::Read;
        assert_eq!(openings.open(waits("a-1-7"), &source(), Some("a-1-7")), None);
        assert!(openings.open(waits("a-1-7"), &source(), Some("other")).is_some());
    }

    #[test]
    fn a_path_opens_a_workspace_with_what_follows_it_or_the_settings() {
        let mut openings = Openings::Awaits(None);
        let path = |path: &str| Opening::Path(path.into());
        let settings = openings.open(path("settings/accounts"), &Snapshots::default(), None);
        assert_eq!(settings, Some(Shown::Settings { accounts: true }));
        assert_eq!(openings.open(path("a-1/git/x"), &Snapshots::default(), None), None);
        assert_eq!(openings.arrived(), Some(path("a-1/git/x")));
        let shown = openings.open(path("a-1/git/x"), &source(), None);
        assert!(matches!(shown, Some(Shown::Workspace(_, Some(rest))) if rest == "git/x"));
        assert_eq!(openings.open(path("gone"), &source(), None), None);
        assert_eq!(openings.arrived(), None, "a missing workspace is really missing");
    }
}
