//! What a deploy that was disturbed or cut short leaves behind, and how the next one goes on.

use super::tests::{Mixed, app, github_of, notarized, with_siblings, write_release};
use super::*;

#[test]
fn the_iphone_app_is_not_built_from_a_tree_that_changed_after_publishing() {
    let (dir, git, prepared) = notarized("deploy-phone-changed");
    let dist = dir.join("dist");
    let edited = git.dir().join("a.txt");
    let mut github = github_of(dist.clone(), 0);
    let mut sh = Mixed {
        commands: Vec::new(),
        answer: move |line: &str| {
            if line.starts_with("gh release edit v0.1.1") {
                files::write(&edited, "work of another session\n").unwrap();
            }
            github(line)
        },
    };
    let error = ship(&mut sh, &git, &dist, prepared, &app()).unwrap_err();
    assert!(error.contains("TestFlight did not get its iPhone app"), "{error}");
    assert!(
        !sh.commands.iter().any(|c| c == "cargo xtask companion --testflight"),
        "{:?}",
        sh.commands
    );
    files::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_change_during_the_notarization_does_not_keep_the_version_bump() {
    let (dir, git) = with_siblings("deploy-changed-meanwhile");
    let dist = dir.join("dist");
    let mut sh = Mixed {
        commands: Vec::new(),
        answer: github_of(dist.clone(), 0),
    };
    let mut notarize = || {
        write_release(&dist)?;
        files::write(git.dir().join("a.txt"), "work of another session\n")
    };
    let error = deploy_in(&mut sh, &git, &dist, (false, false), false, &mut notarize).unwrap_err();
    assert!(error.contains("changed while notarizing"), "{error}");
    assert_eq!(versions::read(git.dir()).unwrap(), "0.1.0");
    assert_eq!(
        git.output(&mut System, &["status", "--porcelain"]).unwrap(),
        " M a.txt\n",
        "the other session's change stays, the bump does not"
    );
    files::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_deploy_that_ended_right_after_publishing_is_finished_by_the_next_one() {
    let (dir, git, prepared) = notarized("deploy-resume-published");
    let dist = dir.join("dist");
    let fp = prepared.fingerprint.clone();
    let mut github = github_of(dist.clone(), 0);
    let mut cut = Mixed {
        commands: Vec::new(),
        answer: move |line: &str| {
            if line.starts_with("gh release edit v0.1.1") {
                (1, String::new())
            } else {
                github(line)
            }
        },
    };
    ship(&mut cut, &git, &dist, prepared, &app()).unwrap_err();
    assert!(dist.join(MANIFEST).exists());

    let head = git.output(&mut System, &["rev-parse", "HEAD"]).unwrap();
    let resumed = pending(&dist, &fp, head.trim(), "0.1.1").unwrap().unwrap();
    let mut github = github_of(dist.clone(), 0);
    let mut sh = Mixed {
        commands: Vec::new(),
        answer: move |line: &str| {
            if line.starts_with("gh release list") {
                return (0, "false\n".into());
            }
            let (code, printed) = github(line);
            (code, printed.replacen("true\n", "false\n", 1))
        },
    };
    let error = ship(&mut sh, &git, &dist, resumed, &app()).unwrap_err();
    assert!(
        error.starts_with("v0.1.1 is published, but the tap still serves"),
        "{error}"
    );
    assert!(!sh.commands.iter().any(|c| c.starts_with("gh release upload")));
    assert_eq!(sh.commands.last().unwrap(), "cargo xtask companion --testflight");
    assert!(!dist.join(MANIFEST).exists());
    files::remove_dir_all(&dir).unwrap();
}

#[test]
fn only_a_published_release_leaves_the_feed_new_notes_are_compared_with() {
    let (dir, git) = with_siblings("deploy-published-feed");
    let dist = dir.join("dist");
    let mut sh = Mixed {
        commands: Vec::new(),
        answer: github_of(dist.clone(), 0),
    };
    let mut disturbed = || {
        write_release(&dist)?;
        files::write(git.dir().join("a.txt"), "changed meanwhile\n")
    };
    let error = deploy_in(&mut sh, &git, &dist, (false, false), false, &mut disturbed).unwrap_err();
    assert!(error.contains("changed while notarizing"), "{error}");
    assert!(dist.join(updates::FEED).exists());
    assert!(
        !dist.join(updates::PUBLISHED_FEED).exists(),
        "a deploy that published nothing is no release before"
    );

    git.output(
        &mut System,
        &["restore", "--source=HEAD", "--staged", "--worktree", "--", "."],
    )
    .unwrap();
    let mut notarize = || write_release(&dist);
    let error = deploy_in(&mut sh, &git, &dist, (false, false), false, &mut notarize).unwrap_err();
    assert!(error.starts_with("v0.1.1 is published, but the tap"), "{error}");
    assert_eq!(
        files::read(dist.join(updates::PUBLISHED_FEED)).unwrap(),
        files::read(dist.join(updates::FEED)).unwrap()
    );
    files::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_bump_beside_other_changes_of_its_file_stays_and_is_named() {
    let (dir, git) = with_siblings("deploy-bump-stays");
    let dist = dir.join("dist");
    let mut sh = Mixed {
        commands: Vec::new(),
        answer: github_of(dist.clone(), 0),
    };
    let manifest = git.dir().join(versions::MANIFEST);
    let mut notarize = || {
        write_release(&dist)?;
        files::write(&manifest, files::read_to_string(&manifest)? + "# another session\n")
    };
    let error = deploy_in(&mut sh, &git, &dist, (false, false), false, &mut notarize).unwrap_err();
    assert!(
        error.starts_with("the source changed while notarizing")
            && error.contains("version 0.1.1 stays")
            && error.contains(versions::MANIFEST),
        "{error}"
    );
    assert_eq!(
        git.output(&mut System, &["status", "--porcelain"]).unwrap(),
        " M Cargo.toml\n",
        "the lock file holds nothing but the bump, which goes"
    );
    files::remove_dir_all(&dir).unwrap();
}
