//! The files a command sends its output to, where a background command's output is to be found.

use std::path::{Path, PathBuf};

use super::syntax::{Part, Redirect, RedirectKind, Word};
use super::{Call, Reading, Step};

/// The files `command` sends its standard output to with `>`, `>>`, `1>` or `&>`, in the order its commands run, as
/// paths from the folder `cwd` it starts in and from the folders its `cd`s go to. Left out are files under `/dev`,
/// targets the shell would expand further, relative targets after a `cd` to a folder that cannot be told, and the file a
/// command writes from a here-document.
pub fn output_files(command: &str, cwd: &Path) -> Vec<PathBuf> {
    let mut dir = Some(cwd.to_path_buf());
    let mut outer = Vec::new();
    let mut files = Vec::new();
    for step in Reading::of(command).steps() {
        match step {
            Step::Enter => outer.push(dir.clone()),
            Step::Leave => dir = outer.pop().flatten(),
            Step::Call(Call { nested: true, .. }) | Step::Redirect { nested: true, .. } => {}
            Step::Call(call) if call.words.first().is_some_and(|word| word.text() == "cd") => {
                dir = folder_after(call, dir.as_deref());
            }
            Step::Call(Call { redirects, .. }) | Step::Redirect { redirects, .. } => {
                files.extend(targets(redirects, dir.as_deref()));
            }
            Step::Function | Step::NotUnderstood => {}
        }
    }
    files
}

/// The folder after the `cd` that `call` is, from `dir`.
fn folder_after(call: &Call, dir: Option<&Path>) -> Option<PathBuf> {
    match call.words.get(1) {
        None => Some(ide_core::paths::home()),
        Some(to) if to.text().starts_with('-') => None,
        Some(to) => place(dir, to),
    }
}

/// The files `redirects` send standard output to, unless they feed the command a here-document.
fn targets(redirects: &[Redirect], dir: Option<&Path>) -> Vec<PathBuf> {
    let feeds = |redirect: &Redirect| matches!(redirect.kind, RedirectKind::HereDocument(_));
    if redirects.iter().any(feeds) {
        return Vec::new();
    }
    redirects
        .iter()
        .filter(|redirect| redirect.descriptor.is_none_or(|descriptor| descriptor == 1))
        .filter_map(|redirect| match &redirect.kind {
            RedirectKind::Output(word) | RedirectKind::Both(word) => place(dir, word),
            _ => None,
        })
        .filter(|path| !path.starts_with("/dev"))
        .collect()
}

/// Where `word` leads from folder `dir`, unless the shell would expand it further.
fn place(dir: Option<&Path>, word: &Word) -> Option<PathBuf> {
    let text = word.value()?;
    let home = matches!(word.parts.first(), Some(Part::Plain(start)) if start.starts_with('~'));
    if text.is_empty() {
        return None;
    }
    if !home {
        return if text.starts_with('/') {
            Some(text.into())
        } else {
            Some(dir?.join(text))
        };
    }
    match text.strip_prefix('~') {
        Some("") => Some(ide_core::paths::home()),
        Some(rest) => rest.strip_prefix('/').map(|rest| ide_core::paths::home().join(rest)),
        None => None,
    }
}
