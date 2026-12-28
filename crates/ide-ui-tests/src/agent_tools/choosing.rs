//! Which tests an agent means, and the fewest runs that run them.

use std::path::{Path, PathBuf};

use ide_test::board::{Board, Entry};
use ide_test::{Scope, State, TestId, Tool};
use ide_ui_debug::agent_tools::Refusal;

/// The tests an agent names; all of them where it names none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Which {
    /// The whole name, its last part or, where no test is called so, any part of it.
    pub test: Option<String>,
    pub path: Option<PathBuf>,
    /// Only those that failed in their last run.
    pub failed: bool,
}

/// The most tests run one by one; more run by their packages.
const SINGLY: usize = 10;
/// How many names an answer offers to choose from.
const OFFERED: usize = 20;

type Folders = [(Tool, PathBuf)];

fn is_in(entry: &Entry, folders: &Folders, path: &Path) -> bool {
    let located = (entry.test.location.as_ref()).is_some_and(|at| at.path == path);
    let folder = (folders.iter())
        .find(|(tool, _)| *tool == entry.tool)
        .map(|(_, folder)| folder);
    let named = (entry.test.id.file().zip(folder)).is_some_and(|(file, folder)| folder.join(file) == path);
    located || named
}

/// Whether `name` ends in the part `wanted` of a test's name, whichever way its tool joins them.
fn is_called(name: &str, wanted: &str) -> bool {
    let before = name.strip_suffix(wanted);
    before.is_some_and(|before| {
        before.is_empty() || ["::", " > ", "/", " ", "."].iter().any(|joint| before.ends_with(joint))
    })
}

/// The tests of `board` that `which` names.
pub(super) fn matching<'a>(board: &'a Board, folders: &Folders, which: &Which) -> Vec<&'a Entry> {
    let all: Vec<&Entry> = (board.entries().iter())
        .filter(|entry| !which.failed || entry.state == State::Failed)
        .filter(|entry| (which.path.as_deref()).is_none_or(|path| is_in(entry, folders, path)))
        .collect();
    let Some(wanted) = which.test.as_deref() else {
        return all;
    };
    let named = |fits: &dyn Fn(&str) -> bool| -> Vec<&Entry> {
        (all.iter().copied())
            .filter(|entry| fits(&entry.test.id.name))
            .collect()
    };
    let ways: [&dyn Fn(&str) -> bool; 3] = [&|name| name == wanted, &|name| is_called(name, wanted), &|name| {
        name.contains(wanted)
    }];
    (ways.into_iter().map(named))
        .find(|found| !found.is_empty())
        .unwrap_or_default()
}

fn none(which: &Which) -> Refusal {
    Refusal::new(match which {
        Which { failed: true, .. } => "No test failed in its last run.",
        _ => "The panel knows no such test; `tests` lists those it knows.",
    })
}

/// The runs for `which`: one for each tool where nothing is named, else as few as hold the tests.
pub(super) fn choose(board: &Board, folders: &Folders, which: &Which) -> Result<Vec<(Tool, Scope)>, Refusal> {
    if *which == Which::default() {
        return Ok(folders.iter().map(|(tool, _)| (*tool, Scope::All)).collect());
    }
    let found = matching(board, folders, which);
    if found.is_empty() {
        return Err(none(which));
    }
    let whole_files = which.test.is_none() && !which.failed;
    let singly = found.len() <= SINGLY;
    let mut runs: Vec<(Tool, Scope)> = Vec::new();
    for entry in found {
        let id = &entry.test.id;
        let scope = match id.file() {
            Some(file) if whole_files || !singly => Scope::File(file.to_path_buf()),
            _ if singly => Scope::Test(id.clone()),
            _ if id.package.is_empty() => Scope::All,
            _ => Scope::Package(id.package.clone()),
        };
        if !runs.contains(&(entry.tool, scope.clone())) {
            runs.push((entry.tool, scope));
        }
    }
    Ok(runs)
}

/// The one test `which` names.
pub(super) fn one(board: &Board, folders: &Folders, which: &Which) -> Result<(Tool, TestId), Refusal> {
    match matching(board, folders, which)[..] {
        [] => Err(none(which)),
        [entry] => Ok((entry.tool, entry.test.id.clone())),
        ref several => {
            let names: Vec<String> = (several.iter().take(OFFERED))
                .map(|entry| format!("{} {}", entry.test.id.package, entry.test.id.name))
                .collect();
            Err(Refusal::quoting(format!(
                "{} tests fit; name one whole, or its file too:\n{}",
                several.len(),
                names.join("\n")
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"{"event":"collected","id":"tests/test_a.py::test_adds","path":"tests/test_a.py","line":1}
{"event":"collected","id":"tests/test_a.py::test_adds_more","path":"tests/test_a.py","line":5}
{"event":"collected","id":"tests/test_b.py::test_adds","path":"tests/test_b.py","line":1}"#;

    fn board() -> (Board, Vec<(Tool, PathBuf)>) {
        let mut board = Board::default();
        let root = Path::new("/p");
        board.listed(Tool::Pytest, Tool::Pytest.listed(root, LIST).unwrap());
        (board, vec![(Tool::Pytest, root.into())])
    }

    fn names(which: &Which) -> usize {
        let (board, folders) = board();
        matching(&board, &folders, which).len()
    }

    fn called(test: &str, path: Option<&str>) -> Which {
        Which {
            test: Some(test.into()),
            path: path.map(PathBuf::from),
            failed: false,
        }
    }

    #[test]
    fn a_name_means_the_tests_called_so_before_those_that_hold_it() {
        assert_eq!(names(&called("test_adds", None)), 2);
        assert_eq!(names(&called("test_adds", Some("/p/tests/test_a.py"))), 1);
        assert_eq!(names(&called("adds_mo", None)), 1);
        assert_eq!(names(&called("nothing", None)), 0);
    }

    #[test]
    fn nothing_named_runs_every_tool_and_a_file_runs_once() {
        let (board, folders) = board();
        let all = choose(&board, &folders, &Which::default()).unwrap();
        assert_eq!(all, [(Tool::Pytest, Scope::All)]);
        let file = Which {
            path: Some("/p/tests/test_a.py".into()),
            ..Which::default()
        };
        let runs = choose(&board, &folders, &file).unwrap();
        assert!(matches!(&runs[..], [(Tool::Pytest, Scope::File(_))]), "{runs:?}");
        let failed = Which {
            failed: true,
            ..Which::default()
        };
        assert!(choose(&board, &folders, &failed).is_err());
    }

    #[test]
    fn a_test_to_debug_has_to_be_the_only_one() {
        let (board, folders) = board();
        let why = one(&board, &folders, &called("test_adds", None)).unwrap_err();
        assert!(why.why.starts_with("2 tests fit"), "{}", why.why);
        assert!(one(&board, &folders, &called("test_adds_more", None)).is_ok());
    }
}
