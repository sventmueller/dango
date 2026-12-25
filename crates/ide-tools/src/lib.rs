//! The language servers, checkers and formatters the app installs, each pinned to a version with its origin, its
//! checksums and its dependencies (E555), so that they may be installed without asking (E545). A new version is a
//! change of this crate, made as its README says; `cargo xtask tools` tells which pins have newer releases (R201).
//!
//! ```
//! use ide_tools::{Origin, Tool};
//!
//! let taplo = Tool::Taplo.pin();
//! assert_eq!(taplo.id, "taplo");
//! assert!(matches!(taplo.origin, Origin::Archive { .. }));
//! assert_eq!(Tool::by_id("taplo"), Some(Tool::Taplo));
//! ```

#![forbid(unsafe_code)]

mod pins;

/// A tool the app installs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Tool {
    Basedpyright,
    BashLanguageServer,
    Copilot,
    CsharpLs,
    Emmet,
    /// The ESLint server of VS Code (E132).
    Eslint,
    Gopls,
    Intelephense,
    /// The Java runtime of jdtls, which nothing else sees.
    Jdk,
    Jdtls,
    LuaLanguageServer,
    Marksman,
    Oxfmt,
    Oxlint,
    Prettier,
    Ruff,
    RubyLsp,
    RustAnalyzer,
    ShellCheck,
    Shfmt,
    Taplo,
    /// The CSS, HTML and JSON servers taken from VS Code.
    VscodeServers,
    Vtsls,
    YamlLanguageServer,
}

/// What is installed for a tool, where it comes from and how it is checked.
#[derive(Debug)]
pub struct Pin {
    /// Its folder in the tools folder.
    pub id: &'static str,
    /// Its name as users read it.
    pub name: &'static str,
    pub version: &'static str,
    /// The program in the installed folder that is run.
    pub program: &'static str,
    /// The arguments that make the program print its version and end; empty where it only has to be there.
    pub probe: &'static [&'static str],
    pub origin: Origin,
    pub upstream: Upstream,
    /// Another tool it runs with, installed first.
    pub needs: Option<Tool>,
    /// What the user has to have for it, as the app does not install it.
    pub toolchain: Option<Toolchain>,
    /// The license the user has to accept before it is installed (E556).
    pub license: Option<License>,
}

/// How a tool gets onto this Mac.
#[derive(Debug)]
pub enum Origin {
    /// Files of a release, checked against their SHA-256.
    Archive { files: &'static [File], pack: Pack },
    /// Packages from npm as a lock file fixes them with their hashes, installed without their scripts.
    Npm {
        package: &'static str,
        manifest: &'static str,
        lock: &'static str,
        /// The first major version of node that runs it without its optional packages, which are then left out.
        without_optional_from: Option<u32>,
    },
    /// The source of a release, checked against its SHA-256, whose own lock files fix its packages, compiled here since
    /// the project publishes no built server.
    Source(File),
    /// A Go module with the hashes of every module it is built from.
    Go {
        module: &'static str,
        sums: &'static [(&'static str, &'static str, &'static str)],
    },
    /// Gems from rubygems.org, dependencies first and the tool last, installed once for each Ruby.
    Gems(&'static [Gem]),
    /// A .NET tool from nuget.org, which carries its dependencies.
    Nuget {
        package: &'static str,
        sha256: &'static str,
    },
}

/// A file of a release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct File {
    /// The processor it is for, as Rust names it; `None` when it runs on both.
    pub arch: Option<&'static str>,
    pub url: &'static str,
    /// In lowercase hex.
    pub sha256: &'static str,
    /// The one folder everything in the archive lies in, which is left out.
    pub top: Option<&'static str>,
}

/// How a release's file holds the tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pack {
    /// It is the program itself.
    Program,
    /// It is the program, compressed.
    Gzip,
    TarGz,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gem {
    pub name: &'static str,
    pub version: &'static str,
    pub sha256: &'static str,
}

impl Gem {
    /// The name of its file, such as `rbs-4.4.0.gem`.
    pub fn file(&self) -> String {
        format!("{}-{}.gem", self.name, self.version)
    }

    pub fn url(&self) -> String {
        format!("https://rubygems.org/downloads/{}", self.file())
    }
}

/// Where a tool's project announces its releases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Upstream {
    /// The latest release of a repository on GitHub, whose tag is the version after `prefix`.
    GitHub {
        repository: &'static str,
        prefix: &'static str,
    },
    /// The newest version of the origin's npm package, Go module, gem or .NET tool.
    Registry,
    /// The milestones of jdtls.
    Eclipse,
}

/// A toolchain the user installs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Toolchain {
    /// Its program, such as `ruby`.
    pub program: &'static str,
    /// The oldest version that runs the tool, major and minor.
    pub at_least: (u32, u32),
    /// The command that installs it.
    pub hint: &'static str,
}

/// A license that counts as accepted with the installation, so the user reads it before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct License {
    pub text: &'static str,
    pub url: &'static str,
    /// Grows when the text changes, after which the user is asked again.
    pub revision: u32,
}

impl Tool {
    /// Every tool.
    pub const ALL: [Tool; 24] = [
        Tool::Basedpyright,
        Tool::BashLanguageServer,
        Tool::Copilot,
        Tool::CsharpLs,
        Tool::Emmet,
        Tool::Eslint,
        Tool::Gopls,
        Tool::Intelephense,
        Tool::Jdk,
        Tool::Jdtls,
        Tool::LuaLanguageServer,
        Tool::Marksman,
        Tool::Oxfmt,
        Tool::Oxlint,
        Tool::Prettier,
        Tool::Ruff,
        Tool::RubyLsp,
        Tool::RustAnalyzer,
        Tool::ShellCheck,
        Tool::Shfmt,
        Tool::Taplo,
        Tool::VscodeServers,
        Tool::Vtsls,
        Tool::YamlLanguageServer,
    ];

    /// The tool whose folder is `id`.
    pub fn by_id(id: &str) -> Option<Tool> {
        Tool::ALL.into_iter().find(|tool| tool.pin().id == id)
    }

    /// Whether node runs it.
    pub fn runs_on_node(self) -> bool {
        matches!(self.pin().origin, Origin::Npm { .. } | Origin::Source(_))
    }

    /// The consent that lets it be installed, as the settings remember it: its folder with the revision of its license;
    /// `None` when nobody has to agree.
    pub fn consent(self) -> Option<String> {
        let pin = self.pin();
        pin.license.map(|license| format!("{}@{}", pin.id, license.revision))
    }
}

impl Origin {
    /// The file for the processor `arch`, as Rust names it.
    pub fn file(&self, arch: &str) -> Option<&'static File> {
        match self {
            Origin::Archive { files, .. } => files.iter().find(|file| file.arch.is_none_or(|own| own == arch)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
