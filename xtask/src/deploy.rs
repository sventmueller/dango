//! Notarize locally, stage every asset in a draft, atomically push the version and tag (with a green seal if any), then
//! publish the draft once GitHub holds exactly the notarized files, then put its Cask into the Homebrew tap.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::git::Git;
use crate::github::{REPOSITORY, gh};
use crate::seal;
use crate::*;

const MANIFEST: &str = "deployment.json";

#[derive(Deserialize, Serialize)]
struct Deployment {
    version: String,
    source_commit: String,
    commit: String,
    fingerprint: String,
    files: BTreeMap<String, String>,
    /// The HEAD commit of each sibling checkout the release was built with.
    #[serde(default)]
    siblings: BTreeMap<String, String>,
}

impl Deployment {
    fn save(&self, dist: &Path) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        files::write(dist.join(MANIFEST), json)
    }

    /// The processors the release's delta updates are for and the versions they start from, as its files name them.
    fn deltas(&self) -> Vec<(Processor, String)> {
        self.files
            .keys()
            .filter_map(|file| updates::delta_source(file, &self.version))
            .map(|(processor, from)| (processor, from.to_string()))
            .collect()
    }

    fn verify(&self, sh: &mut dyn Shell, dist: &Path) -> Result<(), String> {
        let expected = assets(&self.version, &self.deltas());
        if self.files.len() != expected.len() || expected.iter().any(|file| !self.files.contains_key(file)) {
            return Err("the deployment manifest does not list exactly the release assets".into());
        }
        for (file, digest) in &self.files {
            if updates::sha256(sh, &dist.join(file))? != *digest {
                return Err(format!("{file} changed after notarization; refusing to upload or push"));
            }
        }
        Ok(())
    }

    /// The update feed offers exactly this release's image and deltas: its version, their download addresses with
    /// real signatures and their lengths.
    fn check_feed(&self, dist: &Path) -> Result<(), String> {
        let feed = files::read_to_string(dist.join(updates::FEED))?;
        let version = &self.version;
        let items: Vec<&str> = feed.split("<item>").skip(1).collect();
        let mut complete = !feed.contains("DRY-RUN") && items.len() == Processor::ALL.len();
        for (item, processor) in items.into_iter().zip(Processor::ALL) {
            complete &= self.offers(dist, item, processor)?;
        }
        if !complete {
            return Err(format!(
                "the update feed does not offer the notarized images and deltas of {version}"
            ));
        }
        Ok(())
    }

    /// Whether the feed's `item` offers the Macs with `processor`, and no others where it can, exactly its files.
    fn offers(&self, dist: &Path, item: &str, processor: Processor) -> Result<bool, String> {
        let length = |file: &str| {
            let path = dist.join(file);
            std::fs::metadata(&path)
                .map(|meta| meta.len())
                .map_err(|e| format!("{}: {e}", path.display()))
        };
        let version = &self.version;
        let mut offered = vec![
            format!("<sparkle:version>{version}</sparkle:version>"),
            format!(
                "url=\"{}\" sparkle:edSignature=",
                updates::image_url(updates::RELEASES, version, processor)
            ),
            format!("length=\"{}\"", length(&updates::image_name(version, processor))?),
        ];
        let deltas = self.deltas().into_iter().filter(|(of, _)| *of == processor);
        let mut enclosures = 1;
        for (_, from) in deltas {
            offered.push(format!(
                "url=\"{}\" sparkle:deltaFrom=\"{from}\" sparkle:edSignature=",
                updates::delta_url(updates::RELEASES, &from, version, processor)
            ));
            let file = updates::delta_name(&from, version, processor);
            offered.push(format!("length=\"{}\"", length(&file)?));
            enclosures += 1;
        }
        Ok(item.matches("<enclosure ").count() == enclosures
            && item.contains(updates::APPLE_SILICON_ONLY) == (processor == Processor::AppleSilicon)
            && offered.iter().all(|part| item.contains(part.as_str())))
    }
}

fn assets(version: &str, deltas: &[(Processor, String)]) -> Vec<String> {
    let mut assets = vec![format!("Dango-{version}.md"), updates::FEED.into(), cask::file_name()];
    for processor in Processor::ALL {
        assets.push(updates::image_name(version, processor));
        assets.push(updates::latest_image_name(processor));
    }
    assets.extend(
        deltas
            .iter()
            .map(|(processor, from)| updates::delta_name(from, version, *processor)),
    );
    assets
}

/// `cargo xtask deploy`. Normal builds and a standalone notarization never change the version.
pub(crate) fn deploy(args: &[String]) -> Result<(), String> {
    let [minor, major, installed, background, worker, held] = flags(
        args,
        [
            "--minor",
            "--major",
            phone_first::INSTALLED,
            "--background",
            detached::WORKER,
            detached::HELD,
        ],
    )?;
    if minor && major {
        return Err("--minor and --major exclude each other".into());
    }
    if background || worker {
        let given: Vec<&str> = [
            (minor, "--minor"),
            (major, "--major"),
            (installed, phone_first::INSTALLED),
        ]
        .into_iter()
        .filter_map(|(given, flag)| given.then_some(flag))
        .collect();
        return if worker {
            detached::work(&given)
        } else {
            detached::start(&given)
        };
    }
    let _lock = detached::lock_unless(held)?;
    let mut notarize = || {
        release::release(release::Options {
            notarize: true,
            layout: true,
            deltas: 1,
        })
        .map(drop)
    };
    deploy_in(
        &mut System,
        &Git::at(&root()),
        &root().join("dist"),
        (minor, major),
        installed,
        &mut notarize,
    )
}

/// `deploy` of the checkout `git` into `dist`, a minor or major release as the flags say, with `notarize` building
/// the notarized release of the version the working tree carries and the iPhone's app `installed` where it goes first.
fn deploy_in(
    sh: &mut dyn Shell,
    git: &Git,
    dist: &Path,
    (minor, major): (bool, bool),
    installed: bool,
    notarize: &mut dyn FnMut() -> Result<(), String>,
) -> Result<(), String> {
    let members = versions::members(sh, git.dir())?;
    if undo_bump(sh, git)? {
        println!("undid the version bump an interrupted deploy left in the working tree");
    }
    let fp = seal::ready(sh, git)?;
    let siblings = seal::siblings_ready(sh, git)?;
    check_origin(sh, git)?;
    let head = git.output(sh, &["rev-parse", "HEAD"])?;
    let current = versions::read(git.dir())?;
    let pending = pending(dist, &fp, head.trim(), &current)?;
    let resumed = pending.as_ref().map(|pending| pending.version.as_str());
    phone_first::check(sh, git, dist, resumed, installed)?;
    let deployment = if let Some(pending) = pending {
        println!("resuming deploy {}", pending.version);
        pending.verify(sh, dist)?;
        pending
    } else {
        let next = if major {
            following_major(&current)?
        } else if minor {
            following_minor(&current)?
        } else {
            following(&current)?
        };
        let tag = format!("v{next}");
        let tags = git.output(sh, &["tag", "--list", &tag])?;
        let remote = git.output(sh, &["ls-remote", "origin", &format!("refs/tags/{tag}")])?;
        if !tags.trim().is_empty() || !remote.trim().is_empty() {
            return Err(format!("{tag} already exists; refusing to replace a release"));
        }
        let dropped = released::dropped(sh, git)?;
        if !dropped.is_empty() {
            return Err(dropped.join("\n"));
        }
        released::tested(sh, git.dir())?;
        // The build embeds the version it compiles with, so the bump comes first and goes again unless committed.
        let prepared = versions::raise(sh, git.dir(), &members, &next)
            .and_then(|()| prepare(sh, git, dist, (&fp, &head), (next.clone(), siblings), notarize));
        match prepared {
            Ok(prepared) => prepared,
            Err(why) => return Err(take_back(sh, git, &members, &next, why)),
        }
    };
    ship(sh, git, dist, deployment, &members)
}

/// Origin is the product's repository on GitHub, which gh may push to, and HEAD holds everything its main has.
fn check_origin(sh: &mut dyn Shell, git: &Git) -> Result<(), String> {
    let origin = git.output(sh, &["remote", "get-url", "origin"])?;
    if !matches!(
        origin.trim(),
        "https://github.com/sventmueller/dango.git" | "git@github.com:sventmueller/dango.git"
    ) {
        return Err(format!("origin is {}, expected {REPOSITORY}", origin.trim()));
    }
    let access = sh.stdout(&mut gh(&[
        "api",
        &format!("repos/{REPOSITORY}"),
        "--jq",
        ".permissions.push",
    ]))?;
    if access.trim() != "true" {
        return Err(format!("gh has no write access to {REPOSITORY}"));
    }
    git.output(sh, &["fetch", "origin", "main"])?;
    git.output(sh, &["merge-base", "--is-ancestor", "FETCH_HEAD", "HEAD"])?;
    Ok(())
}

/// Commits the notarized `deployment`'s version, uploads it into a draft, pushes and publishes it, then updates the tap
/// and TestFlight.
fn ship(
    sh: &mut dyn Shell,
    git: &Git,
    dist: &Path,
    mut deployment: Deployment,
    members: &BTreeSet<String>,
) -> Result<(), String> {
    commit_version(sh, git, &mut deployment, members)?;
    deployment.save(dist)?;
    let tag = format!("v{}", deployment.version);
    ensure_tag(sh, git, &tag, &deployment.commit)?;
    deployment.check_feed(dist)?;
    match stage(sh, dist, &deployment)? {
        Staged::Draft => {
            // Do not push if files or source changed during the upload.
            deployment.verify(sh, dist)?;
            if git.output(sh, &["rev-parse", "HEAD"])?.trim() != deployment.commit {
                return Err("HEAD changed during the upload; nothing was pushed".into());
            }
            seal::push(sh, git, &tag)?;
            publish(sh, git, dist, &deployment)?;
        }
        Staged::Published => check_published(sh, dist, &deployment)?,
    }
    files::copy(dist.join(updates::FEED), dist.join(updates::PUBLISHED_FEED))?;
    files::remove_file(dist.join(MANIFEST))?;
    println!("published https://github.com/{REPOSITORY}/releases/tag/{tag}");
    let folder = git.sibling(crate::homebrew_tap::TAP);
    let tap = crate::homebrew_tap::update(sh, &folder, dist, &deployment.version).map_err(|why| {
        format!(
            "{tag} is published, but the tap still serves the version before: {why}; cargo xtask tap repeats this step"
        )
    });
    // This process was compiled with the version before the bump, which a new xtask build carries.
    let phone = companion::holds(sh, git, &deployment.fingerprint)
        .and_then(|()| {
            sh.run(
                Command::new("cargo")
                    .args(["xtask", "companion", "--testflight"])
                    .env(companion::RELEASED, &deployment.fingerprint)
                    .current_dir(git.dir()),
            )
        })
        .map_err(|why| {
            format!(
                "{tag} is published, but TestFlight did not get its iPhone app: {why}; with {tag} checked out and \
                 nothing changed, cargo xtask companion --testflight repeats this step"
            )
        });
    match (tap, phone) {
        (Err(tap), Err(phone)) => Err(format!("{tap}\n{phone}")),
        (tap, phone) => tap.and(phone),
    }
}

/// Notarizes `next`, which the working tree already carries, from the content `fp` on top of `head`, and saves its
/// manifest.
fn prepare(
    sh: &mut dyn Shell,
    git: &Git,
    dist: &Path,
    (fp, head): (&str, &str),
    (next, siblings): (String, BTreeMap<String, String>),
    notarize: &mut dyn FnMut() -> Result<(), String>,
) -> Result<Deployment, String> {
    notarize()?;
    // A build must not sneak edits into the notarized content, nor may another process move HEAD or the version.
    if !only_bumped(sh, git)?
        || seal::fingerprint(sh, git, seal::Content::WorkingTree)? != fp
        || git.output(sh, &["rev-parse", "HEAD"])? != head
        || versions::read(git.dir())? != next
    {
        return Err("the source changed while notarizing; nothing was pushed".into());
    }
    for processor in Processor::ALL {
        files::copy(
            dist.join(updates::image_name(&next, processor)),
            dist.join(updates::latest_image_name(processor)),
        )?;
    }
    let mut deltas = Vec::new();
    for entry in files::read_dir(dist)?.flatten() {
        if let Some((processor, from)) = updates::delta_source(&entry.file_name().to_string_lossy(), &next) {
            deltas.push((processor, from.to_string()));
        }
    }
    let mut hashes = BTreeMap::new();
    for file in assets(&next, &deltas) {
        hashes.insert(file.clone(), updates::sha256(sh, &dist.join(&file))?);
    }
    let prepared = Deployment {
        version: next,
        source_commit: head.trim().into(),
        commit: String::new(),
        fingerprint: fp.into(),
        files: hashes,
        siblings,
    };
    // Written before the version commit, so an interrupted upload/push can resume without a second bump.
    prepared.save(dist)?;
    Ok(prepared)
}

/// Whether the working tree changes nothing but the files a version bump writes.
fn only_bumped(sh: &mut dyn Shell, git: &Git) -> Result<bool, String> {
    let status = git.output(sh, &["status", "--porcelain", "--untracked-files=all"])?;
    Ok(status.lines().all(|line| {
        let (code, path) = line.split_at_checked(3).unwrap_or(("", line));
        matches!(code, " M " | "M  " | "MM ") && versions::FILES.contains(&path)
    }))
}

/// Restores the files of a version bump from HEAD when the working tree differs from it in nothing but the version,
/// which only a deploy that did not commit leaves behind; says whether it did.
fn undo_bump(sh: &mut dyn Shell, git: &Git) -> Result<bool, String> {
    let status = git.output(sh, &["status", "--porcelain"])?;
    if status.trim().is_empty()
        || !only_bumped(sh, git)?
        || seal::fingerprint(sh, git, seal::Content::WorkingTree)? != seal::fingerprint(sh, git, seal::Content::Head)?
    {
        return Ok(false);
    }
    let mut restore = vec!["restore", "--source=HEAD", "--staged", "--worktree", "--"];
    restore.extend(versions::FILES.iter().filter(|file| git.dir().join(file).exists()));
    git.output(sh, &restore)?;
    Ok(true)
}

/// `why` a deploy failed, after taking back the bump to `next` it wrote itself: each file that holds nothing else goes
/// back to HEAD, also beside changes another session made meanwhile. Names where the version stays.
fn take_back(sh: &mut dyn Shell, git: &Git, members: &BTreeSet<String>, next: &str, why: String) -> String {
    let stays = match restore_bumped(sh, git, members) {
        Err(error) => format!("the version {next} may stay in the working tree: {error}"),
        Ok(mixed) if !mixed.is_empty() => format!(
            "the version {next} stays in {}, which changed otherwise as well; take it back there by hand",
            mixed.join(", ")
        ),
        Ok(_) if versions::read(git.dir()).is_ok_and(|now| now == next) => {
            format!("a commit made meanwhile holds the version {next}; take it back there by hand")
        }
        Ok(_) => return why,
    };
    format!("{why}\n{stays}")
}

/// Restores from HEAD each file that differs from it in nothing but what a bump writes; returns the others that differ.
fn restore_bumped(sh: &mut dyn Shell, git: &Git, members: &BTreeSet<String>) -> Result<Vec<&'static str>, String> {
    let status = git.output(sh, &["status", "--porcelain", "--untracked-files=no"])?;
    let tracked = git.output(sh, &["ls-files"])?;
    let mut mixed = Vec::new();
    for file in versions::FILES {
        if !status.lines().any(|line| line.get(3..) == Some(file)) {
            continue;
        }
        let neutral = |text: &str| versions::neutral(file, text, members, &tracked);
        let committed = neutral(&git.output(sh, &["show", &format!("HEAD:{file}")])?);
        let staged = neutral(&git.output(sh, &["show", &format!(":{file}")])?);
        let written = neutral(&files::read_to_string(git.dir().join(file))?);
        if staged == committed && written == committed {
            git.output(sh, &["restore", "--source=HEAD", "--staged", "--worktree", "--", file])?;
        } else {
            mixed.push(file);
        }
    }
    Ok(mixed)
}

fn pending(dist: &Path, fp: &str, head: &str, current: &str) -> Result<Option<Deployment>, String> {
    let file = dist.join(MANIFEST);
    if !file.exists() {
        return Ok(None);
    }
    let deployment: Deployment = serde_json::from_str(&files::read_to_string(&file)?).map_err(|e| e.to_string())?;
    if deployment.fingerprint != fp {
        return Err("a deploy is pending for different content; finish it or remove dist/deployment.json before starting a new deploy".into());
    }
    let next = [
        following(current)?,
        following_minor(current)?,
        following_major(current)?,
    ];
    if (head == deployment.source_commit && next.contains(&deployment.version))
        || (head == deployment.commit && current == deployment.version)
        // Recovery if committing the version succeeded but saving the resulting SHA was interrupted.
        || (deployment.commit.is_empty() && current == deployment.version)
    {
        Ok(Some(deployment))
    } else {
        Err("dist/deployment.json belongs to a different commit; inspect the pending deploy before continuing".into())
    }
}

fn commit_version(
    sh: &mut dyn Shell,
    git: &Git,
    deployment: &mut Deployment,
    members: &BTreeSet<String>,
) -> Result<(), String> {
    let head = git.output(sh, &["rev-parse", "HEAD"])?;
    if head.trim() == deployment.source_commit {
        let raised = versions::raise(sh, git.dir(), members, &deployment.version);
        let bumped: Vec<&str> = versions::FILES
            .into_iter()
            .filter(|file| git.dir().join(file).exists())
            .collect();
        let message = format!("Release Dango {}", deployment.version);
        let mut add = vec!["add", "--"];
        add.extend(&bumped);
        let mut commit = vec!["commit", "-m", &message, "--"];
        commit.extend(&bumped);
        let committed = raised
            .and_then(|()| git.output(sh, &add))
            .and_then(|_| git.output(sh, &commit));
        if let Err(error) = committed {
            // Undo only our own bump after, for example, a failed commit hook or signing request.
            return Err(match git.output(sh, &["rev-parse", "HEAD"]) {
                Ok(now) if now == head => take_back(sh, git, members, &deployment.version, error),
                _ => error,
            });
        }
    }
    let parent = git.output(sh, &["rev-parse", "HEAD^"])?;
    let changed = git.output(sh, &["diff", "--name-only", "HEAD^", "HEAD"])?;
    let committed_manifest = git.output(sh, &["show", &format!("HEAD:{}", versions::MANIFEST)])?;
    if parent.trim() != deployment.source_commit
        || !changed.lines().all(|file| versions::FILES.contains(&file))
        || versions::workspace_version(&committed_manifest) != Some(deployment.version.as_str())
    {
        return Err(
            "the release commit must change only the version to the notarized one above its original source".into(),
        );
    }
    deployment.commit = git.output(sh, &["rev-parse", "HEAD"])?.trim().into();
    if seal::ready(sh, git)? != deployment.fingerprint {
        return Err("the release commit changed the notarized content; nothing was pushed".into());
    }
    Ok(())
}

fn ensure_tag(sh: &mut dyn Shell, git: &Git, tag: &str, commit: &str) -> Result<(), String> {
    let listed = git.output(sh, &["tag", "--list", tag])?;
    if listed.trim().is_empty() {
        git.output(sh, &["tag", tag, commit])?;
    } else if git
        .output(sh, &["rev-parse", &format!("refs/tags/{tag}^{{commit}}")])?
        .trim()
        != commit
    {
        return Err(format!("{tag} points at another commit; refusing to replace it"));
    }
    Ok(())
}

/// What GitHub holds of a release once `stage` is done.
#[derive(Debug, PartialEq)]
enum Staged {
    /// A draft with every file.
    Draft,
    /// The release was published before, as by a deploy that ended right after it; nothing was uploaded.
    Published,
}

fn stage(sh: &mut dyn Shell, dist: &Path, deployment: &Deployment) -> Result<Staged, String> {
    let tag = format!("v{}", deployment.version);
    let query = format!(".[] | select(.tagName == \"{tag}\") | .isDraft");
    let draft = sh.stdout(&mut gh(&[
        "release",
        "list",
        "--repo",
        REPOSITORY,
        "--limit",
        "1000",
        "--json",
        "tagName,isDraft",
        "--jq",
        &query,
    ]))?;
    match draft.trim() {
        "false" => return Ok(Staged::Published),
        "true" => {}
        "" => {
            sh.run(
                gh(&[
                    "release",
                    "create",
                    &tag,
                    "--repo",
                    REPOSITORY,
                    "--draft",
                    "--target",
                    "main",
                    "--title",
                    &format!("Dango {}", deployment.version),
                    "--notes-file",
                ])
                .arg(dist.join(format!("Dango-{}.md", deployment.version))),
            )?;
        }
        other => return Err(format!("unexpected draft status {other:?}")),
    }
    let mut upload = gh(&["release", "upload", &tag, "--repo", REPOSITORY, "--clobber"]);
    for file in deployment.files.keys() {
        upload.arg(dist.join(file));
    }
    upload.arg(dist.join(MANIFEST));
    sh.run(&mut upload)?;
    Ok(Staged::Draft)
}

/// Whether the release of `deployment` on GitHub is a draft, as gh prints it, and whether it holds exactly the notarized
/// files and the manifest.
fn compare_files(sh: &mut dyn Shell, dist: &Path, deployment: &Deployment) -> Result<(String, bool), String> {
    let tag = format!("v{}", deployment.version);
    let mut expected: BTreeMap<String, String> = deployment
        .files
        .iter()
        .map(|(file, digest)| (file.clone(), format!("sha256:{digest}")))
        .collect();
    let manifest = updates::sha256(sh, &dist.join(MANIFEST))?;
    expected.insert(MANIFEST.into(), format!("sha256:{manifest}"));
    let listed = sh.stdout(&mut gh(&[
        "release",
        "view",
        &tag,
        "--repo",
        REPOSITORY,
        "--json",
        "isDraft,assets",
        "--jq",
        r#"(.isDraft | tostring), (.assets[] | "\(.digest) \(.name)")"#,
    ]))?;
    let mut lines = listed.lines();
    let draft = lines.next().unwrap_or_default().to_string();
    let uploaded: BTreeMap<String, String> = lines
        .filter_map(|line| line.split_once(' '))
        .map(|(digest, file)| (file.into(), digest.into()))
        .collect();
    Ok((draft, uploaded == expected))
}

/// Refuses unless the published release is the one `deployment` made.
fn check_published(sh: &mut dyn Shell, dist: &Path, deployment: &Deployment) -> Result<(), String> {
    let (draft, same) = compare_files(sh, dist, deployment)?;
    if draft == "false" && same {
        Ok(())
    } else {
        Err(format!(
            "v{} is already published with other files; refusing to replace its assets",
            deployment.version
        ))
    }
}

/// Publishes the draft as latest, once origin's main is the release commit, so latest never moves backwards, and every
/// file of the draft has the checksum of its notarized original.
fn publish(sh: &mut dyn Shell, git: &Git, dist: &Path, deployment: &Deployment) -> Result<(), String> {
    let tag = format!("v{}", deployment.version);
    let main = git.output(sh, &["ls-remote", "origin", "refs/heads/main"])?;
    if main.split_whitespace().next() != Some(deployment.commit.as_str()) {
        return Err(format!("origin's main is not the release commit; {tag} stays a draft"));
    }
    let (draft, same) = compare_files(sh, dist, deployment)?;
    if draft != "true" {
        return Err(format!("{tag} is no longer a draft; refusing to publish it again"));
    }
    if !same {
        return Err(format!(
            "the draft's files differ from the notarized ones; {tag} stays a draft"
        ));
    }
    sh.run(&mut gh(&[
        "release",
        "edit",
        &tag,
        "--repo",
        REPOSITORY,
        "--target",
        &deployment.commit,
        "--draft=false",
        "--latest",
    ]))
}

#[cfg(test)]
#[path = "deploy_feed_tests.rs"]
mod feed_tests;

#[cfg(test)]
#[path = "deploy_recovery_tests.rs"]
mod recovery_tests;

#[cfg(test)]
#[path = "deploy_tests.rs"]
mod tests;
