//! Entry points for the fuzz targets in `fuzz/`.
#![expect(
    clippy::expect_used,
    clippy::panic,
    reason = "fuzz harness: a failure is the finding"
)]

use std::ffi::OsString;

use ide_core::git_files::config;

use crate::diff::{Change, Hunk, LineKind};
use crate::panel::{GraphRow, Model, Section};
use crate::path::nul_fields;
use crate::untrusted::UserConfig;

/// Reads `bytes` past the first as the output of the git command the first byte picks, split as its caller splits
/// it: the status, the history, the branches, the working trees, a diff with the patches of its hunks, the files and
/// lines a commit changed, a blame, the remotes with what a push and its progress printed, and the stash. Last come
/// the Git panel's rows of a status, a history and a stash, split apart at the record separator 0x1e, whose commit
/// graph must keep every line within its row.
pub fn output(bytes: &[u8]) {
    let Some((&pick, rest)) = bytes.split_first() else {
        return;
    };
    let text = || String::from_utf8_lossy(rest);
    match pick % 10 {
        0 => drop(crate::status::parse(rest)),
        1 => drop(log(rest)),
        2 => drop(text().lines().filter_map(crate::branch::parse_branch).count()),
        3 => drop(crate::worktree::parse(rest)),
        4 => diff(rest),
        5 => {
            let _ = crate::changed::name_status(rest);
            let _ = crate::history::line_counts(rest);
        }
        6 => drop(crate::blame::parse_incremental(rest)),
        7 => {
            let text = text();
            let _ = crate::remote::parse_remotes(&text);
            let _ = crate::remote::parse_push(&text);
            let _ = crate::git_output::overwritten_paths(&text);
            text.split(['\r', '\n'])
                .for_each(|segment| drop(crate::remote::parse_progress(segment)));
        }
        8 => drop(stashes(rest)),
        _ => panel(rest, pick >= 128),
    }
}

/// Reads `bytes` as a repository's configuration file and, after the first NUL, the user's own as
/// `git config -z --list` prints it, then makes the environment an untrusted workspace's git runs with: every entry
/// of the repository that names a program must be set there.
pub fn config(bytes: &[u8]) {
    let (repository, user) = match bytes.iter().position(|&b| b == 0) {
        Some(at) => (&bytes[..at], Some(bytes[at + 1..].to_vec())),
        None => (bytes, None),
    };
    let Ok(entries) = config::entries(repository) else {
        return;
    };
    let env = crate::untrusted::configured(&entries, &[], || UserConfig::parse(&[user]));
    let keys: Vec<&OsString> = env
        .iter()
        .filter(|(name, _)| name.to_str().is_some_and(|name| name.starts_with("GIT_CONFIG_KEY_")))
        .map(|(_, key)| key)
        .collect();
    let count = env
        .iter()
        .find(|(name, _)| name == "GIT_CONFIG_COUNT")
        .map(|(_, n)| n.clone());
    assert_eq!(
        count,
        Some(OsString::from(keys.len().to_string())),
        "the count of the settings"
    );
    for entry in entries.iter().filter(|entry| crate::untrusted::reset(entry).is_some()) {
        let name = entry.name();
        let set = keys.iter().any(|key| key.as_encoded_bytes() == name.as_slice());
        assert!(
            set,
            "{} of the repository is not overridden",
            String::from_utf8_lossy(&name)
        );
    }
}

fn log(bytes: &[u8]) -> Vec<crate::Commit> {
    nul_fields(bytes).filter_map(crate::branch::parse_commit).collect()
}

fn stashes(bytes: &[u8]) -> Vec<crate::Stash> {
    nul_fields(bytes)
        .enumerate()
        .filter_map(|(index, record)| crate::stash::parse_stash(index, record))
        .collect()
}

/// Reads `bytes` as the output of `git diff`. The line numbers of every hunk count up from its starts without
/// passing its counts, and the patches staging writes of a file's hunks, forwards and backwards, read back as them.
pub fn diff(bytes: &[u8]) {
    let Ok(files) = crate::diff::parse(bytes) else {
        return;
    };
    for file in &files {
        for hunk in &file.hunks {
            numbered(hunk);
        }
        if file.binary || file.change == Change::Unmerged || file.hunks.is_empty() {
            continue;
        }
        let hunks: Vec<&Hunk> = file.hunks.iter().collect();
        for reverse in [false, true] {
            for hunk in &hunks {
                let _ = crate::staging::patch(file, &[*hunk], reverse);
            }
            let Ok(patch) = crate::staging::patch(file, &hunks, reverse) else {
                continue;
            };
            let read = crate::diff::parse(&patch).expect("a patch staging wrote reads");
            let [again] = read.as_slice() else {
                panic!("{} files in the patch of one", read.len());
            };
            assert_eq!(again.path(), file.path());
            assert_eq!(again.hunks.len(), file.hunks.len());
            for (hunk, read) in file.hunks.iter().zip(&again.hunks) {
                assert_eq!(
                    same_lines(hunk, reverse),
                    same_lines(read, reverse),
                    "reverse: {reverse}"
                );
            }
        }
    }
}

/// Checks that each line has the numbers of the sides it is on, counted on from the hunk's starts.
fn numbered(hunk: &Hunk) {
    let (mut old, mut new) = (hunk.old_start, hunk.new_start);
    let (mut old_lines, mut new_lines) = (0, 0);
    for line in &hunk.lines {
        let (on_old, on_new) = match line.kind {
            LineKind::Context => (true, true),
            LineKind::Removed => (true, false),
            LineKind::Added => (false, true),
        };
        assert_eq!(line.old_number, on_old.then_some(old));
        assert_eq!(line.new_number, on_new.then_some(new));
        if on_old {
            old = old.wrapping_add(1);
            old_lines += 1;
        }
        if on_new {
            new = new.wrapping_add(1);
            new_lines += 1;
        }
    }
    assert!(old_lines <= hunk.old_count && new_lines <= hunk.new_count, "{hunk:?}");
}

/// What a patch keeps of `hunk`: everything but the start of the side it renumbers and that side's line numbers.
fn same_lines(hunk: &Hunk, reverse: bool) -> impl PartialEq + std::fmt::Debug {
    let kept_start = if reverse { hunk.new_start } else { hunk.old_start };
    let lines: Vec<_> = hunk
        .lines
        .iter()
        .map(|line| {
            let kept = if reverse { line.new_number } else { line.old_number };
            (line.kind, kept, line.content.clone(), line.missing_newline)
        })
        .collect();
    (kept_start, hunk.old_count, hunk.new_count, hunk.section.clone(), lines)
}

fn panel(bytes: &[u8], more: bool) {
    let mut parts = bytes.splitn(3, |&b| b == 0x1e);
    let status = crate::status::parse(parts.next().unwrap_or_default()).unwrap_or_default();
    let commits = log(parts.next().unwrap_or_default());
    let stashes = stashes(parts.next().unwrap_or_default());
    let count = commits.len();
    let model = Model::new(&status, commits, Vec::new(), stashes, count + usize::from(!more));
    assert_eq!(model.graph.len(), count, "a row of the graph for each commit");
    model.graph.iter().for_each(within);
    if count > 0 {
        within(&model.last_lanes());
    }
    for section in model.sections() {
        let more = usize::from(section == Section::Commits && model.more);
        assert_eq!(model.keys(section).len(), model.len(section) + more, "{section:?}");
    }
    let _ = model.changed_files();
    let _ = model.len(Section::Stashes);
}

/// Checks that the dot and every line of `row` lie within its lanes.
fn within(row: &GraphRow) {
    assert!(
        row.lane == usize::MAX || row.lane < row.width,
        "the dot in lane {} of {}",
        row.lane,
        row.width
    );
    for segment in row.top.iter().chain(&row.bottom) {
        assert!(
            segment.from < row.width && segment.to < row.width,
            "{segment:?} in {} lanes",
            row.width
        );
    }
}
