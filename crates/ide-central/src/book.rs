//! What the server keeps of its central workspace: its id, whether it is on, which projects it sees, and when
//! it keeps quiet.

use std::path::{Path, PathBuf};

use ide_core::atomic_write;
use serde::{Deserialize, Serialize};

use crate::carry::Settings;
use crate::wire::{QuietHours, VisibleProjects};

/// The folders of a home folder that hold keys or sign-ins and never count as a project.
const CREDENTIALS: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".aws",
    ".azure",
    ".kube",
    ".docker",
    ".password-store",
    ".config/gcloud",
    ".config/gh",
    ".config/op",
    ".local/share/keyrings",
    "library/keychains",
];

/// Whether `folder`, resolved, is one that holds credentials or lies in one, wherever the home folder is.
pub fn holds_credentials(folder: &Path) -> bool {
    let lower = folder.to_string_lossy().to_lowercase();
    let parts: Vec<&str> = lower.split('/').filter(|part| !part.is_empty()).collect();
    CREDENTIALS.iter().any(|named| {
        let named: Vec<&str> = named.split('/').collect();
        parts.windows(named.len()).any(|held| held == named)
    })
}

/// Those folders below `home`, for a session that must not see them wherever it may read.
pub fn credential_folders(home: &Path) -> impl Iterator<Item = PathBuf> {
    CREDENTIALS.iter().map(move |named| home.join(named))
}

/// A project the user named, by its folder as well: one taken off the server's list and put on it again has a new id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Named {
    workspace: String,
    folder: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    /// The id of the workspace.
    central: String,
    on: bool,
    /// Whether every project is visible but for those named, or only those.
    all: bool,
    named: Vec<Named>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    quiet: Option<QuietHours>,
}

/// What the server keeps of its central workspace, in a file and a copy of it.
pub struct Book {
    file: PathBuf,
    kept: Kept,
}

impl Book {
    /// What `file` keeps, or a new one under the id `new` that sees every project. An error where there was one that
    /// cannot be read any more, as a new one would show projects the user took out.
    pub fn open(file: PathBuf, new: impl FnOnce() -> String) -> std::io::Result<Book> {
        let copy = copy_of(&file);
        let kept = match atomic_write::read_json(&file) {
            Ok(Some(kept)) => Some(kept),
            Ok(None) => atomic_write::read_json(&copy)?,
            Err(error) => Some(atomic_write::read_json(&copy).ok().flatten().ok_or(error)?),
        };
        let book = Book {
            file,
            kept: kept.unwrap_or_else(|| Kept {
                central: new(),
                on: true,
                all: true,
                named: Vec::new(),
                quiet: None,
            }),
        };
        book.write(&book.kept)?;
        Ok(book)
    }

    pub fn central(&self) -> &str {
        &self.kept.central
    }

    pub fn is_on(&self) -> bool {
        self.kept.on
    }

    pub fn switch(&mut self, on: bool) -> std::io::Result<()> {
        self.change(|kept| kept.on = on)
    }

    /// When the server keeps its notices back.
    pub fn quiet(&self) -> Option<QuietHours> {
        self.kept.quiet
    }

    pub fn keep_quiet(&mut self, hours: Option<QuietHours>) -> std::io::Result<()> {
        self.change(|kept| kept.quiet = hours)
    }

    /// Whether it sees the project `workspace` in `folder`.
    pub fn sees(&self, workspace: &str, folder: &Path) -> bool {
        let is_named = (self.kept.named.iter()).any(|named| named.workspace == workspace || named.folder == folder);
        is_named != self.kept.all && !holds_credentials(folder)
    }

    /// Which of `projects`, each an id with its folder, the user chose, by the ids they have now.
    pub fn visible(&self, projects: &[(String, PathBuf)]) -> VisibleProjects {
        let is_named = |(workspace, folder): &&(String, PathBuf)| {
            (self.kept.named.iter()).any(|named| named.workspace == *workspace || named.folder == *folder)
        };
        let named = projects.iter().filter(is_named).map(|(id, _)| id.clone()).collect();
        if self.kept.all {
            VisibleProjects::All { except: named }
        } else {
            VisibleProjects::Only { projects: named }
        }
    }

    /// Takes the user's choice among `projects`. One that was named earlier and is on no list now stays named where the
    /// sort of choice does, as it may come back.
    pub fn choose(&mut self, choice: VisibleProjects, projects: &[(String, PathBuf)]) -> std::io::Result<()> {
        let (all, ids) = match choice {
            VisibleProjects::All { except } => (true, except),
            VisibleProjects::Only { projects } => (false, projects),
        };
        self.change(|kept| {
            let is_listed =
                |named: &Named| (projects.iter()).any(|(id, folder)| *id == named.workspace || *folder == named.folder);
            let same = kept.all == all;
            kept.named.retain(|named| same && !is_listed(named));
            let chosen = projects.iter().filter(|(id, _)| ids.contains(id));
            kept.named.extend(chosen.map(|(workspace, folder)| Named {
                workspace: workspace.clone(),
                folder: folder.clone(),
            }));
            kept.all = all;
        })
    }

    /// Takes over the `settings` of the central workspace that moved here, which sees none but those of `projects` the
    /// user chose for it, by their `ids`.
    pub fn move_in(
        &mut self,
        settings: &Settings,
        ids: &[String],
        projects: &[(String, PathBuf)],
    ) -> std::io::Result<()> {
        let chosen = projects.iter().filter(|(id, _)| ids.contains(id));
        let named = chosen.map(|(workspace, folder)| Named {
            workspace: workspace.clone(),
            folder: folder.clone(),
        });
        let next = Kept {
            central: settings.central.clone(),
            on: settings.on,
            all: false,
            named: named.collect(),
            quiet: settings.quiet,
        };
        self.change(|kept| *kept = next)
    }

    /// Begins anew under the id `central`, which sees no project until the user chose some.
    pub fn begin_anew(&mut self, central: String) -> std::io::Result<()> {
        let settings = Settings {
            central,
            on: true,
            quiet: self.kept.quiet,
        };
        self.move_in(&settings, &[], &[])
    }

    /// Changes what is kept once that is saved.
    fn change(&mut self, change: impl FnOnce(&mut Kept)) -> std::io::Result<()> {
        let mut kept = self.kept.clone();
        change(&mut kept);
        if kept != self.kept {
            self.write(&kept)?;
            self.kept = kept;
        }
        Ok(())
    }

    fn write(&self, kept: &Kept) -> std::io::Result<()> {
        atomic_write::write_json(&self.file, kept)?;
        if let Err(error) = atomic_write::write_json(&copy_of(&self.file), kept) {
            ide_core::diag::report("copying what is kept of the central workspace", error);
        }
        Ok(())
    }
}

fn copy_of(file: &Path) -> PathBuf {
    file.with_extension("json.bak")
}

#[cfg(test)]
mod tests;
