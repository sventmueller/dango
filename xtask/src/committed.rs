//! The files of the checkout as the last commit has them.

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use crate::git::Git;

/// A file by its path from the root of the checkout, and its text in the last commit if that has it.
pub(crate) type Then = (String, Option<String>);

/// The Rust files and manifests that differ from the last commit, untracked ones included.
pub(crate) fn changed(root: &Path) -> Result<Vec<Then>, String> {
    let mut status = Git::at(root).command(&[
        "--no-optional-locks",
        "status",
        "--porcelain=v1",
        "-z",
        "--no-renames",
        "--untracked-files=all",
        "--",
        ":(glob)**/*.rs",
        ":(glob)**/Cargo.toml",
    ]);
    let output = status.output().map_err(|e| format!("git status: {e}"))?;
    let listed = String::from_utf8_lossy(succeeded("git status", &output)?);
    // Each entry is the two letters of the status, a space and the path.
    let paths = listed.split('\0').filter_map(|entry| entry.get(3..));
    texts(root, paths.map(str::to_string).collect())
}

/// The text of the file at `path` in the last commit, if that has it.
pub(crate) fn text(root: &Path, path: &str) -> Result<Option<String>, String> {
    Ok(texts(root, vec![path.to_string()])?.pop().and_then(|(_, text)| text))
}

fn texts(root: &Path, paths: Vec<String>) -> Result<Vec<Then>, String> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let output =
        ask(Git::at(root).command(&["cat-file", "--batch"]), &paths).map_err(|e| format!("git cat-file: {e}"))?;
    let mut answer = succeeded("git cat-file", &output)?;
    let mut texts = Vec::new();
    for path in paths {
        let (text, rest) = blob(answer).ok_or_else(|| format!("git cat-file: no answer for {path}"))?;
        texts.push((path, text));
        answer = rest;
    }
    Ok(texts)
}

/// Runs `cat_file` with a line for each of `paths`, written beside the reading, as either pipe may be full.
fn ask(mut cat_file: Command, paths: &[String]) -> std::io::Result<Output> {
    let mut child = cat_file
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stdin = child.stdin.take().ok_or(std::io::ErrorKind::BrokenPipe)?;
    let asked: String = paths.iter().map(|path| format!("HEAD:{path}\n")).collect();
    std::thread::scope(|scope| {
        let writing = scope.spawn(move || stdin.write_all(asked.as_bytes()));
        let output = child.wait_with_output()?;
        // A git that gives up early closes the pipe, and its exit code says so.
        let _ = writing.join();
        Ok(output)
    })
}

/// The first answer of `git cat-file --batch` and what follows it: `<object> blob <size>`, the content and a newline, or
/// `<name> missing`.
fn blob(answer: &[u8]) -> Option<(Option<String>, &[u8])> {
    let end = answer.iter().position(|&byte| byte == b'\n')?;
    let head = std::str::from_utf8(&answer[..end]).ok()?;
    let rest = &answer[end + 1..];
    if head.ends_with(" missing") {
        return Some((None, rest));
    }
    let size: usize = head.rsplit(' ').next()?.parse().ok()?;
    let text = String::from_utf8_lossy(rest.get(..size)?).into_owned();
    Some((Some(text), rest.get(size + 1..)?))
}

fn succeeded<'o>(program: &str, output: &'o Output) -> Result<&'o [u8], String> {
    if output.status.success() {
        Ok(&output.stdout)
    } else {
        Err(format!("{program}: {}", String::from_utf8_lossy(&output.stderr).trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::fake::scratch;

    fn git(dir: &Path, args: &[&str]) {
        let mut git = Git::at(dir).command(&["-c", "user.name=t", "-c", "user.email=t@example.org"]);
        let output = git.args(["-c", "commit.gpgsign=false"]).args(args).output().unwrap();
        succeeded("git", &output).unwrap();
    }

    #[test]
    fn changed_added_and_deleted_files_come_with_their_text_in_the_last_commit() {
        let dir = scratch("committed");
        let write = |path: &str, text: &str| std::fs::write(dir.join(path), text).unwrap();
        git(&dir, &["init", "-q"]);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        write("src/kept.rs", "fn kept() {}\n");
        write("src/edited.rs", "fn before() {}\n\nfn ä() {}\n");
        write("src/gone.rs", "fn gone() {}\n");
        write("Cargo.toml", "[package]\n");
        write("notes.md", "a\n");
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "--no-verify", "-m", "one"]);
        assert_eq!(changed(&dir).unwrap(), []);
        write("src/edited.rs", "fn after() {}\n");
        write("src/new.rs", "fn new() {}\n");
        write("Cargo.toml", "[package]\nname = \"x\"\n");
        write("notes.md", "b\n");
        std::fs::remove_file(dir.join("src/gone.rs")).unwrap();
        let mut found = changed(&dir).unwrap();
        found.sort();
        let then = |path: &str, text: Option<&str>| (path.to_string(), text.map(str::to_string));
        assert_eq!(
            found,
            [
                then("Cargo.toml", Some("[package]\n")),
                then("src/edited.rs", Some("fn before() {}\n\nfn ä() {}\n")),
                then("src/gone.rs", Some("fn gone() {}\n")),
                then("src/new.rs", None),
            ]
        );
        assert_eq!(text(&dir, "notes.md").unwrap().as_deref(), Some("a\n"));
        assert_eq!(text(&dir, "missing.toml").unwrap(), None);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(changed(&dir).is_err());
    }
}
