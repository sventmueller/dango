//! Putting a release's Cask into the tap, with a shell that stands in for git, gh and brew.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::*;
use crate::shell::fake::{Answer, Fake, scratch};

const SHA: &str = "4714098d4ee2ff3e49c32d9c109052556edbd4fdde1e6e0ab3d5726dc63872c3";
const INTEL_SHA: &str = "91b2c7c3a1a4d1c36f0f4a4c8a4b1f7f6fdc9bb1c1de0e1a3a5f1c1a4cbb7d20";
const ORIGIN: &str = "https://github.com/sventmueller/homebrew-tap.git";

/// A dist folder with the Cask of 1.2.3 and an empty tap beside it.
fn prepared(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let dir = scratch(name);
    let (dist, tap) = (dir.join("dist"), dir.join("homebrew-tap"));
    std::fs::create_dir_all(&dist).unwrap();
    std::fs::create_dir_all(tap.join("Casks")).unwrap();
    std::fs::write(dist.join(cask::file_name()), cask_text("1.2.3", SHA)).unwrap();
    (dir, dist, tap)
}

fn cask_text(version: &str, sha256: &str) -> String {
    cask::cask(&cask::Release {
        version,
        arm: sha256,
        intel: INTEL_SHA,
        releases: "https://h.example/releases",
        homepage: "https://h.example/",
    })
}

/// `digest` is what GitHub serves for the image for Apple Silicon, `status` what `git status` reports and `style` brew's exit code.
fn stand_in(digest: String, status: &'static str, style: i32) -> impl FnMut(&Command, &str) -> Answer {
    move |_: &Command, line: &str| {
        if line.starts_with("gh release view") {
            let intel = line.contains("x86_64");
            (
                0,
                if intel {
                    format!("sha256:{INTEL_SHA}\n")
                } else {
                    format!("{digest}\n")
                },
            )
        } else if line.ends_with(" remote get-url origin") {
            (0, format!("{ORIGIN}\n"))
        } else if line.contains(" status --porcelain") {
            (0, status.to_string())
        } else if line.starts_with("brew style") {
            (style, String::new())
        } else {
            (0, String::new())
        }
    }
}

fn served() -> String {
    format!("sha256:{SHA}")
}

fn wrote(tap: &Path) -> Option<String> {
    std::fs::read_to_string(tap.join("Casks").join(cask::file_name())).ok()
}

fn committed_or_pushed(commands: &[String]) -> bool {
    commands
        .iter()
        .any(|line| line.contains(" commit ") || line.contains(" push "))
}

#[test]
fn the_published_cask_goes_into_the_tap_checked_and_pushed() {
    let (dir, dist, tap) = prepared("tap-update");
    let mut sh = Fake::new(stand_in(served(), "", 0));
    update(&mut sh, &Git::at(&tap), &dist, "1.2.3").unwrap();
    assert_eq!(wrote(&tap), Some(cask_text("1.2.3", SHA)));
    let at = |part: &str| sh.commands.iter().position(|line| line.contains(part));
    let (pull, style, commit, push) = (
        at(" pull --ff-only"),
        at("brew style"),
        at(" commit --quiet -m Dango 1.2.3"),
        at(" push --quiet origin main"),
    );
    assert!(
        pull.is_some() && style.is_some() && commit.is_some() && push.is_some(),
        "{:?}",
        sh.commands
    );
    assert!(pull < style && style < commit && commit < push);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_cask_whose_checksum_github_does_not_serve_is_refused() {
    let (dir, dist, tap) = prepared("tap-checksum");
    let mut sh = Fake::new(stand_in("sha256:0000".into(), "", 0));
    let refused = update(&mut sh, &Git::at(&tap), &dist, "1.2.3").unwrap_err();
    assert!(refused.contains("GitHub serves sha256:0000"), "{refused}");
    assert_eq!(wrote(&tap), None);
    assert!(!committed_or_pushed(&sh.commands));

    let swapped = cask_text("1.2.3", SHA).replace(INTEL_SHA, SHA);
    std::fs::write(dist.join(cask::file_name()), swapped).unwrap();
    let mut sh = Fake::new(stand_in(served(), "", 0));
    let refused = update(&mut sh, &Git::at(&tap), &dist, "1.2.3").unwrap_err();
    assert!(refused.contains("-x86_64.dmg"), "{refused}");
    assert_eq!(wrote(&tap), None);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_cask_of_another_version_or_a_tap_with_changes_of_its_own_is_left_alone() {
    let (dir, dist, tap) = prepared("tap-refused");
    let mut sh = Fake::new(stand_in(served(), "", 0));
    let other = update(&mut sh, &Git::at(&tap), &dist, "1.2.4").unwrap_err();
    assert!(other.contains("not 1.2.4"), "{other}");
    let mut sh = Fake::new(stand_in(served(), " M Casks/splat.rb\n", 0));
    let changed = update(&mut sh, &Git::at(&tap), &dist, "1.2.3").unwrap_err();
    assert!(changed.contains("changes of its own"), "{changed}");
    assert_eq!(wrote(&tap), None);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_tap_that_serves_the_version_already_gets_no_second_commit() {
    let (dir, dist, tap) = prepared("tap-same");
    std::fs::write(tap.join("Casks").join(cask::file_name()), cask_text("1.2.3", SHA)).unwrap();
    let mut sh = Fake::new(stand_in(served(), "", 0));
    update(&mut sh, &Git::at(&tap), &dist, "1.2.3").unwrap();
    assert!(!committed_or_pushed(&sh.commands));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_cask_brew_finds_fault_with_is_taken_back_and_not_pushed() {
    let (dir, dist, tap) = prepared("tap-style");
    let mut sh = Fake::new(stand_in(served(), "", 1));
    assert!(update(&mut sh, &Git::at(&tap), &dist, "1.2.3").is_err());
    assert!(
        sh.commands
            .iter()
            .any(|line| line.ends_with(" checkout -- Casks/dango.rb"))
    );
    assert!(!committed_or_pushed(&sh.commands));
    std::fs::remove_dir_all(dir).unwrap();
}
