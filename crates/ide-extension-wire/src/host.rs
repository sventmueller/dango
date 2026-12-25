//! What an extension asks of the app. Everything here runs in the app, which checks it against the user's rights.

use serde::{Deserialize, Serialize};

use crate::files::{FileAnswer, FileCall, FileError};

/// How a downloaded file is packed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Archive {
    Gzip,
    TarGzip,
    Zip,
    Plain,
}

/// The file settings are asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsPlace {
    pub worktree: u64,
    pub path: String,
}

/// How far the installation of a server got, as its extension says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    None,
    Checking,
    Downloading,
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HttpMethod {
    Get,
    Head,
    Post,
    Put,
    Delete,
    Options,
    Patch,
}

/// How many redirects a request follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Redirects {
    None,
    UpTo(u32),
    All,
}

/// A program to start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Command {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostCall {
    Settings {
        category: String,
        key: Option<String>,
        place: Option<SettingsPlace>,
    },
    Download {
        url: String,
        /// Relative to the work folder.
        path: String,
        archive: Archive,
    },
    MakeExecutable {
        path: String,
    },
    Status {
        server: String,
        status: Status,
    },
    LatestRelease {
        repository: String,
        require_assets: bool,
        pre_release: bool,
    },
    ReleaseByTag {
        repository: String,
        tag: String,
    },
    /// The body travels beside it.
    Fetch {
        method: HttpMethod,
        url: String,
        headers: Vec<(String, String)>,
        redirects: Redirects,
    },
    Node,
    NpmLatest {
        package: String,
    },
    NpmInstalled {
        package: String,
    },
    NpmInstall {
        package: String,
        version: String,
    },
    Run(Command),
    /// A file of the worktree the running call is for.
    ReadProject {
        path: String,
    },
    Which {
        name: String,
    },
    Environment,
    File(FileCall),
}

/// A release on GitHub.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    /// Its tag.
    pub version: String,
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub url: String,
}

/// The app's answer to a [`HostCall`]. A failure is a text the extension usually hands on as its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostAnswer {
    Done,
    Text(String),
    Maybe(Option<String>),
    /// What was read; the bytes travel beside it.
    Bytes,
    Release(Release),
    Environment(Vec<(String, String)>),
    /// Standard output and then standard error travel beside it.
    Ran {
        /// None if a signal ended it.
        status: Option<i32>,
        output: u32,
    },
    /// The body travels beside it.
    Response {
        headers: Vec<(String, String)>,
    },
    File(Result<FileAnswer, FileError>),
    Failed(String),
}
