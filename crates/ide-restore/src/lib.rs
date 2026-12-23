//! What the restore keeps of the windows and reads back at start: their frames, their workspaces in the order of the
//! sidebar with the one that shows, each workspace's folder, name, tabs and panes, the windows dragged out of its tab
//! group, each terminal session's folder, title and last lines, and the agent, browser and editor tabs. An app whose
//! tabs live in a layout file per folder keeps only what each tab shows, by which the copies of unsaved text are found
//! again. [`store`] writes and reads it on disk through the app's [`store::Sealer`], which may seal it or not.

#![forbid(unsafe_code)]

#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub mod fuzzing;
pub mod plan;
pub mod store;

use std::path::PathBuf;

use ide_layout::panes::layout::Layout;
use serde::{Deserialize, Serialize};

/// The layout of the stored file; the one before workspaces is taken over, another one is not read.
pub const VERSION: u32 = 2;

/// What is stored of all windows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    /// The layout of the file, [`VERSION`] once read.
    pub version: u32,
    pub windows: Vec<SavedWindow>,
}

/// One window: where it was and its workspaces.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedWindow {
    /// Origin and size in screen points.
    pub frame: Option<[f64; 4]>,
    /// Its workspaces in the order of its sidebar.
    pub workspaces: Vec<SavedWorkspace>,
    /// The index of the workspace selected.
    #[serde(default)]
    pub selected: Option<usize>,
    /// Whether the user had hidden the sidebar.
    #[serde(default)]
    pub sidebar_hidden: bool,
    /// How wide the sidebar was, in points.
    #[serde(default)]
    pub sidebar_width: Option<f64>,
    /// Whether it was stored without its Terminal; before that, its first workspace in the settings' folder was what
    /// the Terminal now is.
    #[serde(default)]
    pub without_scratch: bool,
    /// Whether its workspaces were a group, also of one, where workspaces can be switched off.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub grouped: bool,
}

/// One workspace: its folder, the name the user gave it, and its tabs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedWorkspace {
    /// Its folder; empty for a workspace that has none.
    #[serde(default)]
    pub base: PathBuf,
    /// The name the user gave it.
    #[serde(default)]
    pub name: Option<String>,
    /// Its terminal tabs.
    #[serde(default)]
    pub layout: Layout<SavedSession>,
    /// Whether the user trusted it, where trust is kept per workspace rather than per folder on disk.
    #[serde(default)]
    pub trusted: bool,
    /// Its agent tabs, which resume their sessions (Tapa's E21).
    #[serde(default)]
    pub agents: Vec<SavedAgent>,
    /// Its browser tabs, which load their pages again once they first show (Tapa's E22).
    #[serde(default)]
    pub browsers: Vec<SavedBrowser>,
    /// Its editor tabs, which read their files again (Tapa's E22).
    #[serde(default)]
    pub files: Vec<SavedFile>,
    /// The file list and the Git panel in its sidebar entry, open or not, with their heights (Tapa's E22).
    #[serde(default)]
    pub panels: SavedPanels,
    /// The windows the user dragged out of its tab group, which come back beside it.
    #[serde(default)]
    pub separate: Vec<SavedGroup>,
    /// The machine of a remote workspace, whose `base` is its placeholder folder on this Mac (Tapa's E25).
    #[serde(default)]
    pub remote: Option<ide_remote::Target>,
    /// What each tab shows, in their order, where the folder's layout file keeps the tabs themselves.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub documents: Vec<SavedDocument>,
    /// The place among `documents` of the tab in front.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<usize>,
}

impl SavedWorkspace {
    /// A workspace in `base` without tabs, name or anything else kept.
    pub fn new(base: PathBuf) -> SavedWorkspace {
        SavedWorkspace {
            base,
            name: None,
            layout: Layout::default(),
            trusted: false,
            agents: Vec::new(),
            browsers: Vec::new(),
            files: Vec::new(),
            panels: SavedPanels::default(),
            separate: Vec::new(),
            remote: None,
            documents: Vec::new(),
            document: None,
        }
    }
}

/// What a tab shows whose place a folder's layout file keeps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SavedDocument {
    /// The page of a workspace without another tab.
    Welcome,
    /// An editor: its file, if it has one, and the name of its copy against a crash, which exists while its text is
    /// unsaved.
    Editor {
        path: Option<PathBuf>,
        /// The name of its copy of unsaved text.
        recovery: String,
    },
}

/// A tab group of a workspace's windows apart from its main one: the places of its tabs among the workspace's tabs
/// stored, terminals and agents together, and its frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedGroup {
    /// The places of its tabs among the workspace's tabs stored.
    pub tabs: Vec<usize>,
    /// Origin and size in screen points.
    pub frame: [f64; 4],
}

/// An agent tab: where it stood among the workspace's tabs and the agent's id of its session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedAgent {
    /// Its place among the workspace's tabs.
    pub at: usize,
    /// The agent's id of its session.
    pub session: String,
    /// Whether it was the tab in front.
    #[serde(default)]
    pub selected: bool,
}

/// A browser tab: where it stood among the workspace's tabs and the address of its page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedBrowser {
    /// Its place among the workspace's tabs.
    pub at: usize,
    pub url: String,
    /// Whether it was the tab in front.
    #[serde(default)]
    pub selected: bool,
}

/// An editor tab: where it stood among the workspace's tabs and its file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedFile {
    /// Its place among the workspace's tabs.
    pub at: usize,
    pub path: PathBuf,
    /// Whether it was the tab in front.
    #[serde(default)]
    pub selected: bool,
}

/// A window as the layout before workspaces stored it: its tabs only.
#[derive(Debug, Deserialize)]
struct SavedWindowV1 {
    frame: Option<[f64; 4]>,
    layout: Layout<SavedSession>,
}

impl SavedWindowV1 {
    /// The window with its tabs in one workspace, whose folder is that of the active pane of the first tab.
    fn migrated(self) -> SavedWindow {
        let base = self
            .layout
            .tabs
            .first()
            .and_then(|tab| {
                let sessions: Vec<&SavedSession> =
                    tab.root.panes().into_iter().flat_map(|pane| &pane.documents).collect();
                sessions
                    .iter()
                    .find(|session| session.focused)
                    .or(sessions.first())
                    .map(|session| session.folder.clone())
            })
            .unwrap_or_else(ide_core::home);
        SavedWindow {
            frame: self.frame,
            workspaces: vec![SavedWorkspace {
                layout: self.layout,
                ..SavedWorkspace::new(base)
            }],
            selected: Some(0),
            sidebar_hidden: false,
            sidebar_width: None,
            without_scratch: false,
            grouped: false,
        }
    }
}

/// One session of a pane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedSession {
    /// Its working folder.
    pub folder: PathBuf,
    #[serde(default)]
    pub title: Option<String>,
    /// Whether its pane was the active one of its tab.
    #[serde(default)]
    pub focused: bool,
    /// The last rows of its history and screen, oldest first.
    #[serde(default)]
    pub rows: Vec<String>,
    /// Whether its input field was on (Tapa's F209); none from before that was stored, which follows the settings.
    #[serde(default)]
    pub field: Option<bool>,
}

/// One panel of a workspace's sidebar entry: whether it shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedPanel {
    #[serde(default)]
    pub open: bool,
}

/// The file list and the Git panel of a workspace's sidebar entry.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedPanels {
    #[serde(default)]
    pub files: SavedPanel,
    #[serde(default)]
    pub git: SavedPanel,
}

/// The state in `plain`, the unsealed file; the layout before workspaces is taken over, another one is an error.
pub fn read(plain: &[u8]) -> Result<Saved, String> {
    #[derive(Deserialize)]
    struct Version {
        version: u32,
    }
    #[derive(Deserialize)]
    struct SavedV1 {
        windows: Vec<SavedWindowV1>,
    }
    let Version { version } = serde_json::from_slice(plain).map_err(|error| error.to_string())?;
    match version {
        VERSION => serde_json::from_slice(plain).map_err(|error| error.to_string()),
        1 => {
            let old: SavedV1 = serde_json::from_slice(plain).map_err(|error| error.to_string())?;
            Ok(Saved {
                version: VERSION,
                windows: old.windows.into_iter().map(SavedWindowV1::migrated).collect(),
            })
        }
        _ => Err(format!("stored by a layout {version} this build does not read")),
    }
}

#[cfg(test)]
mod tests {
    use ide_layout::panes::layout::{Node, Pane, WindowTab};

    use super::*;

    fn session(folder: &str, rows: &[&str]) -> SavedSession {
        SavedSession {
            folder: folder.into(),
            title: Some("✳ agent".into()),
            focused: false,
            rows: rows.iter().map(|row| (*row).to_string()).collect(),
            field: Some(true),
        }
    }

    fn split_tab() -> WindowTab<SavedSession> {
        WindowTab {
            root: Node::Split {
                side_by_side: true,
                children: vec![
                    Node::Pane(Pane {
                        documents: vec![session("/tmp", &["$ ls", "a b"])],
                        selected: 0,
                    }),
                    Node::Pane(Pane {
                        documents: vec![SavedSession {
                            focused: true,
                            ..session("/", &[])
                        }],
                        selected: 0,
                    }),
                ],
                shares: vec![0.3, 0.7],
            },
        }
    }

    #[test]
    fn workspaces_with_their_tabs_survive_the_round_trip_through_the_seal() {
        let saved = Saved {
            version: VERSION,
            windows: vec![SavedWindow {
                frame: Some([10.0, 20.0, 800.0, 600.0]),
                workspaces: vec![
                    SavedWorkspace {
                        base: "/tmp".into(),
                        name: Some("Scratch".into()),
                        layout: Layout {
                            tabs: vec![split_tab(), split_tab()],
                            selected: Some(1),
                        },
                        trusted: true,
                        agents: vec![SavedAgent {
                            at: 1,
                            session: "4f1c".into(),
                            selected: false,
                        }],
                        browsers: vec![SavedBrowser {
                            at: 3,
                            url: "http://localhost:5173/".into(),
                            selected: false,
                        }],
                        files: vec![SavedFile {
                            at: 4,
                            path: "/tmp/notes.md".into(),
                            selected: true,
                        }],
                        panels: SavedPanels {
                            files: SavedPanel { open: true },
                            git: SavedPanel::default(),
                        },
                        separate: vec![SavedGroup {
                            tabs: vec![2],
                            frame: [900.0, 20.0, 700.0, 500.0],
                        }],
                        remote: Some(ide_remote::Target {
                            host: "box".into(),
                            port: Some(2222),
                            user: Some("sven".into()),
                            folder: "app".into(),
                        }),
                        documents: Vec::new(),
                        document: None,
                    },
                    SavedWorkspace {
                        layout: Layout {
                            tabs: vec![split_tab()],
                            selected: Some(0),
                        },
                        ..SavedWorkspace::new("/".into())
                    },
                    SavedWorkspace {
                        name: Some("Kunde".into()),
                        documents: vec![
                            SavedDocument::Welcome,
                            SavedDocument::Editor {
                                path: None,
                                recovery: "a1".into(),
                            },
                        ],
                        document: Some(1),
                        ..SavedWorkspace::new(PathBuf::new())
                    },
                ],
                selected: Some(1),
                sidebar_hidden: true,
                sidebar_width: Some(260.0),
                without_scratch: true,
                grouped: false,
            }],
        };
        let sealer = store::tests::Flipped;
        let plain = serde_json::to_vec(&saved).unwrap();
        let sealed = store::Sealer::seal(&sealer, &plain).unwrap();
        assert_ne!(sealed, plain);
        let back = read(&store::Sealer::open(&sealer, &sealed).unwrap()).unwrap();
        assert_eq!(back, saved);
    }

    #[test]
    fn a_window_stored_before_workspaces_comes_back_as_one_workspace() {
        let old = serde_json::json!({
            "version": 1,
            "windows": [{
                "frame": [10.0, 20.0, 800.0, 600.0],
                "layout": { "tabs": [split_tab(), split_tab()], "selected": 1 },
            }],
        });
        let back = read(&serde_json::to_vec(&old).unwrap()).unwrap();
        let [window] = &back.windows[..] else {
            panic!("{back:?}")
        };
        let [workspace] = &window.workspaces[..] else {
            panic!("{window:?}")
        };
        assert_eq!(workspace.base, PathBuf::from("/"), "the active pane's folder");
        assert_eq!(workspace.layout.tabs.len(), 2);
        assert_eq!(workspace.layout.selected, Some(1));
        assert_eq!(window.selected, Some(0));
        assert!(!workspace.trusted, "a workspace is not trusted until the user says so");
        assert!(workspace.agents.is_empty());
    }

    #[test]
    fn a_frame_reads_back_the_same_once_stored_again() {
        let wide = "92222222222222222222222222222222222222222222222222222222222222222222222222222222222222222222222222222222200.0";
        let text = format!(r#"{{"version":2,"windows":[{{"frame":[{wide},20.0,800.0,600.0],"workspaces":[]}}]}}"#);
        let saved = read(text.as_bytes()).unwrap();
        assert_eq!(read(&serde_json::to_vec(&saved).unwrap()).unwrap(), saved);
    }

    #[test]
    fn a_window_stored_before_native_tabs_still_opens() {
        let old = serde_json::json!({
            "version": 2,
            "windows": [{
                "frame": [10.0, 20.0, 800.0, 600.0],
                "workspaces": [{
                    "base": "/tmp",
                    "layout": { "tabs": [split_tab()], "selected": 0 },
                }],
                "selected": 0,
                "sidebar_hidden": true,
            }],
        });
        let back = read(&serde_json::to_vec(&old).unwrap()).unwrap();
        let [window] = &back.windows[..] else {
            panic!("{back:?}")
        };
        assert!(window.sidebar_hidden);
        assert_eq!(window.sidebar_width, None, "the sidebar opens as wide as a new one");
        assert!(
            window.workspaces[0].separate.is_empty(),
            "every tab back in its workspace's group"
        );
    }

    #[test]
    fn a_window_with_only_its_terminal_keeps_its_frame_and_sidebar() {
        let saved = Saved {
            version: VERSION,
            windows: vec![SavedWindow {
                frame: Some([40.0, 60.0, 1200.0, 800.0]),
                workspaces: Vec::new(),
                selected: None,
                sidebar_hidden: true,
                sidebar_width: Some(300.0),
                without_scratch: true,
                grouped: false,
            }],
        };
        let back = read(&serde_json::to_vec(&saved).unwrap()).unwrap();
        assert_eq!(back, saved);
    }

    #[test]
    fn a_session_stored_before_its_field_was_follows_the_settings() {
        let old = serde_json::json!({ "folder": "/tmp", "rows": ["$ ls"] });
        let session: SavedSession = serde_json::from_value(old).unwrap();
        assert_eq!(session.field, None);
        let off = SavedSession {
            field: Some(false),
            ..session
        };
        let back: SavedSession = serde_json::from_slice(&serde_json::to_vec(&off).unwrap()).unwrap();
        assert_eq!(back.field, Some(false));
    }

    #[test]
    fn a_workspace_kept_by_its_documents_needs_no_terminal_layout() {
        let stored = serde_json::json!({
            "version": 2,
            "windows": [{
                "frame": null,
                "workspaces": [{
                    "base": "/src/a",
                    "documents": [{ "kind": "welcome" }, { "kind": "editor", "path": "/src/a/x.rs", "recovery": "r" }],
                    "document": 1,
                }],
            }],
        });
        let back = read(&serde_json::to_vec(&stored).unwrap()).unwrap();
        let workspace = &back.windows[0].workspaces[0];
        assert!(workspace.layout.tabs.is_empty());
        assert_eq!(workspace.documents.len(), 2);
        assert_eq!(workspace.document, Some(1));
        let written = serde_json::to_value(SavedWorkspace::new("/b".into())).unwrap();
        assert!(
            written.get("documents").is_none(),
            "nothing written for a workspace without them"
        );
    }

    #[test]
    fn another_layout_is_not_read() {
        let plain = br#"{"version":99,"windows":[]}"#;
        assert!(read(plain).is_err());
    }
}
