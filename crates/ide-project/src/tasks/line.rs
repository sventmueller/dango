//! A task as the line typed into a workspace terminal's shell, whichever shell that is: every word the line passes on
//! is quoted so that sh, bash, zsh and fish read it alike, and a `shell` task's own text runs in `/bin/sh`.

use std::path::{Path, PathBuf};

use ide_core::git_files;

use super::{Kind, Task};
use crate::variables::{VariableError, Variables, expand, for_shell};

/// Why a task gives no line to type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineError {
    /// A variable could not be filled in.
    Variable(VariableError),
    /// A value filled in for a variable holds a control character, which the terminal would act on instead of typing.
    Control,
}

impl From<VariableError> for LineError {
    fn from(error: VariableError) -> Self {
        LineError::Variable(error)
    }
}

/// The line that runs `task` with `variables` from the workspace's folder, which the terminal starts in.
pub fn command_line(task: &Task, variables: &Variables) -> Result<String, LineError> {
    let folder = &variables.workspace_folder;
    let cwd = match &task.cwd {
        Some(cwd) => folder.join(typed(cwd, variables)?),
        None => folder.clone(),
    };
    let mut env = Vec::with_capacity(task.env.len());
    for (name, value) in &task.env {
        env.push((name.clone(), typed(value, variables)?));
    }
    let words = match task.kind {
        Kind::Process => {
            let mut words = vec![quote(&typed(&task.command, variables)?)];
            for arg in &task.args {
                words.push(quote(&typed(arg, variables)?));
            }
            words
        }
        Kind::Shell => {
            let (mut script, mut used) = for_shell(&task.command, variables, &|text| text.to_string())?;
            for arg in &task.args {
                let (word, more) = for_shell(arg, variables, &in_double_quotes)?;
                script.push_str(&format!(" \"{word}\""));
                used.extend(more);
            }
            if used.iter().any(|(_, value)| has_control(value)) {
                return Err(LineError::Control);
            }
            for (name, value) in used {
                if !env.iter().any(|(known, _)| *known == name) {
                    env.push((name, value));
                }
            }
            vec!["/bin/sh".into(), "-c".into(), quote(&script)]
        }
    };
    let mut line = String::new();
    if cwd != *folder {
        line.push_str(&format!("cd {} && ", quote(&cwd.display().to_string())));
    }
    if !env.is_empty() {
        line.push_str("env ");
        for (name, value) in &env {
            line.push_str(&quote(&format!("{name}={value}")));
            line.push(' ');
        }
    }
    line.push_str(&words.join(" "));
    Ok(line)
}

/// `text` with its variables filled in, refused when a filled-in value brought a control character along.
fn typed(text: &str, variables: &Variables) -> Result<String, LineError> {
    let out = expand(text, variables)?;
    let controls = |text: &str| text.chars().filter(|c| is_control(*c)).count();
    if controls(&out) > controls(text) {
        return Err(LineError::Control);
    }
    Ok(out)
}

fn has_control(text: &str) -> bool {
    text.chars().any(is_control)
}

fn is_control(c: char) -> bool {
    c < ' ' || c == '\u{7f}'
}

/// `text` as one word for sh, bash, zsh and fish: as it is when it holds only characters none of them treats
/// specially, else in single quotes, a single quote or backslash within in double quotes of their own, which fish
/// reads as the others do.
pub fn quote(text: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"_@+:,./-".contains(&b);
    if !text.is_empty() && text.bytes().all(plain) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + 2);
    out.push('\'');
    for c in text.chars() {
        match c {
            '\'' => out.push_str("'\"'\"'"),
            '\\' => out.push_str("'\"\\\\\"'"),
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

/// `text` as it reads within double quotes in `/bin/sh`.
fn in_double_quotes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | '"' | '$' | '`') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The commit and the branch checked out in the repository `folder` is in, read from its files without running git
/// (E16); no branch when the commit is checked out directly.
pub fn git_head(folder: &Path) -> (Option<String>, Option<String>) {
    let Some(found) = git_files::find(folder).ok().flatten() else {
        return (None, None);
    };
    let Some(head) = git_files::pointer(&found.git_dir.join("HEAD")).ok().flatten() else {
        return (None, None);
    };
    let head = head.trim();
    let Some(reference) = head.strip_prefix("ref: ") else {
        return (commit(head), None);
    };
    let branch = reference.strip_prefix("refs/heads/").unwrap_or(reference).to_string();
    if !reference.starts_with("refs/") || reference.split('/').any(|part| part == ".." || part.is_empty()) {
        return (None, Some(branch));
    }
    let loose: PathBuf = found.common.join(reference);
    let sha = git_files::pointer(&loose)
        .ok()
        .flatten()
        .and_then(|text| commit(text.trim()))
        .or_else(|| packed(&found.common, reference));
    (sha, Some(branch))
}

fn commit(text: &str) -> Option<String> {
    (matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_hexdigit())).then(|| text.to_string())
}

/// The commit `reference` names in the repository's `packed-refs`.
fn packed(common: &Path, reference: &str) -> Option<String> {
    let text = git_files::file(&common.join("packed-refs")).ok().flatten()?;
    text.lines().find_map(|line| {
        let (sha, name) = line.split_once(' ')?;
        (name.trim() == reference).then(|| commit(sha)).flatten()
    })
}
