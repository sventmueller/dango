//! How a launch puts the windows of the last run back: which of them open with which tabs, which copies a crash left
//! join them, which workspaces of a group come back at once and in which order the others follow.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use ide_document::recovery::Pending;

use crate::record::{TabRecord, WindowRecord};

/// The windows to open at launch, from the windows of the last run and the copies a crash left: every recorded window
/// if `reopen`, else only the tabs that hold a copy. A copy no record names joins the window of its folder, or one of
/// its own. A window whose folder is gone keeps only its copies, and a window without a folder comes back only with
/// editor tabs.
pub fn plan(
    records: Vec<WindowRecord>,
    copies: &[Pending],
    reopen: bool,
    is_folder: impl Fn(&Path) -> bool,
) -> Vec<WindowRecord> {
    let copy_names: HashSet<&str> = copies.iter().map(|copy| copy.id.as_str()).collect();
    let mut named: HashSet<String> = HashSet::new();
    let mut windows = Vec::new();
    for mut record in records {
        let gone = record.project.as_deref().is_some_and(|project| !is_folder(project));
        retain_tabs(&mut record, |tab| match tab {
            TabRecord::Editor { recovery, .. } if copy_names.contains(recovery.as_str()) => {
                named.insert(recovery.clone())
            }
            _ => reopen && !gone,
        });
        if gone {
            record.project = None;
            record.group = None;
        }
        let editors = record.tabs.iter().any(|tab| matches!(tab, TabRecord::Editor { .. }));
        let copied = record
            .tabs
            .iter()
            .any(|tab| matches!(tab, TabRecord::Editor { recovery, .. } if copy_names.contains(recovery.as_str())));
        let keep = if reopen {
            record.project.is_some() || editors
        } else {
            copied
        };
        if keep {
            windows.push(record);
        }
    }
    for copy in copies.iter().filter(|copy| !named.contains(copy.id.as_str())) {
        let tab = TabRecord::Editor {
            path: copy.path.clone(),
            recovery: copy.id.as_str().to_string(),
        };
        let project = copy.project.clone().filter(|project| is_folder(project));
        match windows.iter_mut().find(|window| window.project == project) {
            Some(window) => window.tabs.push(tab),
            None => windows.push(WindowRecord {
                project,
                tabs: vec![tab],
                ..WindowRecord::default()
            }),
        }
    }
    windows
}

/// Keeps the tabs `keep` says yes to, in order, with the selection on the same tab or on none.
fn retain_tabs(record: &mut WindowRecord, mut keep: impl FnMut(&TabRecord) -> bool) {
    let selected = record.selected.take();
    let mut kept = Vec::with_capacity(record.tabs.len());
    for (index, tab) in std::mem::take(&mut record.tabs).into_iter().enumerate() {
        if keep(&tab) {
            if selected == Some(index) {
                record.selected = Some(kept.len());
            }
            kept.push(tab);
        }
    }
    record.tabs = kept;
}

/// The places among `windows` of the workspaces that come back at once: of each group the one that showed, else its
/// first.
pub fn fronts(windows: &[WindowRecord]) -> HashSet<usize> {
    let mut fronts: HashMap<usize, usize> = HashMap::new();
    for (index, window) in windows.iter().enumerate() {
        if let Some(group) = window.group {
            let first = *fronts.entry(group).or_insert(index);
            if window.shown && !windows[first].shown {
                fronts.insert(group, index);
            }
        }
    }
    fronts.into_values().collect()
}

/// The files and untitled documents a crash left copies of.
pub struct Copied {
    paths: HashSet<PathBuf>,
    names: HashSet<String>,
}

impl Copied {
    /// The documents of `copies`.
    pub fn of<'a>(copies: impl IntoIterator<Item = &'a Pending>) -> Copied {
        let mut copied = Copied {
            paths: HashSet::new(),
            names: HashSet::new(),
        };
        for copy in copies {
            copied.paths.extend(copy.path.clone());
            copied.names.insert(copy.id.as_str().to_owned());
        }
        copied
    }

    /// Whether the window tab `tab` shows one of them.
    pub fn holds(&self, tab: &ide_layout::WindowTab) -> bool {
        tab.documents().into_iter().any(|document| {
            document
                .read::<ide_layout::Editor>()
                .is_some_and(|editor| self.paths.contains(&editor.path))
                || document
                    .read::<ide_layout::Untitled>()
                    .is_some_and(|untitled| self.names.contains(&untitled.recovery))
        })
    }
}

#[cfg(test)]
mod tests {
    use ide_document::recovery::RecoveryId;

    use super::*;

    fn copy(name: &str, path: Option<&str>, project: Option<&str>) -> Pending {
        Pending {
            id: RecoveryId::parse(name).unwrap(),
            path: path.map(PathBuf::from),
            title: None,
            project: project.map(PathBuf::from),
            saved: std::time::UNIX_EPOCH,
        }
    }

    fn editor(path: Option<&str>, recovery: &str) -> TabRecord {
        TabRecord::Editor {
            path: path.map(PathBuf::from),
            recovery: recovery.into(),
        }
    }

    fn window(project: Option<&str>, tabs: Vec<TabRecord>, selected: Option<usize>) -> WindowRecord {
        WindowRecord {
            project: project.map(PathBuf::from),
            tabs,
            selected,
            ..WindowRecord::default()
        }
    }

    fn folders(path: &Path) -> bool {
        path.starts_with("/p")
    }

    #[test]
    fn the_last_run_comes_back_as_it_was_with_the_copies_in_their_tabs() {
        let records = vec![
            window(
                Some("/p/a"),
                vec![TabRecord::Welcome, editor(Some("/p/a/x.rs"), "a1"), editor(None, "b2")],
                Some(1),
            ),
            window(Some("/p/b"), vec![], None),
        ];
        let copies = [copy("b2", None, Some("/p/a"))];
        assert_eq!(plan(records.clone(), &copies, true, folders), records);
    }

    #[test]
    fn without_reopening_only_the_tabs_with_a_copy_come_back() {
        let records = vec![
            window(
                Some("/p/a"),
                vec![TabRecord::Welcome, editor(Some("/p/a/x.rs"), "a1"), editor(None, "b2")],
                Some(2),
            ),
            window(Some("/p/b"), vec![editor(Some("/p/b/y.rs"), "c3")], Some(0)),
        ];
        let copies = [copy("b2", None, Some("/p/a"))];
        assert_eq!(
            plan(records, &copies, false, folders),
            [window(Some("/p/a"), vec![editor(None, "b2")], Some(0))]
        );
    }

    #[test]
    fn a_copy_no_window_names_joins_its_folder_or_a_window_of_its_own() {
        let records = vec![window(Some("/p/a"), vec![TabRecord::Welcome], Some(0))];
        let copies = [
            copy("a1", Some("/p/a/x.rs"), Some("/p/a")),
            copy("b2", None, None),
            copy("c3", Some("/elsewhere/z.txt"), Some("/gone")),
        ];
        assert_eq!(
            plan(records, &copies, true, folders),
            [
                window(
                    Some("/p/a"),
                    vec![TabRecord::Welcome, editor(Some("/p/a/x.rs"), "a1")],
                    Some(0)
                ),
                window(
                    None,
                    vec![editor(None, "b2"), editor(Some("/elsewhere/z.txt"), "c3")],
                    None
                ),
            ]
        );
    }

    #[test]
    fn a_window_whose_folder_is_gone_keeps_only_its_copies_and_a_copy_comes_back_once() {
        let records = vec![
            window(
                Some("/gone"),
                vec![TabRecord::Welcome, editor(Some("/gone/x"), "a1")],
                Some(0),
            ),
            window(Some("/gone/too"), vec![editor(Some("/gone/too/y"), "b2")], Some(0)),
            window(Some("/p/a"), vec![editor(Some("/gone/x"), "a1")], Some(0)),
            window(None, vec![TabRecord::Welcome], Some(0)),
        ];
        let copies = [copy("a1", Some("/gone/x"), Some("/gone"))];
        assert_eq!(
            plan(records, &copies, true, folders),
            [
                window(None, vec![editor(Some("/gone/x"), "a1")], None),
                window(Some("/p/a"), vec![], None),
            ]
        );
    }

    #[test]
    fn a_workspace_whose_folder_is_gone_leaves_its_group() {
        let record = WindowRecord {
            project: Some(PathBuf::from("/gone")),
            tabs: vec![editor(Some("/gone/a.rs"), "c1")],
            group: Some(0),
            ..WindowRecord::default()
        };
        let copies = [copy("c1", Some("/gone/a.rs"), Some("/gone"))];
        let planned = plan(vec![record], &copies, true, folders);
        assert_eq!(planned.len(), 1);
        assert_eq!(planned[0].group, None);
    }

    fn member(group: Option<usize>, shown: bool) -> WindowRecord {
        WindowRecord {
            group,
            shown,
            ..WindowRecord::default()
        }
    }

    #[test]
    fn of_each_group_the_one_that_showed_comes_back_at_once_else_its_first() {
        let windows = [
            member(Some(0), false),
            member(None, false),
            member(Some(0), true),
            member(Some(1), false),
            member(Some(0), false),
            member(Some(1), false),
        ];
        let mut fronts: Vec<usize> = fronts(&windows).into_iter().collect();
        fronts.sort_unstable();
        assert_eq!(fronts, vec![2, 3]);
    }

    #[test]
    fn a_layouts_tab_is_known_by_the_copy_of_its_file_or_of_its_untitled_document() {
        let copied = Copied::of(&[copy("a1", Some("/p/a/x.rs"), None), copy("b2", None, None)]);
        let shows = |tab: Option<ide_layout::Tab>| ide_layout::WindowTab {
            root: ide_layout::Node::single(tab.unwrap()),
        };
        let file = |path: &str| shows(ide_layout::Tab::new(&ide_layout::Editor { path: path.into() }));
        let untitled = |name: &str| shows(ide_layout::Tab::new(&ide_layout::Untitled { recovery: name.into() }));
        assert!(copied.holds(&file("/p/a/x.rs")));
        assert!(!copied.holds(&file("/p/a/y.rs")));
        assert!(copied.holds(&untitled("b2")));
        assert!(!copied.holds(&untitled("c3")));
    }
}
