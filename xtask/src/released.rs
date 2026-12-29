//! The recorded messages of released protocols (docs/phase-32.md, E484) stay as their release wrote them:
//! `released.txt` beside the folders holds the checksum of every file, in shasum's own form, and `cargo xtask versions`
//! compares them. `deploy` lists the newest folder with the version it raises, once [`tested`] went well.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use crate::git::Git;
use crate::*;

/// Where the folders are, relative to the checkout.
const HOME: &str = "crates/ide-server/tests/protocol";

const LIST: &str = "released.txt";

/// The list, relative to the checkout.
pub(crate) const FILE: &str = "crates/ide-server/tests/protocol/released.txt";

/// What is wrong with the released folders of the checkout in `dir`.
pub(crate) fn changed(sh: &mut dyn Shell, dir: &Path) -> Result<Vec<String>, String> {
    let home = dir.join(HOME);
    let list = files::read_to_string(home.join(LIST))?;
    let mut problems = Vec::new();
    for folder in list.lines().filter_map(folder_of).collect::<BTreeSet<_>>() {
        if !home.join(folder).is_dir() {
            problems.push(format!("{HOME}/{folder} was released and is gone"));
            continue;
        }
        let now = checksums(sh, &home, folder)?;
        let now: BTreeSet<&str> = now.lines().collect();
        let was = list.lines().filter(|line| folder_of(line) == Some(folder)).collect();
        let files: BTreeSet<_> = (now.symmetric_difference(&was))
            .filter_map(|line| Some(line.split_once("  ")?.1))
            .collect();
        problems.extend(files.iter().map(|file| {
            format!(
                "{HOME}/{file} is not as it was released: leave it as it is and record what is new in a folder of \
                 its own, as told at the top of {HOME}/main.rs"
            )
        }));
    }
    Ok(problems)
}

/// The tag of the last release, that of the version `besides` left out; none in a checkout without tags.
pub(crate) fn last(sh: &mut dyn Shell, git: &Git, besides: Option<&str>) -> Result<Option<String>, String> {
    let tags = git.output(sh, &["tag", "--list", "v*", "--sort=-v:refname"])?;
    let last = (tags.lines()).find(|tag| besides.is_none_or(|version| tag.strip_prefix('v') != Some(version)));
    Ok(last.map(str::to_owned))
}

/// What the list of `git`'s checkout lost of the one the last release has, so nobody takes a folder off it together
/// with its protection.
pub(crate) fn dropped(sh: &mut dyn Shell, git: &Git) -> Result<Vec<String>, String> {
    let Some(tag) = last(sh, git, None)? else {
        return Ok(Vec::new());
    };
    if git
        .output(sh, &["ls-tree", "--name-only", &tag, "--", FILE])?
        .trim()
        .is_empty()
    {
        return Ok(Vec::new());
    }
    let then = git.output(sh, &["show", &format!("{tag}:{FILE}")])?;
    let path = git.dir().join(FILE);
    let now = if path.exists() {
        files::read_to_string(path)?
    } else {
        String::new()
    };
    let now: BTreeSet<&str> = now.lines().collect();
    Ok((then.lines().filter(|line| !now.contains(line)))
        .map(|line| format!("{FILE} of {tag} has the line {line:?}, which is gone: the list only grows"))
        .collect())
}

/// The checksums of the newest folder in the checkout in `dir`: the messages it speaks.
pub(crate) fn messages(sh: &mut dyn Shell, dir: &Path) -> Result<String, String> {
    let home = dir.join(HOME);
    checksums(sh, &home, &newest(&home)?)
}

/// Runs on the checkout in `dir` what a release must pass first: the tests of the recorded messages, and before one that
/// lists its newest folder also the run with the programs of other releases, as nothing of the folder changes after it.
pub(crate) fn tested(sh: &mut dyn Shell, dir: &Path) -> Result<(), String> {
    if !dir.join(FILE).exists() {
        return Err(format!(
            "{FILE} is missing, without which nothing guards the recorded messages of released protocols"
        ));
    }
    let mut tests = Command::new("cargo");
    tests
        .args(["test", "--package", "ide-server", "--test", "protocol"])
        .env_remove("RECORD_SHAPE")
        .current_dir(dir);
    sh.run(&mut tests)?;
    let home = dir.join(HOME);
    let newest = newest(&home)?;
    if is_listed(&files::read_to_string(home.join(LIST))?, &newest) {
        return Ok(());
    }
    println!("folder {newest} of the protocol is not released yet, so this build runs with others first");
    sh.run(Command::new("cargo").args(["xtask", "compat"]).current_dir(dir))
}

fn newest(home: &Path) -> Result<String, String> {
    folders(home)?.pop().ok_or_else(|| format!("{HOME} has no folder"))
}

/// Adds the newest folder of the checkout in `dir` to the released ones and returns its name, none when it is one
/// already; refuses while a released folder is not as it was.
pub(crate) fn freeze(sh: &mut dyn Shell, dir: &Path) -> Result<Option<String>, String> {
    let problems = changed(sh, dir)?;
    if !problems.is_empty() {
        return Err(problems.join("\n"));
    }
    let home = dir.join(HOME);
    let newest = newest(&home)?;
    let list = files::read_to_string(home.join(LIST))?;
    if is_listed(&list, &newest) {
        return Ok(None);
    }
    files::write(home.join(LIST), list + &checksums(sh, &home, &newest)?)?;
    Ok(Some(newest))
}

/// `list` without the newest folder among those that hold `tracked`, the files of the checkout, for the fingerprint: a
/// release may add just these lines.
pub(crate) fn neutral(list: &str, tracked: &str) -> String {
    let newest = (tracked.lines())
        .filter_map(|file| Some(file.strip_prefix(HOME)?.strip_prefix('/')?.split_once('/')?.0))
        .filter_map(number)
        .max();
    list.split_inclusive('\n')
        .filter(|line| newest.is_none() || folder_of(line).and_then(number) != newest)
        .collect()
}

/// The protocol a folder is named after.
fn number(folder: &str) -> Option<Vec<u32>> {
    folder.split('.').map(|part| part.parse().ok()).collect()
}

fn folder_of(line: &str) -> Option<&str> {
    line.split_once("  ")?.1.split_once('/').map(|(folder, _)| folder)
}

fn is_listed(list: &str, folder: &str) -> bool {
    list.lines().any(|line| folder_of(line) == Some(folder))
}

/// The names of the folders in `home`, the oldest first.
fn folders(home: &Path) -> Result<Vec<String>, String> {
    let mut found = Vec::new();
    for entry in files::read_dir(home)?.flatten().filter(|entry| entry.path().is_dir()) {
        let name = entry.file_name().to_string_lossy().into_owned();
        let parts = number(&name).ok_or_else(|| format!("{HOME}/{name} is not named after a protocol"))?;
        found.push((parts, name));
    }
    found.sort();
    Ok(found.into_iter().map(|(_, name)| name).collect())
}

/// The checksum of every file in `folder`, one per line and in the order of their names.
fn checksums(sh: &mut dyn Shell, home: &Path, folder: &str) -> Result<String, String> {
    let mut names: Vec<_> = (files::read_dir(home.join(folder))?.flatten())
        .map(|entry| format!("{folder}/{}", entry.file_name().to_string_lossy()))
        .collect();
    names.sort();
    sh.stdout(Command::new("shasum").args(["-a", "256"]).args(names).current_dir(home))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::fake::Fake;

    /// A shasum whose checksum of a file is its text.
    fn shasum(home: std::path::PathBuf) -> impl Shell {
        Fake::new(move |cmd: &Command, _: &str| {
            let sum = |file: &str| format!("{}  {file}\n", std::fs::read_to_string(home.join(file)).unwrap());
            let files = cmd.get_args().skip(2).map(|file| sum(&file.to_string_lossy()));
            (0, files.collect())
        })
    }

    #[test]
    fn every_folder_of_the_checkout_is_named_after_a_protocol() {
        folders(&crate::root().join(HOME)).unwrap();
    }

    #[test]
    fn a_released_folder_never_changes_and_the_newest_one_may() {
        let dir = std::env::temp_dir().join(format!("xtask-released-{}", std::process::id()));
        let home = dir.join(HOME);
        let write = |file: &str, text: &str| {
            let path = home.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write(LIST, "");
        for file in ["6/calls.json", "6/shape.json", "6.2/calls.json", "6.10/calls.json"] {
            write(file, "one");
        }
        assert_eq!(folders(&home).unwrap(), ["6", "6.2", "6.10"]);
        let sh = &mut shasum(home.clone());
        write("6.10/calls.json", "two");
        assert_eq!(changed(sh, &dir).unwrap(), [""; 0], "nothing is released");

        assert_eq!(freeze(sh, &dir).unwrap().as_deref(), Some("6.10"));
        assert_eq!(freeze(sh, &dir).unwrap(), None, "it is released already");
        assert_eq!(changed(sh, &dir).unwrap(), [""; 0]);
        write("6.10/calls.json", "three");
        write("6.10/events.json", "new");
        write("6/calls.json", "not released");
        let problems = changed(sh, &dir).unwrap();
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems[0].contains("/6.10/calls.json") && problems[1].contains("/6.10/events.json"));
        assert!(freeze(sh, &dir).unwrap_err().contains("not as it was released"));
        std::fs::remove_dir_all(home.join("6.10")).unwrap();
        assert!(changed(sh, &dir).unwrap()[0].ends_with("/6.10 was released and is gone"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_folder_is_first_released_after_the_run_with_other_builds_and_every_release_after_its_tests() {
        let dir = crate::shell::fake::scratch("released-tested");
        let home = dir.join(HOME);
        std::fs::create_dir_all(home.join("6")).unwrap();
        std::fs::write(home.join(LIST), "").unwrap();
        let tests = "cargo test --package ide-server --test protocol";
        let mut sh = Fake::new(|_: &Command, _: &str| (0, String::new()));
        tested(&mut sh, &dir).unwrap();
        assert_eq!(sh.commands, [tests, "cargo xtask compat"]);

        let mut sh = Fake::new(|_: &Command, line: &str| (i32::from(line.contains("compat")), String::new()));
        assert!(tested(&mut sh, &dir).is_err());

        std::fs::write(home.join(LIST), "sum  6/calls.json\n").unwrap();
        let mut sh = Fake::new(|_: &Command, _: &str| (0, String::new()));
        tested(&mut sh, &dir).unwrap();
        assert_eq!(sh.commands, [tests]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn without_the_list_nothing_is_released() {
        let dir = crate::shell::fake::scratch("released-missing");
        std::fs::create_dir_all(dir.join(HOME).join("6")).unwrap();
        let mut sh = Fake::new(|_: &Command, _: &str| (0, String::new()));
        assert!(
            tested(&mut sh, &dir)
                .unwrap_err()
                .starts_with(&format!("{FILE} is missing"))
        );
        assert!(sh.commands.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_list_keeps_every_line_of_the_last_release() {
        let dir = crate::shell::fake::scratch("released-dropped");
        std::fs::create_dir_all(dir.join(HOME)).unwrap();
        let git = Git::at(&dir);
        let mut release = Fake::new(|_: &Command, line: &str| {
            let said = match line {
                l if l.contains(" tag --list ") => "v1.0.50\nv1.0.49\n",
                l if l.contains(" ls-tree ") => FILE,
                l if l.contains(" show v1.0.50:") => "a  6/calls.json\nb  6.2/calls.json\n",
                _ => "",
            };
            (0, said.into())
        });
        assert_eq!(dropped(&mut release, &git).unwrap().len(), 2, "the whole list is gone");
        let list = |text: &str| std::fs::write(dir.join(FILE), text).unwrap();
        list("a  6/calls.json\nc  6.2/calls.json\n");
        let gone = dropped(&mut release, &git).unwrap();
        assert!(gone.len() == 1 && gone[0].contains("b  6.2/calls.json"), "{gone:?}");
        list("a  6/calls.json\nb  6.2/calls.json\nc  7/calls.json\n");
        assert_eq!(dropped(&mut release, &git).unwrap(), [""; 0]);
        let mut untagged = Fake::new(|_: &Command, _: &str| (0, String::new()));
        assert_eq!(dropped(&mut untagged, &git).unwrap(), [""; 0]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_fingerprint_leaves_out_only_the_lines_a_release_may_add() {
        let tracked =
            format!("{FILE}\n{HOME}/main.rs\n{HOME}/6/calls.json\n{HOME}/6.2/calls.json\n{HOME}/6.10/a.json\n");
        let before = "a  6/calls.json\nb  6.2/calls.json\n";
        assert_eq!(neutral(before, &tracked), before);
        assert_eq!(neutral(&format!("{before}c  6.10/a.json\n"), &tracked), before);
        assert_eq!(neutral(before, ""), before);
        assert_eq!(format!("{HOME}/{LIST}"), FILE);
    }
}
