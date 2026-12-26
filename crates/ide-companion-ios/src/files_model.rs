//! What a workspace's folder opens and how a new file gets into it, without UIKit.

use std::collections::HashMap;

use ide_companion::{Action, Entry, Listing, Want, Workspace};
use splat_i18n::t;

use crate::fetched::Writing;

/// A folder of a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Folder {
    workspace: String,
    /// Its path in the project, `""` for the project's folder.
    path: String,
    /// New files may be created: the Mac trusts the folder and it is no remote workspace's copy.
    writable: bool,
}

/// What an entry opens.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Opens {
    Folder(Folder),
    /// A picture or document, drawn.
    Preview(Want),
    Text(Want),
}

impl Folder {
    /// The top folder of `workspace`.
    pub(crate) fn top(workspace: &Workspace) -> Folder {
        Folder {
            workspace: workspace.id.clone(),
            path: String::new(),
            writable: workspace.trusted && workspace.remote.is_none(),
        }
    }

    pub(crate) fn title(&self) -> &str {
        match self.path.rsplit('/').next() {
            None | Some("") => t("Dateien"),
            Some(name) => name,
        }
    }

    pub(crate) fn writable(&self) -> bool {
        self.writable
    }

    pub(crate) fn want(&self) -> Want {
        Want::Folder {
            workspace: self.workspace.clone(),
            path: self.path.clone(),
        }
    }

    fn below(&self, name: &str) -> String {
        if self.path.is_empty() {
            name.to_owned()
        } else {
            format!("{}/{name}", self.path)
        }
    }

    pub(crate) fn opens(&self, entry: &Entry) -> Opens {
        let (workspace, path) = (self.workspace.clone(), self.below(&entry.name));
        if entry.folder {
            Opens::Folder(Folder { path, ..self.clone() })
        } else if ide_companion::previewable(&entry.name) {
            Opens::Preview(Want::Preview { workspace, path })
        } else {
            Opens::Text(Want::File { workspace, path })
        }
    }

    /// The command that creates file `name` here with `text`, which ends with a line break.
    pub(crate) fn create(&self, name: &str, text: &str) -> Action {
        let end = if text.ends_with('\n') { "" } else { "\n" };
        Action::CreateFile {
            workspace: self.workspace.clone(),
            path: self.below(name),
            text: format!("{text}{end}"),
        }
    }
}

/// Why `listing` shows no entries.
pub(crate) fn nothing(listing: &Listing) -> Option<&str> {
    match &listing.reason {
        Some(reason) => Some(reason),
        None if listing.entries.is_empty() => Some(t("Leerer Ordner")),
        None => None,
    }
}

/// The entry of `listing` on the way to `path`, and what lies below it.
pub(crate) fn step<'a, 'p>(listing: &'a Listing, path: &'p str) -> Option<(&'a Entry, Option<&'p str>)> {
    let (first, rest) = (path.split_once('/')).map_or((path, None), |(first, rest)| (first, Some(rest)));
    let entry = listing.entries.iter().find(|entry| entry.name == first)?;
    Some((entry, rest))
}

/// The SF Symbol of file `name`.
pub(crate) fn symbol(name: &str) -> &'static str {
    if name.to_ascii_lowercase().ends_with(".md") {
        "doc.richtext"
    } else {
        "doc.text"
    }
}

/// The new file's name `typed` gives, none for an empty one or one that leaves the folder.
pub(crate) fn new_name(typed: &str) -> Option<&str> {
    let name = typed.trim();
    (!name.is_empty() && !name.contains('/')).then_some(name)
}

/// What the user wrote for new files the Mac did not create, by name, for the next try.
#[derive(Debug, Default)]
pub(crate) struct Refused(HashMap<String, String>);

impl Refused {
    /// What the sheet for new file `name` starts with.
    pub(crate) fn writing(&self, name: &str) -> Writing {
        Writing {
            start: self.0.get(name).cloned().unwrap_or_default(),
            file: Some(String::new()),
        }
    }

    /// The Mac answered whether it created `name` with `text`.
    pub(crate) fn answered(&mut self, name: String, text: String, created: bool) {
        if created {
            self.0.remove(&name);
        } else {
            self.0.insert(name, text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_companion::Source;

    fn folder(path: &str) -> Folder {
        Folder {
            workspace: "w".into(),
            path: path.into(),
            writable: true,
        }
    }

    fn entry(name: &str, folder: bool) -> Entry {
        Entry {
            name: name.into(),
            folder,
            size: None,
        }
    }

    #[test]
    fn an_entry_opens_as_what_it_is_below_its_folder() {
        let src = folder("src");
        assert_eq!((folder("").title(), folder("a/src").title()), (t("Dateien"), "src"));
        assert_eq!(src.opens(&entry("net", true)), Opens::Folder(folder("src/net")));
        let file = |name: &str| (src.opens(&entry(name, false)), format!("src/{name}"));
        assert!(matches!(file("a.rs"), (Opens::Text(Want::File { path, .. }), at) if path == at));
        assert!(matches!(file("a.png"), (Opens::Preview(Want::Preview { path, .. }), at) if path == at));
        let top = folder("").opens(&entry("a.rs", false));
        assert!(matches!(top, Opens::Text(Want::File { path, .. }) if path == "a.rs"));
        assert!(matches!(src.want(), Want::Folder { path, .. } if path == "src"));
        assert_ne!(symbol("README.MD"), symbol("a.rs"));
    }

    #[test]
    fn new_files_go_only_into_a_trusted_workspace_of_the_mac() {
        let of = |trusted: bool, remote: Option<String>| {
            Folder::top(&Workspace {
                trusted,
                remote,
                ..ide_companion::Demo.workspaces().remove(0)
            })
        };
        assert!(of(true, None).writable());
        assert!(!of(false, None).writable());
        assert!(!of(true, Some("server".into())).writable());
    }

    #[test]
    fn a_path_opens_folder_by_folder_as_far_as_it_exists() {
        let listing = Listing {
            entries: vec![entry("src", true), entry("a.rs", false)],
            ..Listing::default()
        };
        assert_eq!(
            step(&listing, "src/net/a.rs"),
            Some((&listing.entries[0], Some("net/a.rs")))
        );
        assert_eq!(step(&listing, "a.rs"), Some((&listing.entries[1], None)));
        assert_eq!(step(&listing, "gone/a.rs"), None);
        assert_eq!(nothing(&listing), None);
        assert_eq!(nothing(&Listing::default()), Some(t("Leerer Ordner")));
        let unread = Listing {
            reason: Some("gone".into()),
            ..listing
        };
        assert_eq!(nothing(&unread), Some("gone"));
    }

    #[test]
    fn a_new_file_stays_in_its_folder_and_ends_with_a_line_break() {
        assert_eq!(new_name(" a.md "), Some("a.md"));
        assert_eq!((new_name("  "), new_name("../a"), new_name("b/a")), (None, None, None));
        for text in ["a", "a\n"] {
            let action = folder("docs").create("a.md", text);
            assert!(matches!(action, Action::CreateFile { path, text, .. } if path == "docs/a.md" && text == "a\n"));
        }
    }

    #[test]
    fn a_text_the_mac_refused_is_there_again_under_its_name() {
        let mut refused = Refused::default();
        assert_eq!(refused.writing("a.md").start, "");
        refused.answered("a.md".into(), "long text".into(), false);
        assert_eq!(refused.writing("b.md").start, "");
        let again = refused.writing("a.md");
        assert_eq!(again.out(&again.start).as_deref(), Some("long text"));
        refused.answered("a.md".into(), "long text".into(), true);
        assert_eq!(refused.writing("a.md").start, "");
    }
}
