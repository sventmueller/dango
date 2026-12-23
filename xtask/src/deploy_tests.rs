//! Recovery and publication boundaries without Apple or GitHub.

use super::*;
use std::os::unix::process::ExitStatusExt;
use std::process::{ExitStatus, Output};

use crate::shell::fake::{Fake, line, scratch};

fn prepared_repository(name: &str) -> (std::path::PathBuf, Git, Deployment) {
    let (dir, git) = seal::tests::repository(name);
    let fp = seal::fingerprint(&mut System, &git, seal::Content::Head).unwrap();
    let prepared = Deployment {
        version: "0.1.1".into(),
        source_commit: git.output(&mut System, &["rev-parse", "HEAD"]).unwrap().trim().into(),
        commit: String::new(),
        fingerprint: fp,
        files: BTreeMap::new(),
        siblings: BTreeMap::new(),
    };
    (dir, git, prepared)
}

fn app() -> BTreeSet<String> {
    ["app".to_string()].into()
}

#[test]
fn an_interrupted_bump_is_undone_and_nothing_else() {
    let (dir, git, _) = prepared_repository("deploy-undo-bump");
    assert!(
        !undo_bump(&mut System, &git).unwrap(),
        "a clean tree has nothing to undo"
    );
    versions::bump(git.dir(), &app(), "0.1.1").unwrap();
    assert!(undo_bump(&mut System, &git).unwrap());
    assert_eq!(versions::read(git.dir()).unwrap(), "0.1.0");
    assert!(git.output(&mut System, &["status", "--porcelain"]).unwrap().is_empty());
    versions::bump(git.dir(), &app(), "0.1.1").unwrap();
    files::write(
        git.dir().join("Cargo.toml"),
        format!("{}# edited\n", seal::tests::MANIFEST.replace("0.1.0", "0.1.1")),
    )
    .unwrap();
    assert!(
        !undo_bump(&mut System, &git).unwrap(),
        "an edit beside the version stays"
    );
    files::write(git.dir().join("Cargo.toml"), seal::tests::MANIFEST).unwrap();
    files::write(git.dir().join("a.txt"), "changed\n").unwrap();
    assert!(
        !undo_bump(&mut System, &git).unwrap(),
        "a change elsewhere keeps the bump too"
    );
    files::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_version_commit_keeps_the_fingerprint_and_a_retry_never_bumps_it_again() {
    let (dir, git, mut prepared) = prepared_repository("deploy-version-commit");
    commit_version(&mut System, &git, &mut prepared, &app()).unwrap();
    let committed = prepared.commit.clone();
    assert_ne!(committed, prepared.source_commit);
    assert_eq!(versions::read(git.dir()).unwrap(), "0.1.1");
    assert!(
        files::read_to_string(git.dir().join("Cargo.lock"))
            .unwrap()
            .contains("version = \"0.1.1\"")
    );
    assert_eq!(
        git.output(&mut System, &["diff", "--name-only", "HEAD^", "HEAD"])
            .unwrap(),
        "Cargo.lock\nCargo.toml\n"
    );
    assert_eq!(seal::ready(&mut System, &git).unwrap(), prepared.fingerprint);
    commit_version(&mut System, &git, &mut prepared, &app()).unwrap();
    assert_eq!(prepared.commit, committed);
    assert!(
        git.output(&mut System, &["ls-remote", "origin"]).unwrap().is_empty(),
        "committing the version pushes nothing"
    );
    files::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_failed_version_commit_restores_the_clean_source_for_a_retry() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, git, mut prepared) = prepared_repository("deploy-failed-commit");
    let hook = git.dir().join(".git/hooks/pre-commit");
    files::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(commit_version(&mut System, &git, &mut prepared, &app()).is_err());
    assert_eq!(
        git.output(&mut System, &["rev-parse", "HEAD"]).unwrap().trim(),
        prepared.source_commit
    );
    assert_eq!(versions::read(git.dir()).unwrap(), "0.1.0");
    assert_eq!(seal::ready(&mut System, &git).unwrap(), prepared.fingerprint);
    files::remove_file(&hook).unwrap();
    commit_version(&mut System, &git, &mut prepared, &app()).unwrap();
    files::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_version_tag_is_reused_only_for_the_same_commit() {
    let (dir, git, mut prepared) = prepared_repository("deploy-tags");
    commit_version(&mut System, &git, &mut prepared, &app()).unwrap();
    ensure_tag(&mut System, &git, "v0.1.1", &prepared.commit).unwrap();
    ensure_tag(&mut System, &git, "v0.1.1", &prepared.commit).unwrap();
    assert!(ensure_tag(&mut System, &git, "v0.1.1", &prepared.source_commit).is_err());
    files::remove_dir_all(&dir).unwrap();
}

fn deltas() -> Vec<String> {
    vec!["0.1.2".into(), "0.1.1".into()]
}

fn deployment() -> Deployment {
    Deployment {
        version: "0.1.3".into(),
        source_commit: "source".into(),
        commit: "release".into(),
        fingerprint: "green".into(),
        files: assets("0.1.3", &deltas())
            .into_iter()
            .map(|name| (name, "digest".into()))
            .collect(),
        siblings: BTreeMap::new(),
    }
}

#[test]
fn interrupted_uploads_resume_the_same_version_only_for_the_same_content() {
    let dir = scratch("deploy-resume");
    deployment().save(&dir).unwrap();
    assert!(pending(&dir, "green", "source", "0.1.2").unwrap().is_some());
    assert!(pending(&dir, "green", "release", "0.1.3").unwrap().is_some());
    assert!(pending(&dir, "different", "release", "0.1.3").is_err());
    assert!(pending(&dir, "green", "another-commit", "0.1.3").is_err());
    assert!(pending(&dir, "green", "source", "0.1.1").is_err());
    files::remove_dir_all(&dir).unwrap();
}

#[test]
fn changed_or_missing_assets_stop_a_resumed_deploy() {
    let mut sh = Fake::new(|_: &Command, _: &str| (0, "digest  file\n".into()));
    deployment().verify(&mut sh, Path::new("/dist")).unwrap();
    let mut changed = Fake::new(|_: &Command, _: &str| (0, "changed  file\n".into()));
    assert!(
        deployment()
            .verify(&mut changed, Path::new("/dist"))
            .unwrap_err()
            .contains("changed after notarization")
    );
    let mut incomplete = deployment();
    incomplete.files.remove("Dango.dmg");
    assert!(incomplete.verify(&mut sh, Path::new("/dist")).is_err());
    let mut stray = deployment();
    stray.files.insert("notes.txt".into(), "digest".into());
    assert!(stray.verify(&mut sh, Path::new("/dist")).is_err());
}

#[test]
fn the_deltas_are_the_files_that_patch_up_to_the_version() {
    let mut deltas = deployment().deltas();
    deltas.sort();
    assert_eq!(deltas, ["0.1.1", "0.1.2"]);
    assert!(assets("0.1.3", &[]).iter().all(|file| !file.ends_with(".delta")));
}

#[test]
fn staging_uploads_every_file_into_a_draft_and_never_publishes_it() {
    let mut sh = Fake::new(|_: &Command, _: &str| (0, String::new()));
    stage(&mut sh, Path::new("/dist"), &deployment()).unwrap();
    assert!(sh.commands[1].contains("--draft --target main"));
    let upload = sh.commands.last().unwrap();
    for file in assets("0.1.3", &deltas()).into_iter().chain([MANIFEST.into()]) {
        assert!(upload.contains(&format!("/dist/{file}")), "{upload}");
    }
    assert!(
        !sh.commands
            .iter()
            .any(|c| c.contains("--draft=false") || c.contains("git push"))
    );
}

#[test]
fn a_published_release_is_never_overwritten_and_a_failed_upload_stops() {
    let mut published = Fake::new(|_: &Command, _: &str| (0, "false\n".into()));
    assert!(
        stage(&mut published, Path::new("/dist"), &deployment())
            .unwrap_err()
            .contains("already published")
    );
    assert_eq!(published.commands.len(), 1);
    let mut failed = Fake::new(|_: &Command, line: &str| {
        if line.contains("release upload") {
            (1, String::new())
        } else {
            (0, "true\n".into())
        }
    });
    assert!(stage(&mut failed, Path::new("/dist"), &deployment()).is_err());
    assert_eq!(failed.commands.len(), 2, "the existing draft is reused");
}

fn github(
    main: &'static str,
    draft: &'static str,
    changed: Option<&'static str>,
) -> impl FnMut(&Command, &str) -> (i32, String) {
    move |_: &Command, line: &str| {
        if line.contains("ls-remote origin refs/heads/main") {
            (0, format!("{main}\trefs/heads/main\n"))
        } else if line.starts_with("shasum") {
            (0, "manifest  /dist/deployment.json\n".into())
        } else if line.contains("release view") {
            let files = assets("0.1.3", &deltas()).into_iter().map(|file| {
                let digest = if Some(file.as_str()) == changed {
                    "other"
                } else {
                    "digest"
                };
                format!("sha256:{digest} {file}\n")
            });
            (
                0,
                format!("{draft}\n{}sha256:manifest {MANIFEST}\n", files.collect::<String>()),
            )
        } else {
            (0, String::new())
        }
    }
}

#[test]
fn publishing_needs_the_release_commit_on_origin_and_every_notarized_file_in_the_draft() {
    let git = Git::at(Path::new("/repo"));
    let mut sh = Fake::new(github("release", "true", None));
    publish(&mut sh, &git, Path::new("/dist"), &deployment()).unwrap();
    let edit = sh.commands.last().unwrap();
    assert!(
        edit.contains("release edit v0.1.3") && edit.contains("--target release --draft=false --latest"),
        "{edit}"
    );
    for (main, draft, changed, refusal) in [
        ("newer", "true", None, "not the release commit"),
        ("release", "true", Some("appcast.xml"), "differ from the notarized ones"),
        ("release", "false", None, "no longer a draft"),
    ] {
        let mut sh = Fake::new(github(main, draft, changed));
        let error = publish(&mut sh, &git, Path::new("/dist"), &deployment()).unwrap_err();
        assert!(error.contains(refusal), "{error}");
        assert!(!sh.commands.iter().any(|c| c.contains("release edit")));
    }
}

#[test]
fn only_a_feed_that_offers_the_signed_image_and_deltas_of_the_version_passes() {
    let dir = scratch("deploy-feed");
    files::write(dir.join("Dango.dmg"), [0u8; 42]).unwrap();
    for (from, length) in [("0.1.2", 7), ("0.1.1", 9)] {
        files::write(dir.join(updates::delta_name(from, "0.1.3")), vec![0u8; length]).unwrap();
    }
    let feed = |version: &str, signature: &str, length: u64, deltas: &[(&str, u64)]| {
        let url = updates::image_url(updates::RELEASES, "0.1.3");
        let mut feed = format!(
            "<sparkle:version>{version}</sparkle:version>\n<enclosure url=\"{url}\" sparkle:edSignature=\"{signature}\" \
             length=\"{length}\" type=\"application/octet-stream\"/>\n"
        );
        for (from, length) in deltas {
            feed.push_str(&format!(
                "<enclosure url=\"{}\" sparkle:deltaFrom=\"{from}\" sparkle:edSignature=\"ZA==\" length=\"{length}\" \
                 type=\"application/octet-stream\"/>\n",
                updates::delta_url(updates::RELEASES, from, "0.1.3")
            ));
        }
        feed
    };
    let both = [("0.1.2", 7), ("0.1.1", 9)];
    files::write(dir.join(updates::FEED), feed("0.1.3", "c2ln", 42, &both)).unwrap();
    deployment().check_feed(&dir).unwrap();
    for wrong in [
        feed("0.1.2", "c2ln", 42, &both),
        feed("0.1.3", "DRY-RUN-NOT-SIGNED", 42, &both),
        feed("0.1.3", "c2ln", 41, &both),
        feed("0.1.3", "c2ln", 42, &both[..1]),
        feed("0.1.3", "c2ln", 42, &[("0.1.2", 7), ("0.1.1", 8)]),
        feed("0.1.3", "c2ln", 42, &[("0.1.2", 7), ("0.1.1", 9), ("0.1.0", 5)]),
    ] {
        files::write(dir.join(updates::FEED), wrong).unwrap();
        assert!(deployment().check_feed(&dir).is_err());
    }
    let mut without = deployment();
    without.files.retain(|file, _| !file.ends_with(".delta"));
    files::write(dir.join(updates::FEED), feed("0.1.3", "c2ln", 42, &[])).unwrap();
    without.check_feed(&dir).unwrap();
    files::remove_dir_all(&dir).unwrap();
}

#[test]
fn origin_must_be_the_products_repository_with_write_access_and_nothing_newer() {
    let git = Git::at(Path::new("/repo"));
    let answers = |origin: &'static str, access: &'static str, ancestor: i32| {
        move |_: &Command, line: &str| match line {
            "git -C /repo remote get-url origin" => (0, format!("{origin}\n")),
            l if l.starts_with("gh api repos/") => (0, format!("{access}\n")),
            l if l.contains("merge-base") => (ancestor, String::new()),
            _ => (0, String::new()),
        }
    };
    let mut sh = Fake::new(answers("git@github.com:sventmueller/dango.git", "true", 0));
    check_origin(&mut sh, &git).unwrap();
    assert_eq!(
        sh.commands[1..],
        [
            format!("gh api repos/{REPOSITORY} --jq .permissions.push"),
            "git -C /repo fetch origin main".into(),
            "git -C /repo merge-base --is-ancestor FETCH_HEAD HEAD".into(),
        ]
    );
    let mut sh = Fake::new(answers("/elsewhere/dango.git", "true", 0));
    assert_eq!(
        check_origin(&mut sh, &git).unwrap_err(),
        format!("origin is /elsewhere/dango.git, expected {REPOSITORY}")
    );
    assert_eq!(sh.commands.len(), 1);
    let mut sh = Fake::new(answers("https://github.com/sventmueller/dango.git", "false", 0));
    assert_eq!(
        check_origin(&mut sh, &git).unwrap_err(),
        format!("gh has no write access to {REPOSITORY}")
    );
    assert!(!sh.commands.iter().any(|c| c.contains("fetch")));
    let mut sh = Fake::new(answers("https://github.com/sventmueller/dango.git", "true", 1));
    assert!(check_origin(&mut sh, &git).unwrap_err().contains("merge-base"));
}

#[test]
fn an_odd_draft_status_stops_the_staging() {
    let mut sh = Fake::new(|_: &Command, _: &str| (0, "maybe\n".into()));
    assert_eq!(
        stage(&mut sh, Path::new("/dist"), &deployment()).unwrap_err(),
        "unexpected draft status \"maybe\""
    );
    assert_eq!(sh.commands.len(), 1);
}

#[test]
fn a_version_committed_without_its_sha_saved_resumes() {
    let dir = scratch("deploy-resume-uncommitted");
    let mut saved = deployment();
    saved.commit = String::new();
    saved.save(&dir).unwrap();
    let resumed = pending(&dir, "green", "the-version-commit", "0.1.3").unwrap().unwrap();
    assert_eq!(resumed.version, "0.1.3");
    assert!(pending(&dir, "green", "the-version-commit", "0.1.2").is_err());
    assert!(
        pending(&scratch("deploy-resume-none"), "green", "source", "0.1.2")
            .unwrap()
            .is_none()
    );
    files::remove_dir_all(&dir).unwrap();
}

/// A shell that runs git, shasum and cargo metadata for real and has `answer` stand in for gh and the companion's
/// upload.
struct Mixed<F> {
    commands: Vec<String>,
    answer: F,
}

impl<F: FnMut(&str) -> (i32, String)> Mixed<F> {
    fn real(cmd: &Command) -> bool {
        let program = cmd.get_program();
        let github = [
            " remote get-url origin",
            " fetch origin main",
            " merge-base --is-ancestor FETCH_HEAD HEAD",
        ];
        if github.iter().any(|end| line(cmd).ends_with(end)) {
            return false;
        }
        program == "git" || program == "shasum" || cmd.get_args().next().is_some_and(|a| a == "metadata")
    }
}

impl<F: FnMut(&str) -> (i32, String)> Shell for Mixed<F> {
    fn status(&mut self, cmd: &mut Command) -> std::io::Result<ExitStatus> {
        self.output(cmd).map(|out| out.status)
    }

    fn output(&mut self, cmd: &mut Command) -> std::io::Result<Output> {
        self.commands.push(line(cmd));
        if Self::real(cmd) {
            return cmd.output();
        }
        let (code, printed) = (self.answer)(&line(cmd));
        Ok(Output {
            status: ExitStatus::from_raw(code << 8),
            stdout: printed.into_bytes(),
            stderr: Vec::new(),
        })
    }
}

/// What the notarized release of 0.1.1 leaves in `dist` before deploy copies its image to `Dango.dmg`.
fn write_release(dist: &Path) -> Result<(), String> {
    files::create_dir_all(dist)?;
    files::write(dist.join(updates::image_name("0.1.1")), [1u8; 42])?;
    files::write(dist.join("Dango-0.1.1.md"), "Notes.\n")?;
    files::write(dist.join(cask::file_name()), "cask \"dango\"\n")?;
    let url = updates::image_url(updates::RELEASES, "0.1.1");
    let feed = format!(
        "<sparkle:version>0.1.1</sparkle:version>\n<enclosure url=\"{url}\" sparkle:edSignature=\"c2ln\" length=\"42\" \
         type=\"application/octet-stream\"/>\n"
    );
    files::write(dist.join(updates::FEED), feed)
}

/// A repository prepared for 0.1.1 with its notarized files in `dist`, which a draft on GitHub holds once uploaded.
fn notarized(name: &str) -> (std::path::PathBuf, Git, Deployment) {
    let (dir, git, mut prepared) = prepared_repository(name);
    let dist = dir.join("dist");
    write_release(&dist).unwrap();
    files::write(dist.join("Dango.dmg"), [1u8; 42]).unwrap();
    for file in assets("0.1.1", &[]) {
        let digest = updates::sha256(&mut System, &dist.join(&file)).unwrap();
        prepared.files.insert(file, digest);
    }
    (dir, git, prepared)
}

/// What GitHub and the companion's upload answer: the draft holds what `dist` holds, the upload exits with `phone`.
fn github_of(dist: std::path::PathBuf, phone: i32) -> impl FnMut(&str) -> (i32, String) {
    move |line: &str| {
        if line.starts_with("gh release view v0.1.1") && line.contains("isDraft,assets") {
            let listed: String = assets("0.1.1", &[])
                .into_iter()
                .chain([MANIFEST.to_string()])
                .map(|file| {
                    format!(
                        "sha256:{} {file}\n",
                        updates::sha256(&mut System, &dist.join(&file)).unwrap()
                    )
                })
                .collect();
            (0, format!("true\n{listed}"))
        } else if line == "cargo xtask companion --testflight" {
            (phone, String::new())
        } else if line.ends_with(" remote get-url origin") {
            (0, "https://github.com/sventmueller/dango.git\n".into())
        } else if line.starts_with("gh api repos/") {
            (0, "true\n".into())
        } else {
            (0, String::new())
        }
    }
}

#[test]
fn shipping_commits_pushes_and_publishes_the_release_and_reports_the_tap_it_could_not_update() {
    let (dir, git, prepared) = notarized("deploy-ship");
    let dist = dir.join("dist");
    let mut sh = Mixed {
        commands: Vec::new(),
        answer: github_of(dist.clone(), 0),
    };
    let error = ship(&mut sh, &git, &dist, prepared, &app()).unwrap_err();
    assert!(
        error.starts_with("v0.1.1 is published, but the tap still serves the version before: ")
            && error.contains(&format!("{} names no version or checksum", cask::file_name()))
            && !error.contains("TestFlight"),
        "{error}"
    );
    let gh: Vec<&str> = sh
        .commands
        .iter()
        .map(String::as_str)
        .filter(|c| c.starts_with("gh "))
        .collect();
    assert!(
        gh[1].starts_with("gh release create v0.1.1") && gh[1].contains("--draft"),
        "{gh:?}"
    );
    assert!(gh[2].starts_with("gh release upload v0.1.1"), "{gh:?}");
    let commit = git.output(&mut System, &["rev-parse", "HEAD"]).unwrap();
    assert_eq!(
        gh.last().unwrap(),
        &format!(
            "gh release edit v0.1.1 --repo {REPOSITORY} --target {} --draft=false --latest",
            commit.trim()
        )
    );
    assert_eq!(sh.commands.last().unwrap(), "cargo xtask companion --testflight");
    let pushed = git.output(&mut System, &["ls-remote", "origin"]).unwrap();
    assert!(
        pushed.contains("refs/heads/main") && pushed.contains("refs/tags/v0.1.1"),
        "{pushed}"
    );
    assert!(pushed.starts_with(commit.trim()), "{pushed}");
    assert!(
        !dist.join(MANIFEST).exists(),
        "a finished deploy leaves no manifest to resume"
    );
    assert_eq!(versions::read(git.dir()).unwrap(), "0.1.1");
    files::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_failed_testflight_upload_after_publishing_names_both_steps_to_repeat() {
    let (dir, git, prepared) = notarized("deploy-ship-phone");
    let dist = dir.join("dist");
    let mut sh = Mixed {
        commands: Vec::new(),
        answer: github_of(dist.clone(), 1),
    };
    let error = ship(&mut sh, &git, &dist, prepared, &app()).unwrap_err();
    let (tap, phone) = error.split_once('\n').unwrap();
    assert!(tap.ends_with("cargo xtask tap repeats this step"), "{tap}");
    assert!(
        phone.starts_with("v0.1.1 is published, but TestFlight did not get its iPhone app: ")
            && phone.ends_with("cargo xtask companion --testflight repeats this step"),
        "{phone}"
    );
    files::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_feed_that_does_not_match_stops_shipping_before_anything_is_uploaded() {
    let (dir, git, prepared) = notarized("deploy-ship-feed");
    let dist = dir.join("dist");
    files::write(dist.join(updates::FEED), "DRY-RUN").unwrap();
    let mut sh = Mixed {
        commands: Vec::new(),
        answer: github_of(dist.clone(), 0),
    };
    let error = ship(&mut sh, &git, &dist, prepared, &app()).unwrap_err();
    assert!(error.starts_with("the update feed does not offer"), "{error}");
    assert!(!sh.commands.iter().any(|c| c.starts_with("gh ")));
    assert!(dist.join(MANIFEST).exists(), "the manifest stays for a resumed deploy");
    assert!(git.output(&mut System, &["ls-remote", "origin"]).unwrap().is_empty());
    files::remove_dir_all(&dir).unwrap();
}

/// The repository of `prepared_repository` with the siblings the release builds from, each pushed to an origin it
/// tracks.
fn with_siblings(name: &str) -> (std::path::PathBuf, Git) {
    let (dir, git, _) = prepared_repository(name);
    for sibling in seal::SIBLINGS {
        let origin = git.sibling(&format!("{sibling}-origin.git"));
        let checkout = git.sibling(sibling);
        files::create_dir_all(origin.dir()).unwrap();
        files::create_dir_all(checkout.dir()).unwrap();
        origin
            .output(&mut System, &["init", "--quiet", "--bare", "-b", "main"])
            .unwrap();
        checkout
            .output(&mut System, &["init", "--quiet", "-b", "main"])
            .unwrap();
        files::write(checkout.dir().join("lib.rs"), "fn a() {}\n").unwrap();
        checkout.output(&mut System, &["add", "--all"]).unwrap();
        checkout
            .output(&mut System, &["commit", "--quiet", "--no-gpg-sign", "-m", "first"])
            .unwrap();
        let url = origin.dir().display().to_string();
        checkout
            .output(&mut System, &["remote", "add", "origin", &url])
            .unwrap();
        checkout
            .output(&mut System, &["push", "--quiet", "-u", "origin", "main"])
            .unwrap();
    }
    speaking(&git, 6);
    git.output(&mut System, &["tag", "v0.1.0"]).unwrap();
    (dir, git)
}

/// Commits to `git` an `ide-wire-types` that speaks `protocol` alone, with its recorded messages, not released yet.
fn speaking(git: &Git, protocol: u32) {
    let wire = git.dir().join("crates/ide-wire-types/src");
    files::create_dir_all(&wire).unwrap();
    let numbers = format!("pub const PROTOCOL: u32 = {protocol};\npub const OLDEST_PROTOCOL: u32 = {protocol};\n");
    files::write(wire.join("handshake.rs"), numbers).unwrap();
    let list = git.dir().join(released::FILE);
    let messages = list.with_file_name(protocol.to_string());
    files::create_dir_all(&messages).unwrap();
    files::write(messages.join("calls.json"), "{}\n").unwrap();
    files::write(&list, "").unwrap();
    git.output(&mut System, &["add", "--all"]).unwrap();
    git.output(&mut System, &["commit", "--quiet", "--no-gpg-sign", "-m", "protocol"])
        .unwrap();
}

#[test]
fn a_release_that_breaks_the_protocol_waits_for_the_iphone() {
    let (dir, git) = with_siblings("deploy-phone-first");
    speaking(&git, 7);
    let dist = dir.join("dist");
    let mut sh = Mixed {
        commands: Vec::new(),
        answer: github_of(dist.clone(), 0),
    };
    let mut nothing = || -> Result<(), String> { panic!("nothing is built") };
    let error = deploy_in(&mut sh, &git, &dist, (false, false), true, &mut nothing).unwrap_err();
    assert!(error.contains("companion --testflight"), "{error}");
    phone_first::uploaded(&mut System, git.dir(), &dist).unwrap();
    let error = deploy_in(&mut sh, &git, &dist, (false, false), false, &mut nothing).unwrap_err();
    assert!(error.contains(phone_first::INSTALLED), "{error}");
    let mut notarize = || write_release(&dist);
    let error = deploy_in(&mut sh, &git, &dist, (false, false), true, &mut notarize).unwrap_err();
    assert!(error.starts_with("v0.1.1 is published, but the tap"), "{error}");
    files::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_deploy_bumps_the_build_notarizes_it_and_ships_the_release() {
    let (dir, git) = with_siblings("deploy-whole");
    let dist = dir.join("dist");
    let mut sh = Mixed {
        commands: Vec::new(),
        answer: github_of(dist.clone(), 0),
    };
    let mut built = Vec::new();
    let mut notarize = || {
        built.push(versions::read(git.dir())?);
        write_release(&dist)
    };
    let error = deploy_in(&mut sh, &git, &dist, (false, false), false, &mut notarize).unwrap_err();
    assert!(
        error.starts_with("v0.1.1 is published, but the tap still serves"),
        "{error}"
    );
    assert_eq!(built, ["0.1.1"], "the release is built with the bumped version");
    assert_eq!(versions::read(git.dir()).unwrap(), "0.1.1");
    assert!(git.output(&mut System, &["status", "--porcelain"]).unwrap().is_empty());
    let pushed = git.output(&mut System, &["ls-remote", "origin"]).unwrap();
    assert!(pushed.contains("refs/tags/v0.1.1"), "{pushed}");
    assert_eq!(
        files::read(dist.join("Dango.dmg")).unwrap(),
        files::read(dist.join(updates::image_name("0.1.1"))).unwrap()
    );
    assert!(!dist.join(MANIFEST).exists());
    assert!(sh.commands.iter().any(|c| c.starts_with("gh release edit v0.1.1")));
    files::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_failed_notarization_takes_the_bump_back_and_pushes_nothing() {
    let (dir, git) = with_siblings("deploy-notary-fails");
    let dist = dir.join("dist");
    let mut sh = Mixed {
        commands: Vec::new(),
        answer: github_of(dist.clone(), 0),
    };
    let mut built = Vec::new();
    let mut notarize = || {
        built.push(versions::read(git.dir())?);
        Err("the notary refused".to_string())
    };
    let error = deploy_in(&mut sh, &git, &dist, (true, false), false, &mut notarize).unwrap_err();
    assert_eq!(error, "the notary refused");
    assert_eq!(built, ["0.2.0"], "--minor starts the next minor version");
    assert_eq!(versions::read(git.dir()).unwrap(), "0.1.0");
    assert!(git.output(&mut System, &["status", "--porcelain"]).unwrap().is_empty());
    assert!(git.output(&mut System, &["ls-remote", "origin"]).unwrap().is_empty());
    assert!(!sh.commands.iter().any(|c| c.starts_with("gh release")));
    files::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_first_release_of_a_protocol_folder_lists_it_in_the_version_commit() {
    let (dir, git) = with_siblings("deploy-freeze");
    let before = seal::fingerprint(&mut System, &git, seal::Content::Head).unwrap();
    let dist = dir.join("dist");
    let mut sh = Mixed {
        commands: Vec::new(),
        answer: github_of(dist.clone(), 0),
    };
    let list = || files::read_to_string(git.dir().join(released::FILE)).unwrap();
    let mut refuse = || Err("the notary refused".to_string());
    deploy_in(&mut sh, &git, &dist, (false, false), false, &mut refuse).unwrap_err();
    assert!(
        sh.commands.iter().any(|c| c == "cargo xtask compat"),
        "{:?}",
        sh.commands
    );
    assert_eq!(list(), "", "a deploy that failed released nothing");
    assert!(git.output(&mut System, &["status", "--porcelain"]).unwrap().is_empty());

    let mut notarize = || write_release(&dist);
    let error = deploy_in(&mut sh, &git, &dist, (false, false), false, &mut notarize).unwrap_err();
    assert!(error.starts_with("v0.1.1 is published, but the tap"), "{error}");
    assert!(list().ends_with("  6/calls.json\n"), "{}", list());
    assert_eq!(
        git.output(&mut System, &["diff", "--name-only", "HEAD^", "HEAD"])
            .unwrap(),
        format!("Cargo.lock\nCargo.toml\n{}\n", released::FILE)
    );
    assert_eq!(
        seal::fingerprint(&mut System, &git, seal::Content::Head).unwrap(),
        before
    );
    files::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_deploy_builds_nothing_where_the_tests_of_the_protocol_fail() {
    let (dir, git) = with_siblings("deploy-protocol-fails");
    let dist = dir.join("dist");
    let mut github = github_of(dist.clone(), 0);
    let mut sh = Mixed {
        commands: Vec::new(),
        answer: move |line: &str| match line.starts_with("cargo test ") {
            true => (1, String::new()),
            false => github(line),
        },
    };
    let mut notarize = || -> Result<(), String> { panic!("nothing is built") };
    let error = deploy_in(&mut sh, &git, &dist, (false, false), false, &mut notarize).unwrap_err();
    assert!(error.contains("\"protocol\""), "{error}");
    assert_eq!(versions::read(git.dir()).unwrap(), "0.1.0");
    files::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_deploy_refuses_while_a_released_folder_is_not_as_it_was() {
    let (dir, git) = with_siblings("deploy-frozen");
    released::freeze(&mut System, git.dir()).unwrap();
    files::write(
        git.dir().join(released::FILE).with_file_name("6").join("calls.json"),
        "[]\n",
    )
    .unwrap();
    git.output(&mut System, &["add", "--all"]).unwrap();
    git.output(&mut System, &["commit", "--quiet", "--no-gpg-sign", "-m", "changed"])
        .unwrap();
    let dist = dir.join("dist");
    let mut sh = Mixed {
        commands: Vec::new(),
        answer: github_of(dist.clone(), 0),
    };
    let mut notarize = || -> Result<(), String> { panic!("nothing is built") };
    let error = deploy_in(&mut sh, &git, &dist, (false, false), false, &mut notarize).unwrap_err();
    assert!(error.contains("6/calls.json is not as it was released"), "{error}");
    assert_eq!(versions::read(git.dir()).unwrap(), "0.1.0");
    files::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_deploy_never_replaces_a_release_whose_tag_exists() {
    let (dir, git) = with_siblings("deploy-tag-exists");
    git.output(&mut System, &["tag", "v1.0.0"]).unwrap();
    let dist = dir.join("dist");
    let mut sh = Mixed {
        commands: Vec::new(),
        answer: github_of(dist.clone(), 0),
    };
    let mut notarize = || -> Result<(), String> { panic!("nothing is built for an existing tag") };
    let error = deploy_in(&mut sh, &git, &dist, (false, true), false, &mut notarize).unwrap_err();
    assert_eq!(error, "v1.0.0 already exists; refusing to replace a release");
    assert_eq!(versions::read(git.dir()).unwrap(), "0.1.0");
    files::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_deploy_without_its_siblings_or_from_a_changed_tree_stops_before_github() {
    let (dir, git, _) = prepared_repository("deploy-not-ready");
    let dist = dir.join("dist");
    let mut sh = Mixed {
        commands: Vec::new(),
        answer: github_of(dist.clone(), 0),
    };
    let mut notarize = || -> Result<(), String> { panic!("nothing is built") };
    let error = deploy_in(&mut sh, &git, &dist, (false, false), false, &mut notarize).unwrap_err();
    assert_eq!(error, "../splat is missing, which the release builds crates from");
    files::write(git.dir().join("a.txt"), "changed\n").unwrap();
    let error = deploy_in(&mut sh, &git, &dist, (false, false), false, &mut notarize).unwrap_err();
    assert!(
        error.starts_with("the working tree has changes that are not committed"),
        "{error}"
    );
    assert!(!sh.commands.iter().any(|c| c.starts_with("gh ")));
    files::remove_dir_all(&dir).unwrap();
}
