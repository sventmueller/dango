//! What the menu of a commit does with it, against real repositories: tagging it, picking it into the current branch
//! and reverting it.

#![expect(
    clippy::unwrap_used,
    reason = "test helpers, which the allow-*-in-tests settings miss"
)]

#[expect(dead_code, reason = "each test file uses a different part of the helpers")]
mod common;

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

use common::{Scratch, read, write};
use ide_git::{
    CommitId, CommitOptions, Error, Job, Operation, Picked, Policy, Ran, Repository, Server, StashOptions, Tagged,
};
use ide_remote::path_map::PathMap;

/// A server that is this Mac, whose folder there a copy stands for.
struct There {
    map: PathMap,
    env: Vec<(String, String)>,
}

impl Server for There {
    fn there(&self, path: &Path) -> Option<PathBuf> {
        self.map.to_there(path)
    }

    fn here(&self, path: &Path) -> Option<PathBuf> {
        self.map.to_here(path)
    }

    fn run(&self, job: &Job<'_>) -> io::Result<Ran> {
        let mut child = Command::new("/usr/bin/env")
            .arg(job.program)
            .args(job.args)
            .current_dir(job.dir)
            .env_clear()
            .envs(self.env.iter().map(|(name, value)| (name, value)))
            .envs(job.env.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(job.input.unwrap_or_default())?;
        }
        let output = child.wait_with_output()?;
        Ok(Ran {
            code: output.status.code().unwrap_or(-1),
            stdout: output.stdout,
            stderr: output.stderr,
            trace: None,
        })
    }

    fn changed(&self) {}
}

fn commit(repository: &Repository, path: &str, content: &str, message: &str) -> CommitId {
    write(repository.root(), path, content);
    repository.stage(&[path]).unwrap();
    repository.commit(message, CommitOptions::default()).unwrap();
    repository.head().unwrap().unwrap()
}

/// A repository on `main` whose branch `topic` has one commit more, which adds `b.txt`.
fn with_topic(scratch: &Scratch) -> (Repository, CommitId) {
    let repository = scratch.repository("r", &[("a.txt", "base\n")]);
    scratch.raw(repository.root(), &["switch", "--quiet", "-c", "topic"]);
    let topic = commit(&repository, "b.txt", "b\n", "add b");
    scratch.raw(repository.root(), &["switch", "--quiet", "main"]);
    (repository, topic)
}

#[test]
fn a_tag_is_a_name_alone_or_carries_its_message() {
    let scratch = Scratch::new("tag");
    let (repository, topic) = with_topic(&scratch);
    let root = repository.root();
    scratch.raw(root, &["config", "tag.gpgSign", "true"]);
    assert_eq!(repository.one_commit(&topic).tag("v1", None).unwrap(), Tagged::Made);
    assert_eq!(scratch.raw(root, &["cat-file", "-t", "v1"]).trim(), "commit");
    assert_eq!(repository.resolve("v1").unwrap(), Some(topic.clone()));
    scratch.raw(root, &["config", "tag.gpgSign", "false"]);
    let message = "First release\n\n#12 is in it";
    assert_eq!(
        repository.one_commit(&topic).tag("v2/final", Some(message)).unwrap(),
        Tagged::Made
    );
    assert_eq!(scratch.raw(root, &["cat-file", "-t", "v2/final"]).trim(), "tag");
    let told = scratch.raw(root, &["for-each-ref", "--format=%(contents)", "refs/tags/v2/final"]);
    assert_eq!(told.trim(), message);
    assert_eq!(repository.resolve("v2/final").unwrap(), Some(topic));
}

#[test]
fn a_message_that_reads_like_a_path_reaches_a_server_as_it_is() {
    let scratch = Scratch::new("tag-there");
    let (repository, topic) = with_topic(&scratch);
    let copy = scratch.path("copy");
    std::fs::create_dir_all(&copy).unwrap();
    let git = scratch.git().there(Arc::new(There {
        map: PathMap::new(&copy, repository.root()),
        env: scratch.environment(),
    }));
    let there = git.discover(&copy, Policy::Trusted).unwrap();
    let message = copy.join("release").display().to_string();
    assert_eq!(
        there.one_commit(&topic).tag("v1", Some(&message)).unwrap(),
        Tagged::Made
    );
    let told = scratch.raw(
        repository.root(),
        &["for-each-ref", "--format=%(contents)", "refs/tags/v1"],
    );
    assert_eq!(told.trim(), message);

    there.merge_branch("topic", &message).unwrap();
    let told = scratch.raw(repository.root(), &["log", "-1", "--format=%B"]);
    assert_eq!(told.trim(), message);

    write(repository.root(), "a.txt", "changed\n");
    let options = StashOptions {
        message: message.clone(),
        ..StashOptions::default()
    };
    assert!(there.stashes().push(&options).unwrap());
    let told = scratch.raw(repository.root(), &["stash", "list", "--format=%gs"]);
    assert_eq!(told.trim(), format!("On main: {message}"));
}

#[test]
fn a_tag_that_is_there_stays_and_a_name_git_refuses_makes_none() {
    let scratch = Scratch::new("tag-refused");
    let (repository, topic) = with_topic(&scratch);
    let head = repository.head().unwrap().unwrap();
    repository.one_commit(&head).tag("v1", None).unwrap();
    assert_eq!(repository.one_commit(&topic).tag("v1", None).unwrap(), Tagged::Taken);
    assert_eq!(repository.resolve("v1").unwrap(), Some(head));
    for name in ["", "-d", "a b", "a..b", "x.lock"] {
        assert_eq!(
            repository.one_commit(&topic).tag(name, None).unwrap(),
            Tagged::InvalidName,
            "{name:?}"
        );
    }
}

#[test]
fn a_picked_commit_lands_on_the_branch_once() {
    let scratch = Scratch::new("pick");
    let (repository, topic) = with_topic(&scratch);
    commit(&repository, "a.txt", "main\n", "main work");
    write(repository.root(), "a.txt", "not staged\n");
    assert_eq!(repository.one_commit(&topic).cherry_pick().unwrap(), Picked::Committed);
    assert_eq!(repository.log(1).unwrap()[0].subject, "add b");
    assert_eq!(read(repository.root(), "b.txt"), "b\n");
    let after = repository.head().unwrap();
    assert_eq!(repository.one_commit(&topic).cherry_pick().unwrap(), Picked::Nothing);
    assert_eq!(repository.head().unwrap(), after);
    assert_eq!(repository.operation().unwrap(), None, "nothing waits");
    assert_eq!(
        read(repository.root(), "a.txt"),
        "not staged\n",
        "changes beside it stay"
    );
}

#[test]
fn a_reverted_commit_is_undone_once() {
    let scratch = Scratch::new("revert-one");
    let (repository, _) = with_topic(&scratch);
    let added = commit(&repository, "c.txt", "c\n", "add c");
    assert_eq!(repository.one_commit(&added).revert().unwrap(), Picked::Committed);
    assert!(repository.log(1).unwrap()[0].subject.contains("add c"));
    assert!(!repository.root().join("c.txt").exists());
    let after = repository.head().unwrap();
    assert_eq!(repository.one_commit(&added).revert().unwrap(), Picked::Nothing);
    assert_eq!(repository.head().unwrap(), after);
    assert_eq!(repository.operation().unwrap(), None);
}

#[test]
fn a_pick_and_a_revert_stop_at_conflicts_and_refuse_to_overwrite_changes() {
    let scratch = Scratch::new("pick-conflict");
    let repository = scratch.repository("r", &[("a.txt", "base\n")]);
    let root = repository.root();
    scratch.raw(root, &["switch", "--quiet", "-c", "topic"]);
    let topic = commit(&repository, "a.txt", "topic\n", "topic");
    scratch.raw(root, &["switch", "--quiet", "main"]);
    let one = commit(&repository, "a.txt", "one\n", "one");
    commit(&repository, "a.txt", "two\n", "two");
    let before = repository.head().unwrap();
    let paths = |result: ide_git::Result<Picked>| match result {
        Err(Error::Conflicts { paths, .. }) => paths,
        other => panic!("{other:?}"),
    };

    write(root, "a.txt", "mine\n");
    assert!(matches!(
        repository.one_commit(&topic).cherry_pick(),
        Err(Error::LocalChanges { .. })
    ));
    assert_eq!(read(root, "a.txt"), "mine\n");
    scratch.raw(root, &["restore", "a.txt"]);

    assert_eq!(
        paths(repository.one_commit(&topic).cherry_pick()),
        [PathBuf::from("a.txt")]
    );
    assert_eq!(repository.operation().unwrap(), Some(Operation::CherryPick));
    repository.destructive().abort_operation().unwrap();
    assert_eq!(paths(repository.one_commit(&one).revert()), [PathBuf::from("a.txt")]);
    assert_eq!(repository.operation().unwrap(), Some(Operation::Revert));
    repository.destructive().abort_operation().unwrap();
    assert_eq!(repository.head().unwrap(), before);
}
