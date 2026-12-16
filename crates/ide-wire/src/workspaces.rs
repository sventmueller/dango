//! The workspaces a server owns, as its clients read and change them (docs/phase-25.md, E378–E380).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The first protocol that knows the calls of this module and [`crate::Event::WorkspacesChanged`].
pub const WORKSPACES_PROTOCOL: u32 = 2;

/// One workspace as its server keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceEntry {
    /// Given by the server when the workspace was made, never reused; the key across machines is the server's
    /// instance with this id, never the folder.
    pub id: String,
    /// The folder on the server's machine, resolved on disk when the workspace was made.
    pub folder: PathBuf,
    pub name: String,
    /// The folder as the user reads it, with `~` for the home folder.
    pub shown: String,
    pub trusted: bool,
    /// The trust was given on the iPhone, which the Mac shows (docs/phase-25.md, R141).
    #[serde(default)]
    pub trusted_on_phone: bool,
}

/// The workspaces of a server in the user's order, at the revision that rises with every change of the list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceList {
    pub revision: u64,
    pub workspaces: Vec<WorkspaceEntry>,
}

/// What [`crate::Call::CreateWorkspace`] makes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewWorkspace {
    /// A relative folder lies below the server's home folder.
    pub folder: PathBuf,
    /// The folder's name when `None`.
    #[serde(default)]
    pub name: Option<String>,
    /// Makes the folder first, inside a folder that exists; an existing one is taken as it is.
    #[serde(default)]
    pub make_folder: bool,
    /// Trusts the folder at once (E22), as the client asked the user before.
    #[serde(default)]
    pub trust: bool,
}

/// The folders inside one folder of the server's machine, for picking a workspace's folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderList {
    pub folder: PathBuf,
    /// The folder as the user reads it, with `~` for the home folder.
    pub shown: String,
    /// The folder above, while it is still inside the home folder.
    pub parent: Option<PathBuf>,
    /// The names of the folders inside, sorted, without hidden ones.
    pub folders: Vec<String>,
}
