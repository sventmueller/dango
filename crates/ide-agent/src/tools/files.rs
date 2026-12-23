//! Reading, editing and writing files; every change comes back as hunks for the card's diff.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{Read, Write};
#[cfg(target_vendor = "apple")]
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_thread::{Hunk, ToolOutput};
use rustix::fs::{Mode, OFlags};
use rustix::io::Errno;
use serde_json::Value;
use similar::{ChangeTag, TextDiff};

use super::replace::{self, Miss};
use super::{Context, Outcome, Reads, number, required};
use crate::notes::ToolNote;
use crate::workspace::Workspace;

/// Lines read when the call names no limit.
const DEFAULT_LINES: u64 = 2000;
/// Characters of one line that are shown.
const LINE_WIDTH: usize = 2000;
/// Files larger than this are not read whole.
const MAX_FILE: u64 = 20 * 1024 * 1024;
/// How long a card's diff may take before Myers' algorithm settles for a coarser one, as large rewrites cost quadratic
/// time.
const DIFF_TIME: Duration = Duration::from_millis(200);

/// The failure of a file operation on `shown`, in the system's words.
fn io(shown: &str) -> impl FnOnce(std::io::Error) -> ToolNote + '_ {
    move |error| ToolNote::Io {
        path: shown.to_string(),
        detail: error.to_string(),
    }
}

/// The bytes of `file`, also of a device a link in the project leads to, which can go on without end: at most
/// `MAX_FILE` of them.
fn bounded(file: fs::File, shown: &str) -> Result<Vec<u8>, ToolNote> {
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1).read_to_end(&mut bytes).map_err(io(shown))?;
    let read = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if read > MAX_FILE {
        return Err(ToolNote::TooLarge {
            path: shown.to_string(),
            bytes: read,
        });
    }
    Ok(bytes)
}

/// The folder a write to `path`, a resolved path, goes into, opened and still the folder `path` names, and the
/// file's name in it.
fn folder_of<'a>(path: &'a Path, shown: &str) -> Result<(fs::File, &'a OsStr), ToolNote> {
    let moved = || io(shown)(Errno::LOOP.into());
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(moved());
    };
    let folder = fs::File::open(parent).map_err(io(shown))?;
    if real_path(&folder).as_deref() != Some(parent) {
        return Err(moved());
    }
    Ok((folder, name))
}

/// The path the system knows the open `file` by now.
#[cfg(target_vendor = "apple")]
fn real_path(file: &fs::File) -> Option<PathBuf> {
    let real = rustix::fs::getpath(file).ok()?;
    Some(PathBuf::from(OsString::from_vec(real.into_bytes())))
}

/// The path the system knows the open `file` by now.
#[cfg(target_os = "linux")]
fn real_path(file: &fs::File) -> Option<PathBuf> {
    use std::os::fd::AsRawFd;
    fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).ok()
}

/// The file `name` in `folder`, opened with `flags` but never through a link.
fn open_in(folder: &fs::File, name: &OsStr, flags: OFlags) -> std::io::Result<fs::File> {
    let flags = flags | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    Ok(rustix::fs::openat(folder, name, flags, Mode::from_bits_truncate(0o666))?.into())
}

/// What the file `name` in `folder` holds, at most `MAX_FILE` of it, with its permissions; `None` when there is no
/// such file.
fn current_in(folder: &fs::File, name: &OsStr, shown: &str) -> Result<Option<(Vec<u8>, fs::Permissions)>, ToolNote> {
    let file = match open_in(folder, name, OFlags::RDONLY) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(io(shown)(error)),
    };
    let meta = file.metadata().map_err(io(shown))?;
    if meta.is_file() && meta.len() > MAX_FILE {
        return Err(ToolNote::TooLarge {
            path: shown.to_string(),
            bytes: meta.len(),
        });
    }
    Ok(Some((bounded(file, shown)?, meta.permissions())))
}

/// The bytes of the file `name` in `folder`, at most `MAX_FILE` of them; `None` when there is no such file.
fn bytes_in(folder: &fs::File, name: &OsStr, shown: &str) -> Result<Option<Vec<u8>>, ToolNote> {
    Ok(current_in(folder, name, shown)?.map(|(bytes, _)| bytes))
}

/// `bytes` as text; an error the model can act on where they are not UTF-8.
fn text_of(bytes: Vec<u8>, shown: &str) -> Result<String, ToolNote> {
    String::from_utf8(bytes).map_err(|_| {
        io(shown)(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "the file is not UTF-8 text, which edit_file cannot change; write_file replaces it whole",
        ))
    })
}

/// Writes `content` as the file `name` in `folder` if it still holds `expected`, `None` for no file: into a new file
/// that then takes its place with its permissions, so a failed write leaves the old file whole and a further hard link
/// keeps its own text.
fn write_in(
    folder: &fs::File,
    name: &OsStr,
    content: &str,
    shown: &str,
    expected: Option<&[u8]>,
) -> Result<(), ToolNote> {
    let now = current_in(folder, name, shown)?;
    if now.as_ref().map(|(bytes, _)| bytes.as_slice()) != expected {
        return Err(ToolNote::ChangedSinceRead(shown.to_string()));
    }
    replace_in(folder, name, content, now.map(|(_, permissions)| permissions)).map_err(io(shown))
}

/// Puts a new file with `content` and `permissions`, where given, in the place of `name` in `folder`.
fn replace_in(
    folder: &fs::File,
    name: &OsStr,
    content: &str,
    permissions: Option<fs::Permissions>,
) -> std::io::Result<()> {
    let mut attempt = 0;
    let (temporary, mut file) = loop {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let mut temporary = OsString::from(".");
        temporary.push(name);
        temporary.push(format!(".{}-{nanos}-{attempt}", std::process::id()));
        match open_in(folder, &temporary, OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL) {
            Ok(file) => break (temporary, file),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && attempt < 8 => attempt += 1,
            Err(error) => return Err(error),
        }
    };
    let written = permissions
        .map_or(Ok(()), |permissions| file.set_permissions(permissions))
        .and_then(|()| file.write_all(content.as_bytes()))
        .and_then(|()| Ok(rustix::fs::renameat(folder, &temporary, folder, name)?));
    if written.is_err() {
        let _ = rustix::fs::unlinkat(folder, &temporary, rustix::fs::AtFlags::empty());
    }
    written
}

pub(super) fn read(input: &Value, workspace: &Workspace, reads: &Reads) -> Result<Outcome, ToolNote> {
    let path = workspace.resolve(required(input, "path")?);
    let shown = workspace.display(&path);
    let meta = fs::metadata(&path).map_err(io(&shown))?;
    if meta.is_dir() {
        return Err(ToolNote::Folder(shown));
    }
    if meta.len() > MAX_FILE {
        return Err(ToolNote::TooLarge {
            path: shown,
            bytes: meta.len(),
        });
    }
    let bytes = if meta.is_file() {
        fs::read(&path).map_err(io(&shown))?
    } else {
        bounded(fs::File::open(&path).map_err(io(&shown))?, &shown)?
    };
    if bytes.iter().take(8192).any(|b| *b == 0) {
        return Err(ToolNote::Binary(shown));
    }
    if meta.is_file() {
        reads.remember(&path, &bytes);
    }
    let text = String::from_utf8_lossy(&bytes);
    let first = number(input, "offset").unwrap_or(1).max(1);
    let limit = number(input, "limit").unwrap_or(DEFAULT_LINES).max(1);
    let total = text.lines().count();
    let skip = usize::try_from(first - 1).unwrap_or(usize::MAX);
    let take = usize::try_from(limit).unwrap_or(usize::MAX);
    let lines: Vec<String> = text
        .lines()
        .enumerate()
        .skip(skip)
        .take(take)
        .map(|(n, line)| {
            let shown: String = line.chars().take(LINE_WIDTH).collect();
            let cut = if shown.len() < line.len() { " …" } else { "" };
            format!("{:>6}\t{shown}{cut}", n + 1)
        })
        .collect();
    if lines.is_empty() {
        return Ok(Outcome::noted(if total == 0 {
            ToolNote::EmptyFile(shown)
        } else {
            ToolNote::PastEnd {
                path: shown,
                lines: total,
            }
        }));
    }
    let shown_lines = lines.join("\n");
    let mut content = shown_lines.clone();
    let rest = total.saturating_sub(skip + lines.len());
    if rest > 0 {
        content.push_str(&format!(
            "\n({rest} more lines; read on with offset {})",
            skip + lines.len() + 1
        ));
    }
    Ok(Outcome {
        content,
        output: Some(ToolOutput::Text(shown_lines)),
        ..Outcome::default()
    })
}

/// Why the file at `path`, which holds `now`, may not be written over: an editor holds unsaved changes to it, or did
/// not say in time whether it does, or it changed since the thread read it.
fn overwrite(context: &Context<'_>, path: &Path, shown: &str, now: Option<&[u8]>) -> Result<(), ToolNote> {
    match context.workspace.unsaved(path) {
        Some(false) => {}
        Some(true) => return Err(ToolNote::Unsaved(shown.to_string())),
        None => {
            return Err(io(shown)(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "the editor did not say in time whether it holds unsaved changes to the file; nothing was written, \
                 try again",
            )));
        }
    }
    if context.reads.changed(path, now) {
        return Err(ToolNote::ChangedSinceRead(shown.to_string()));
    }
    Ok(())
}

/// Edits the file at `path`, the resolved path the policy judged.
pub(super) fn edit(input: &Value, context: &Context<'_>, path: &Path) -> Result<Outcome, ToolNote> {
    let shown = context.workspace.display(path);
    let edits = replace::listed(input);
    if edits.is_empty() {
        return Err(ToolNote::MissingField(if input.get("edits").is_some() {
            "edits".to_string()
        } else {
            "old_string".to_string()
        }));
    }
    let (folder, name) = folder_of(path, &shown)?;
    let bytes = bytes_in(&folder, name, &shown)?.ok_or_else(|| io(&shown)(Errno::NOENT.into()))?;
    let before = text_of(bytes, &shown)?;
    let (after, replaced) = replace::apply(&before, &edits).map_err(|(n, miss)| {
        let note = match miss {
            Miss::Empty => ToolNote::EmptyEdit,
            Miss::Same => ToolNote::NoChange,
            Miss::NotFound => ToolNote::NotFound(shown.clone()),
            Miss::Ambiguous(count) => ToolNote::Ambiguous {
                path: shown.clone(),
                count,
            },
            Miss::Overlaps(other) => ToolNote::Overlap(other + 1),
        };
        if edits.len() > 1 {
            ToolNote::InEdit {
                edit: n + 1,
                note: Box::new(note),
            }
        } else {
            note
        }
    })?;
    overwrite(context, path, &shown, Some(before.as_bytes()))?;
    write_in(&folder, name, &after, &shown, Some(before.as_bytes()))?;
    context.reads.remember(path, after.as_bytes());
    Ok(Outcome {
        content: format!("Edited {shown}: {replaced} replacement(s)."),
        output: Some(ToolOutput::Diff {
            path: shown,
            hunks: hunks(&before, &after),
        }),
        ..Outcome::default()
    })
}

/// Writes the file at `path`, the resolved path the policy judged.
pub(super) fn write(input: &Value, context: &Context<'_>, path: &Path) -> Result<Outcome, ToolNote> {
    let workspace = context.workspace;
    let shown = workspace.display(path);
    let content = required(input, "content")?;
    if path.is_dir() {
        return Err(ToolNote::Folder(shown));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(io(&workspace.display(parent)))?;
    }
    let (folder, name) = folder_of(path, &shown)?;
    let before = bytes_in(&folder, name, &shown)?;
    overwrite(context, path, &shown, before.as_deref())?;
    write_in(&folder, name, content, &shown, before.as_deref())?;
    context.reads.remember(path, content.as_bytes());
    let verb = if before.is_some() { "Wrote" } else { "Created" };
    let before = before.as_deref().map(String::from_utf8_lossy);
    Ok(Outcome {
        content: format!("{verb} {shown} ({} lines).", content.lines().count()),
        output: Some(ToolOutput::Diff {
            path: shown,
            hunks: hunks(before.as_deref().unwrap_or_default(), content),
        }),
        ..Outcome::default()
    })
}

/// The hunks that turn `old` into `new`, with three lines of context each.
pub(crate) fn hunks(old: &str, new: &str) -> Vec<Hunk> {
    let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
    let diff = TextDiff::configure().timeout(DIFF_TIME).diff_lines(old, new);
    diff.grouped_ops(3)
        .iter()
        .filter_map(|group| {
            let (first, last) = (group.first()?, group.last()?);
            let (old_range, new_range) = (
                first.old_range().start..last.old_range().end,
                first.new_range().start..last.new_range().end,
            );
            let lines = group
                .iter()
                .flat_map(|op| diff.iter_changes(op))
                .map(|change| {
                    let sign = match change.tag() {
                        ChangeTag::Equal => ' ',
                        ChangeTag::Delete => '-',
                        ChangeTag::Insert => '+',
                    };
                    format!("{sign}{}", change.value().trim_end_matches(['\n', '\r']))
                })
                .collect();
            Some(Hunk {
                old_start: count(old_range.start) + 1,
                old_lines: count(old_range.len()),
                new_start: count(new_range.start) + 1,
                new_lines: count(new_range.len()),
                lines,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
