//! What a window keeps for the next start and how it opens again: the tabs a workspace keeps with their places,
//! the groups dragged out of its tab group, which stored workspaces build their windows at once, the order hosted tabs
//! come back in, and the shells of restored tabs starting one after another.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use crate::{SavedAgent, SavedBrowser, SavedFile, SavedGroup, SavedWindow, SavedWorkspace};

/// How a stored workspace opens again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    /// It has agent, browser or editor tabs, which open again after the terminals.
    pub hosted: bool,
    /// Its tabs' windows are built at once, as it is selected, has groups of its own, or is remote; else each is
    /// built once it is needed, and its hosted tabs come back after the window shows.
    pub eager: bool,
}

/// How workspace `index` of `saved` opens again; none for the first one of a window stored before it had its pinned
/// terminal workspace, which was what that workspace in `scratch_base` now is.
pub fn plan(saved: &SavedWindow, index: usize, scratch_base: &Path) -> Option<Plan> {
    let stored = saved.workspaces.get(index)?;
    let was_scratch = index == 0 && !saved.without_scratch && stored.name.is_none() && stored.base == scratch_base;
    if was_scratch {
        return None;
    }
    let hosted = !stored.agents.is_empty() || !stored.browsers.is_empty() || !stored.files.is_empty();
    let eager = saved.selected == Some(index) || !stored.separate.is_empty() || stored.remote.is_some();
    Some(Plan { hosted, eager })
}

/// A tab of a UI crate the restore opens again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hosted<'a> {
    /// An agent tab by its session.
    Agent(&'a str),
    /// A browser tab by its page's address.
    Browser(&'a str),
    /// An editor tab by its file.
    File(&'a Path),
}

/// The agent, browser and editor tabs of `stored` in the order they stood, each with its place among the workspace's
/// tabs and whether it was in front; where two claim one place, agents come first, then browsers, then editors.
pub fn hosted_tabs(stored: &SavedWorkspace) -> Vec<(usize, bool, Hosted<'_>)> {
    let agents = stored
        .agents
        .iter()
        .map(|agent| (agent.at, agent.selected, Hosted::Agent(&agent.session)));
    let browsers = stored
        .browsers
        .iter()
        .map(|browser| (browser.at, browser.selected, Hosted::Browser(&browser.url)));
    let files = stored
        .files
        .iter()
        .map(|file| (file.at, file.selected, Hosted::File(&file.path)));
    let mut tabs: Vec<_> = agents.chain(browsers).chain(files).collect();
    tabs.sort_by_key(|(at, _, _)| *at);
    tabs
}

/// What a tab keeps for the next start, `N` a terminal's panes.
pub enum Keep<N> {
    /// An agent's tab by its session.
    Agent(String),
    /// An editor's tab by its file.
    File(PathBuf),
    /// A browser's tab by its page.
    Browser(String),
    /// A terminal's tab by its panes.
    Terminal(N),
}

/// What a workspace keeps of its tabs.
pub struct Kept<N> {
    /// The agent tabs with their places.
    pub agents: Vec<SavedAgent>,
    /// The browser tabs with their places.
    pub browsers: Vec<SavedBrowser>,
    /// The editor tabs with their places.
    pub files: Vec<SavedFile>,
    /// The terminal tabs' panes in their order.
    pub terminals: Vec<N>,
    /// The place among `terminals` of the tab in front.
    pub selected: Option<usize>,
    /// The ids of the tabs kept in their order, among which the hosted tabs' places count.
    pub ids: Vec<u64>,
}

/// What a workspace keeps of `tabs`, each by its id with what it keeps if anything, tab `front` the one in front.
pub fn keep<N>(tabs: impl IntoIterator<Item = (u64, Option<Keep<N>>)>, front: Option<u64>) -> Kept<N> {
    let mut kept = Kept {
        agents: Vec::new(),
        browsers: Vec::new(),
        files: Vec::new(),
        terminals: Vec::new(),
        selected: None,
        ids: Vec::new(),
    };
    for (id, keep) in tabs {
        let Some(keep) = keep else { continue };
        let at = kept.ids.len();
        let selected = front == Some(id);
        match keep {
            Keep::Agent(session) => kept.agents.push(SavedAgent { at, session, selected }),
            Keep::File(path) => kept.files.push(SavedFile { at, path, selected }),
            Keep::Browser(url) => kept.browsers.push(SavedBrowser { at, url, selected }),
            Keep::Terminal(root) => {
                if selected {
                    kept.selected = Some(kept.terminals.len());
                }
                kept.terminals.push(root);
            }
        }
        kept.ids.push(id);
    }
    kept
}

/// The tab groups of a workspace on screen apart from the one with its tab `front`, each by the places of its tabs
/// among `kept`, the ids of the tabs kept: `tabs` are the workspace's tabs in their order, and `group` gives the tabs
/// of a tab's group on screen in the order of its tab bar with the group's frame, none for a tab off screen.
pub fn separate(
    tabs: &[u64],
    front: Option<u64>,
    kept: &[u64],
    group: impl Fn(u64) -> Option<(Vec<u64>, [f64; 4])>,
) -> Vec<SavedGroup> {
    let mut seen: Vec<u64> = Vec::new();
    let mut groups = Vec::new();
    for tab in tabs {
        if seen.contains(tab) {
            continue;
        }
        let Some((ids, frame)) = group(*tab) else {
            continue;
        };
        seen.extend(&ids);
        if front.is_some_and(|front| ids.contains(&front)) {
            continue;
        }
        let places: Vec<usize> = ids
            .iter()
            .filter_map(|id| kept.iter().position(|own| own == id))
            .collect();
        if !places.is_empty() {
            groups.push(SavedGroup { tabs: places, frame });
        }
    }
    groups
}

/// The restored terminal tabs whose shells wait to start, each by its window and tab, one after another so that input
/// and drawing keep up meanwhile.
#[derive(Debug, Default)]
pub struct Shells {
    waiting: VecDeque<(u64, u64)>,
    scheduled: bool,
}

impl Shells {
    /// Adds `tabs` after those waiting; whether the starts are to be scheduled, as none is under way.
    pub fn queue(&mut self, tabs: impl IntoIterator<Item = (u64, u64)>) -> bool {
        self.waiting.extend(tabs);
        if self.scheduled || self.waiting.is_empty() {
            return false;
        }
        self.scheduled = true;
        true
    }

    /// The next tab whose shells start; with none the starts are over until more are queued.
    pub fn next_due(&mut self) -> Option<(u64, u64)> {
        let next = self.waiting.pop_front();
        self.scheduled = next.is_some();
        next
    }

    /// Takes `tab` out of the queue, as its shells start at once; whether it waited.
    pub fn take(&mut self, tab: (u64, u64)) -> bool {
        let position = self.waiting.iter().position(|waiting| *waiting == tab);
        position.and_then(|position| self.waiting.remove(position)).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace(base: &str) -> SavedWorkspace {
        SavedWorkspace::new(base.into())
    }

    fn window(workspaces: Vec<SavedWorkspace>, selected: Option<usize>, without_scratch: bool) -> SavedWindow {
        SavedWindow {
            frame: None,
            workspaces,
            selected,
            sidebar_hidden: false,
            sidebar_width: None,
            without_scratch,
            grouped: false,
        }
    }

    #[test]
    fn the_old_first_workspace_becomes_the_terminal_and_the_rest_wait_until_needed() {
        let scratch = Path::new("/home");
        let mut with_agent = workspace("/src/b");
        with_agent.agents.push(SavedAgent {
            at: 0,
            session: "s".into(),
            selected: false,
        });
        let old = window(
            vec![workspace("/home"), workspace("/src/a"), with_agent],
            Some(1),
            false,
        );
        assert_eq!(plan(&old, 0, scratch), None, "stored before the Terminal");
        assert_eq!(
            plan(&old, 1, scratch),
            Some(Plan {
                hosted: false,
                eager: true
            }),
            "selected"
        );
        assert_eq!(
            plan(&old, 2, scratch),
            Some(Plan {
                hosted: true,
                eager: false
            }),
            "off screen, its agent comes back after the window shows"
        );
        let new = window(vec![workspace("/home"), workspace("/src/a")], None, true);
        assert_eq!(
            plan(&new, 0, scratch),
            Some(Plan {
                hosted: false,
                eager: false
            }),
            "a workspace of the user's own in the same folder"
        );
        assert_eq!(plan(&new, 5, scratch), None);
    }

    #[test]
    fn hosted_tabs_come_back_at_their_places() {
        let mut stored = workspace("/src");
        stored.files.push(SavedFile {
            at: 3,
            path: "/src/a.rs".into(),
            selected: true,
        });
        stored.browsers.push(SavedBrowser {
            at: 1,
            url: "https://example.org".into(),
            selected: false,
        });
        stored.agents.push(SavedAgent {
            at: 1,
            session: "s".into(),
            selected: false,
        });
        let tabs = hosted_tabs(&stored);
        assert_eq!(
            tabs,
            [
                (1, false, Hosted::Agent("s")),
                (1, false, Hosted::Browser("https://example.org")),
                (3, true, Hosted::File(Path::new("/src/a.rs"))),
            ]
        );
    }

    #[test]
    fn a_workspace_keeps_each_tab_at_its_place_among_those_kept() {
        let tabs = vec![
            (10, Some(Keep::Terminal("t1"))),
            (11, Some(Keep::Agent("s".to_string()))),
            (12, None),
            (13, Some(Keep::Terminal("t2"))),
            (14, Some(Keep::File(PathBuf::from("/a.rs")))),
            (15, Some(Keep::Browser("u".to_string()))),
        ];
        let kept = keep(tabs, Some(13));
        assert_eq!(
            kept.ids,
            [10, 11, 13, 14, 15],
            "a tab that keeps nothing takes no place"
        );
        assert_eq!(kept.terminals, ["t1", "t2"]);
        assert_eq!(kept.selected, Some(1), "the place among the terminals");
        assert_eq!((kept.agents[0].at, kept.agents[0].selected), (1, false));
        assert_eq!(kept.files[0].at, 3);
        assert_eq!(kept.browsers[0].at, 4);
        let front_agent = keep(vec![(1, Some(Keep::<&str>::Agent("s".into())))], Some(1));
        assert!(front_agent.agents[0].selected);
        assert_eq!(front_agent.selected, None);
    }

    #[test]
    fn groups_apart_are_stored_by_their_places_but_never_the_one_in_front() {
        let frame = [1.0, 2.0, 3.0, 4.0];
        let group = |tab: u64| match tab {
            1 | 2 => Some((vec![1, 2], [0.0; 4])),
            3 | 5 => Some((vec![5, 3], frame)),
            6 => Some((vec![6], frame)),
            _ => None,
        };
        let groups = separate(&[1, 2, 3, 4, 5, 6], Some(2), &[1, 2, 3, 5], group);
        assert_eq!(
            groups,
            [SavedGroup {
                tabs: vec![3, 2],
                frame
            }],
            "in the order of its tab bar, once"
        );
    }

    #[test]
    fn shells_start_one_after_another_and_a_tab_in_front_at_once() {
        let mut shells = Shells::default();
        assert!(shells.queue([(1, 10), (1, 11), (1, 12)]));
        assert!(!shells.queue([(2, 20)]), "the starts are under way");
        assert!(shells.take((1, 11)), "it took the keyboard");
        assert!(!shells.take((1, 11)), "and does not start twice");
        assert_eq!(shells.next_due(), Some((1, 10)));
        assert_eq!(shells.next_due(), Some((1, 12)));
        assert_eq!(shells.next_due(), Some((2, 20)));
        assert_eq!(shells.next_due(), None);
        assert!(shells.queue([(3, 30)]), "over, so new starts are scheduled again");
        assert!(!Shells::default().queue([]), "nothing to start");
    }
}
