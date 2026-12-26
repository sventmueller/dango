//! Where the app's tools lie in its tools folder: each in `<id>/<version>`, so that an update leaves the version a
//! running server uses alone; a tool built for the user's toolchain in `<id>/<version>@<toolchain>`, one for each.
//! Until the pinned version is there, an earlier one serves, also from where the app installed it before tools were
//! pinned (E555).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ide_process::tool::is_executable;
use ide_tools::{Origin, Tool};

/// Holds how many bytes an installation takes, inside it.
const SIZE_FILE: &str = ".size";

/// The start of the names of folders an installation works in.
const STAGING: &str = ".staging-";

/// How old a folder of an installation is that nothing works in any more.
const ABANDONED: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    /// `None` for one from before tools were pinned.
    pub version: Option<String>,
    /// How many bytes it takes; `None` where it shares its folder with other tools.
    pub size: Option<u64>,
}

/// The folder of the pinned version of `tool`, for the user's toolchain `variant` if it is built for one.
pub(crate) fn folder(tools: &Path, tool: Tool, variant: Option<&str>) -> PathBuf {
    let pin = tool.pin();
    let name = match variant {
        Some(variant) => format!("{}@{variant}", pin.version),
        None => pin.version.to_string(),
    };
    tools.join(pin.id).join(name)
}

/// The program `name` of `tool` in its installation `folder`; its main one without a name.
pub(crate) fn program_in(folder: &Path, tool: Tool, name: Option<&str>) -> Option<PathBuf> {
    let main = folder.join(tool.pin().program);
    let program = match name {
        Some(name) => main.with_file_name(name),
        None => main,
    };
    if tool != Tool::Jdtls {
        return ready(tool, &program).then_some(program);
    }
    // The launcher's file name carries a version of its own.
    entries(program.parent()?).into_iter().find_map(|entry| {
        let name = entry.file_name();
        let name = name.to_str()?;
        (name.starts_with("org.eclipse.equinox.launcher_") && name.ends_with(".jar")).then(|| entry.path())
    })
}

/// Whether `program` can be started, or handed to the runtime that runs it.
pub(crate) fn ready(tool: Tool, program: &Path) -> bool {
    match tool {
        Tool::Eslint | Tool::Jdtls => program.is_file(),
        _ => is_executable(program),
    }
}

/// The program `name` of the pinned version of `tool`, once it is installed.
pub(crate) fn pinned(tools: &Path, tool: Tool, variant: Option<&str>, name: Option<&str>) -> Option<PathBuf> {
    program_in(&folder(tools, tool, variant), tool, name)
}

/// The program `name` of `tool`: of the pinned version, else of the latest other one, else of one from before tools were
/// pinned.
pub(crate) fn program(tools: &Path, tool: Tool, variant: Option<&str>, name: Option<&str>) -> Option<PathBuf> {
    pinned(tools, tool, variant, name)
        .or_else(|| {
            let mut others: Vec<(SystemTime, PathBuf)> = versions(tools, tool)
                .into_iter()
                .filter(|(_, own, _)| own.as_deref() == variant)
                .filter_map(|(_, _, folder)| {
                    let at = known(fs::metadata(&folder).and_then(|meta| meta.modified()))?;
                    Some((at, program_in(&folder, tool, name)?))
                })
                .collect();
            others.sort();
            others.pop().map(|(_, program)| program)
        })
        .or_else(|| unpinned(tools, tool, name))
}

/// The main program of `tool` in the tools folder `tools`, whatever its version, for a tool that is built for no
/// toolchain.
pub fn installed_program(tools: &Path, tool: Tool) -> Option<PathBuf> {
    program(tools, tool, None, None)
}

/// The installations of `tool`: version, toolchain and folder.
fn versions(tools: &Path, tool: Tool) -> Vec<(String, Option<String>, PathBuf)> {
    entries(&tools.join(tool.pin().id))
        .into_iter()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let (version, variant) = match name.split_once('@') {
                Some((version, variant)) => (version.to_string(), Some(variant.to_string())),
                None => (name, None),
            };
            entry.path().is_dir().then(|| (version, variant, entry.path()))
        })
        .collect()
}

/// Where the app installed `tool` before tools were pinned: the program `name` and the folder that holds nothing else.
fn unpinned_place(tools: &Path, tool: Tool, name: Option<&str>) -> Option<(PathBuf, Option<PathBuf>)> {
    let pin = tool.pin();
    let main = Path::new(pin.program).file_name()?.to_str()?;
    let name = name.unwrap_or(main);
    match (tool, &pin.origin) {
        (Tool::Gopls | Tool::RustAnalyzer, _) => {
            let program = tools.join("bin").join(name);
            Some((program.clone(), Some(program)))
        }
        (Tool::Eslint, _) => {
            let own = tools.join("vscode-eslint");
            Some((own.join("release-3.0.34").join(pin.program), Some(own)))
        }
        (Tool::Copilot, _) => {
            let own = tools.join("copilot");
            if own.is_dir() {
                Some((own.join("node_modules/.bin").join(name), Some(own)))
            } else {
                Some((tools.join("node_modules/.bin").join(name), None))
            }
        }
        // These came with the pins.
        (Tool::Oxfmt | Tool::Oxlint | Tool::Prettier, _) => None,
        (_, Origin::Npm { .. }) => Some((tools.join("node_modules/.bin").join(name), None)),
        _ => None,
    }
}

fn unpinned(tools: &Path, tool: Tool, name: Option<&str>) -> Option<PathBuf> {
    unpinned_place(tools, tool, name)
        .map(|(program, _)| program)
        .filter(|program| ready(tool, program))
}

/// The installation of `tool` that `program` belongs to.
pub(crate) fn installation(tools: &Path, tool: Tool) -> Option<Installed> {
    let own = versions(tools, tool);
    let pinned = own.iter().find(|(version, ..)| version == tool.pin().version);
    if let Some((version, _, _)) = pinned.or(own.last()) {
        return Some(Installed {
            version: Some(version.clone()),
            size: Some(own.iter().map(|(_, _, folder)| size(folder)).sum()),
        });
    }
    let (program, own) = unpinned_place(tools, tool, None)?;
    ready(tool, &program).then(|| Installed {
        version: None,
        size: own.as_deref().map(walk),
    })
}

/// The bytes an installation takes, as it noted them when it was made.
fn size(folder: &Path) -> u64 {
    known(fs::read_to_string(folder.join(SIZE_FILE)))
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or_else(|| walk(folder))
}

/// Notes the bytes of the finished installation `folder` in it.
pub(crate) fn note_size(folder: &Path) -> std::io::Result<()> {
    fs::write(folder.join(SIZE_FILE), walk(folder).to_string())
}

/// Moves the finished installation `made` to its place `target`; another one that got there first stays.
pub(crate) fn activate(made: &Path, target: &Path, tool: Tool) -> std::io::Result<()> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    match fs::rename(made, target) {
        Err(error) if target.exists() => {
            if program_in(target, tool, None).is_some() {
                return Ok(());
            }
            ide_core::diag::report("replacing an incomplete installation", error);
            gone(target)?;
            fs::rename(made, target)
        }
        other => other,
    }
}

/// The bytes of the files at and below `path`, without following links.
fn walk(path: &Path) -> u64 {
    let Some(meta) = known(fs::symlink_metadata(path)) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    entries(path).iter().map(|entry| walk(&entry.path())).sum()
}

/// Removes every installation of `tool`, and of the tool only it needs; one from before tools were pinned only when it
/// shares its folder with nothing.
pub fn remove(tools: &Path, tool: Tool) -> std::io::Result<()> {
    if let Some(needed) = tool.pin().needs {
        remove(tools, needed)?;
    }
    gone(&tools.join(tool.pin().id))?;
    match unpinned_place(tools, tool, None) {
        Some((_, Some(own))) => gone(&own),
        Some((program, None)) if ready(tool, &program) => gone(&program),
        _ => Ok(()),
    }
}

/// Removes the file or folder at `path`, if there is one.
fn gone(path: &Path) -> std::io::Result<()> {
    let removed = match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) => Err(error),
    };
    match removed {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Removes what no server uses any more: versions the pinned one took the place of, what was installed before tools
/// were pinned once the pinned ones are there, and the folders of installations that never ended. Only before the first
/// server starts, as one may still run from an earlier version afterwards.
pub fn sweep(tools: &Path) {
    let mut shared_free = true;
    for tool in Tool::ALL {
        let versions = versions(tools, tool);
        let current = versions.iter().any(|(version, variant, _)| {
            version == tool.pin().version && pinned(tools, tool, variant.as_deref(), None).is_some()
        });
        if current {
            for (version, _, folder) in &versions {
                if version != tool.pin().version {
                    report(gone(folder));
                }
            }
        }
        match unpinned_place(tools, tool, None) {
            Some((_, Some(own))) if current => report(gone(&own)),
            Some((program, None)) if !current && ready(tool, &program) => shared_free = false,
            _ => {}
        }
    }
    if shared_free {
        for shared in ["node_modules", "package.json", "package-lock.json"] {
            report(gone(&tools.join(shared)));
        }
    }
    for entry in entries(tools) {
        let old = known(entry.metadata().and_then(|meta| meta.modified()))
            .is_some_and(|at| at.elapsed().is_ok_and(|age| age > ABANDONED));
        if old && entry.file_name().to_string_lossy().starts_with(STAGING) {
            report(gone(&entry.path()));
        }
    }
}

/// What is in `folder`, as far as the disk tells.
fn entries(folder: &Path) -> Vec<fs::DirEntry> {
    known(fs::read_dir(folder))
        .into_iter()
        .flatten()
        .filter_map(known)
        .collect()
}

/// What the disk said about a file or folder; `None` where there is none, and for a failure, which is reported.
fn known<T>(asked: std::io::Result<T>) -> Option<T> {
    match asked {
        Ok(found) => Some(found),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            ide_core::diag::report("looking through the tools folder", error);
            None
        }
    }
}

fn report(result: std::io::Result<()>) {
    if let Err(error) = result {
        ide_core::diag::report("tidying the tools folder", error);
    }
}

/// A folder an installation works in, on the disk of the tools folder so that the result moves into place at once;
/// removed when the installation ends, whichever way.
pub(crate) struct Staging(pub(crate) PathBuf);

impl Staging {
    pub(crate) fn new(tools: &Path, id: &str) -> std::io::Result<Staging> {
        fs::create_dir_all(tools)?;
        let process = std::process::id();
        let mut n = 0u32;
        loop {
            let path = tools.join(format!("{STAGING}{id}-{process}-{n}"));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Staging(path)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && n < 10_000 => n += 1,
                Err(error) => return Err(error),
            }
        }
    }

    /// A new empty folder `name` in it.
    pub(crate) fn dir(&self, name: &str) -> std::io::Result<PathBuf> {
        let path = self.0.join(name);
        fs::create_dir(&path)?;
        Ok(path)
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
pub(crate) mod tests;
