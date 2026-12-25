//! What an extension asks of its work folder. The service has no files, so each step goes to the app, which keeps the
//! folder's bounds (E551); every path is relative to the folder.

use serde::{Deserialize, Serialize};

/// One step in the work folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileCall {
    Stat {
        path: String,
        /// Whether a symbolic link at its end is followed.
        follow: bool,
    },
    List {
        path: String,
    },
    MakeFolder {
        path: String,
    },
    /// Looks for a file and makes or empties it as asked; nothing stays open.
    Open {
        path: String,
        create: bool,
        /// Only a new file will do.
        exclusive: bool,
        truncate: bool,
    },
    /// The answer's bytes travel beside it.
    Read {
        path: String,
        offset: u64,
        length: u32,
    },
    /// The bytes travel beside it.
    Write {
        path: String,
        /// Where; at the end if there is none.
        offset: Option<u64>,
    },
    SetSize {
        path: String,
        size: u64,
    },
    ReadLink {
        path: String,
    },
    RemoveFile {
        path: String,
    },
    RemoveFolder {
        path: String,
    },
    Rename {
        from: String,
        to: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileKind {
    File,
    Folder,
    Link,
    Other,
}

/// What is at a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stat {
    pub kind: FileKind,
    pub size: u64,
    /// Seconds since 1970 of the last change to its content.
    pub modified: u64,
    /// The file's number on its volume.
    pub number: u64,
}

/// An entry of a folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    pub name: String,
    pub kind: FileKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileAnswer {
    Done,
    Stat(Stat),
    Entries(Vec<Listed>),
    /// Where a link leads.
    Target(String),
}

/// Why a step failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileError {
    Missing,
    Exists,
    NotAFolder,
    IsAFolder,
    NotEmpty,
    /// The path leaves the work folder, or the system refuses it.
    Refused,
    Invalid,
    Full,
    /// The extension has written more than it may.
    TooMuch,
    Unsupported,
    Failed,
}
