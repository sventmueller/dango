//! Hooks that git takes from its configuration instead of a hooks folder: they run for the user's own commits, and
//! never in an untrusted folder, for the orchestrator or for a checkpoint, with every git on this Mac.

#![expect(clippy::unwrap_used, reason = "test helpers, which allow-unwrap-in-tests misses")]

#[expect(dead_code, reason = "each test file uses a different part of the helpers")]
mod common;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{Scratch, write};
use ide_git::{CheckpointThread, Checkpoints, CommitOptions, Git, Policy};
use ide_process::Supervisor;

/// A repository with a hook in the user's global file, in its own configuration, in a file that one includes and in its
/// `config.worktree`, each leaving a file named after itself in `marks`.
struct Setup {
    root: PathBuf,
    marks: PathBuf,
    environment: Vec<(String, String)>,
    git: Git,
    scratch: Scratch,
}

/// The folder of each git on this Mac: Apple's, and Homebrew's where there is one, which switch hooks off differently.
fn git_folders() -> Vec<&'static str> {
    ["/usr/bin", "/opt/homebrew/bin", "/usr/local/bin"]
        .into_iter()
        .filter(|folder| Path::new(folder).join("git").is_file())
        .collect()
}

/// The configuration of a hook `name` that marks each commit and each changed ref.
fn hook(name: &str, marks: &Path) -> String {
    format!(
        "[hook \"{name}\"]\n\tcommand = \"touch '{}'; cat >/dev/null; true\"\n\tevent = pre-commit\n\tevent = reference-transaction\n",
        marks.join(name).display()
    )
}

impl Setup {
    fn new(name: &str, folder: &str) -> Setup {
        let scratch = Scratch::new(name);
        let root = scratch.repository("r", &[("a.txt", "a\n")]).root().to_path_buf();
        let (marks, global) = (scratch.path("marks"), scratch.path("global"));
        std::fs::create_dir_all(&marks).unwrap();
        std::fs::write(&global, hook("global=x", &marks)).unwrap();
        let git = root.join(".git");
        let mut config = std::fs::read_to_string(git.join("config")).unwrap();
        config.push_str(&hook("Repo.Hook", &marks));
        config.push_str("[include]\n\tpath = more.conf\n[extensions]\n\tworktreeConfig = true\n");
        std::fs::write(git.join("config"), config).unwrap();
        std::fs::write(git.join("more.conf"), hook("included", &marks)).unwrap();
        std::fs::write(git.join("config.worktree"), hook("worktree", &marks)).unwrap();
        let mut environment = scratch.environment();
        for (name, value) in &mut environment {
            match name.as_str() {
                "GIT_CONFIG_GLOBAL" => *value = global.to_string_lossy().into_owned(),
                "PATH" => *value = format!("{folder}:{value}"),
                _ => {}
            }
        }
        Setup {
            git: Git::new(&Supervisor::new(), environment.clone()),
            root,
            marks,
            environment,
            scratch,
        }
    }

    /// The hooks that ran, in order of their names.
    fn ran(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.marks)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// Whether the git is 2.54 or later, which runs hooks from its configuration.
    fn knows_configured_hooks(&self) -> bool {
        let version = self.git.version().unwrap();
        let mut numbers = version
            .split_whitespace()
            .nth(2)
            .unwrap()
            .split('.')
            .map(|number| number.parse::<u32>().unwrap_or(0));
        (numbers.next().unwrap(), numbers.next().unwrap_or(0)) >= (2, 54)
    }
}

#[test]
fn they_run_for_the_user_and_never_in_an_untrusted_folder() {
    for folder in git_folders() {
        let setup = Setup::new("configured-untrusted", folder);
        write(&setup.root, "a.txt", "b\n");
        let untrusted = setup.git.discover(&setup.root, Policy::Untrusted).unwrap();
        untrusted.stage(&["a.txt"]).unwrap();
        untrusted.commit("untrusted", CommitOptions::default()).unwrap();
        assert_eq!(setup.ran(), Vec::<String>::new(), "{folder}");

        write(&setup.root, "a.txt", "c\n");
        let trusted = setup.git.discover(&setup.root, Policy::Trusted).unwrap();
        trusted.stage(&["a.txt"]).unwrap();
        trusted.commit("trusted", CommitOptions::default()).unwrap();
        if setup.knows_configured_hooks() {
            assert_eq!(
                setup.ran(),
                ["Repo.Hook", "global=x", "included", "worktree"],
                "{folder}"
            );
        }
    }
}

#[test]
fn they_never_run_for_the_orchestrator() {
    for folder in git_folders() {
        let setup = Setup::new("configured-unattended", folder);
        let deadline = Instant::now() + Duration::from_secs(120);
        let unattended = setup
            .git
            .discover(&setup.root, Policy::Trusted)
            .unwrap()
            .unattended(setup.environment.clone(), deadline);
        write(&setup.root, "a.txt", "b\n");
        unattended.stage(&["a.txt"]).unwrap();
        unattended.commit("orchestrator", CommitOptions::default()).unwrap();
        let added = unattended
            .add_worktree(&setup.scratch.path("wt"), "order/x", None)
            .unwrap();
        write(added.root(), "w.txt", "w\n");
        added.stage(&["w.txt"]).unwrap();
        added.commit("in the worktree", CommitOptions::default()).unwrap();
        unattended.merge_branch("order/x", "Merge branch 'order/x'").unwrap();
        assert_eq!(setup.ran(), Vec::<String>::new(), "{folder}");
    }
}

#[test]
fn they_never_run_for_a_checkpoint() {
    for folder in git_folders() {
        let setup = Setup::new("configured-checkpoint", folder);
        let trusted = setup.git.discover(&setup.root, Policy::Trusted).unwrap();
        let checkpoints = Checkpoints::for_repository(&trusted);
        write(&setup.root, "a.txt", "b\n");
        let thread = CheckpointThread::new("thread-1").unwrap();
        let taken = checkpoints.create(&thread, "prompt", &[]).unwrap().checkpoint;
        write(&setup.root, "a.txt", "c\n");
        checkpoints.finish(&taken).unwrap();
        assert_eq!(setup.ran(), Vec::<String>::new(), "{folder}");
    }
}
