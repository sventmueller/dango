//! One round of the copy (E210): who the server is, the listing, what the copy takes, what changed by inode, change
//! time and size, deletions only after a whole listing and never by the mass unasked, then the files in batches.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_core::LockIgnoringPoison;

use super::{Hold, Inner, Probed, Report, STAGING};
use crate::archive::{self, Member};
use crate::copy::Round;
use crate::list::{self, Listed, Stat};
use crate::manifest::{Here, Identity, Kept, Manifest};
use crate::scripts::{self, Flavour, Listing};
use crate::select::{self, Ignores, Left};

const PROBE_LIMIT: Duration = Duration::from_secs(30);
const LIST_LIMIT: Duration = Duration::from_secs(120);
const HOST_LIMIT: Duration = Duration::from_secs(5);
/// How often a listing that met `.git/index.lock` is tried again, and how long it waits first.
const LOCK_TRIES: u32 = 5;
const LOCK_WAIT: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 1000 });
/// From how many changed files on a round reports a rescan, as the file system watcher would (`ide_project`).
const RESCAN_AT: usize = 10_000;
/// From how many files gone there a deletion waits for the user, where they are also more than half of the copy.
const MASS: usize = 100;
/// The most files and bytes one archive brings.
const BATCH_FILES: usize = 2_000;
const BATCH_BYTES: u64 = 64 * 1024 * 1024;

/// Whether the copy's `path` is not as the copy wrote it, or is no file of the copy at all.
pub(super) fn differs_here(root: &Path, path: &str, manifest: &Manifest) -> bool {
    match manifest.files.get(path) {
        Some(kept) => Here::of(&root.join(path)) != Some(kept.here),
        None => std::fs::symlink_metadata(root.join(path)).is_ok_and(|meta| !meta.is_dir()),
    }
}

/// What a round changes.
struct Plan {
    fetch: Vec<(String, Stat)>,
    delete: Vec<String>,
    /// Files in the copy that no round wrote.
    foreign: Vec<String>,
}

impl Inner {
    pub(super) fn round(&self) -> io::Result<()> {
        self.load();
        let anew = self.control.lock_ignoring_poison().anew.take();
        if let Some(now) = anew {
            self.start_anew(now);
        }
        let Some(probed) = self.probed()? else {
            return Ok(());
        };
        let pending = self.control.lock_ignoring_poison().allow_running;
        let identity = self.manifest.lock_ignoring_poison().identity.clone();
        if let Some(identity) = identity.filter(|_| pending) {
            let runs = self.runs_there(&identity);
            self.tell(Report::RunsThere(runs));
        }
        let listing = {
            let control = self.control.lock_ignoring_poison();
            control.listing.unwrap_or(if control.runs_there == Some(true) {
                Listing::Git
            } else {
                Listing::Find
            })
        };
        let Some(listed) = self.list(&probed, listing)? else {
            return Ok(());
        };
        let ignores = match listing {
            Listing::Find => Some(self.ignore_rules(&listed)?),
            Listing::Git => None,
        };
        let asked = self.manifest.lock_ignoring_poison().asked.clone();
        let ignored = |path: &str| ignores.as_ref().is_some_and(|rules| rules.ignores(&self.root, path));
        let (taken, reports) = chosen(&listed, &self.budget, ignored, &asked);
        for report in reports {
            self.tell(report);
        }
        let repair = std::mem::take(&mut self.control.lock_ignoring_poison().repair);
        let mut plan = self.plan(&taken, &repair);
        if !self.may_delete(&taken, &listed, &mut plan) {
            return Ok(());
        }
        self.apply(plan)
    }

    /// The probe's findings, from the probe of this connection or a new one; `None` while the user is asked whether
    /// the copy may follow a new server or folder.
    pub(super) fn probed(&self) -> io::Result<Option<Probed>> {
        if let Some(probed) = self.control.lock_ignoring_poison().probed.clone() {
            return Ok(Some(probed));
        }
        let out = self
            .short
            .run(&scripts::probe(&self.folder), None, PROBE_LIMIT, &self.long)?;
        let text = String::from_utf8_lossy(&out.stdout);
        let value = |key: &str| text.lines().find_map(|line| line.strip_prefix(key)).unwrap_or_default();
        let folder = value("folder=");
        if !folder.starts_with('/') {
            return Err(io::Error::new(io::ErrorKind::NotFound, "the folder there is gone"));
        }
        let path = value("path=");
        if !path.is_empty() {
            self.short.keep_path(path);
            self.long.keep_path(path);
        }
        let flavour = match value("stat=") {
            "bsd" => Flavour::Bsd,
            "gnu-fine" => Flavour::GnuFine,
            "busybox" => Flavour::BusyBox,
            _ => Flavour::Gnu,
        };
        let identity = Identity {
            host: self.transport.host(HOST_LIMIT)?,
            folder: folder.to_string(),
        };
        {
            let mut manifest = self.manifest.lock_ignoring_poison();
            match manifest.identity.clone() {
                None => {
                    manifest.identity = Some(identity.clone());
                    self.save(&manifest);
                }
                Some(was) if was != identity => {
                    drop(manifest);
                    let mut control = self.control.lock_ignoring_poison();
                    control.paused = true;
                    control.asked_identity = Some(identity.clone());
                    drop(control);
                    self.tell(Report::IdentityChanged { was, now: identity });
                    return Ok(None);
                }
                Some(_) => {}
            }
        }
        let runs = self.runs_there(&identity);
        let probed = Probed {
            flavour,
            platform: super::Platform {
                system: value("system=").to_string(),
                machine: value("machine=").to_string(),
            },
        };
        self.control.lock_ignoring_poison().probed = Some(probed.clone());
        self.tell(Report::RunsThere(runs));
        Ok(Some(probed))
    }

    /// Whether programs may run at `identity`, taking the user's yes given meanwhile as one for it.
    fn runs_there(&self, identity: &Identity) -> bool {
        let allowed = std::mem::take(&mut self.control.lock_ignoring_poison().allow_running);
        let mut manifest = self.manifest.lock_ignoring_poison();
        if allowed && manifest.runs_there.as_ref() != Some(identity) {
            manifest.runs_there = Some(identity.clone());
            self.save(&manifest);
        }
        let runs = manifest.runs_there.as_ref() == Some(identity);
        drop(manifest);
        self.control.lock_ignoring_poison().runs_there = Some(runs);
        runs
    }

    /// The listing there, tried again a few times while Git holds its index; `None` if it still does.
    fn list(&self, probed: &Probed, listing: Listing) -> io::Result<Option<Listed>> {
        let script = scripts::listing(&self.folder, listing, probed.flavour);
        for _ in 0..LOCK_TRIES {
            let out = self.long.run(&script, None, LIST_LIMIT, &self.short)?;
            match out.code {
                0 => {}
                scripts::NO_FOLDER => return Err(io::Error::new(io::ErrorKind::NotFound, "the folder there is gone")),
                code => return Err(io::Error::other(format!("the listing there ended with {code}"))),
            }
            let listed = list::parse(&out.stdout, probed.flavour).map_err(io::Error::other)?;
            if !listed.lock {
                return Ok(Some(listed));
            }
            std::thread::sleep(LOCK_WAIT);
        }
        Ok(None)
    }

    /// What Git ignores where the listing did not ask Git: the `.gitignore` files come first, then their rules.
    fn ignore_rules(&self, listed: &Listed) -> io::Result<Ignores> {
        let files = select::ignore_files(listed.entries.keys());
        let wanted: BTreeMap<String, Stat> = files
            .iter()
            .filter_map(|path| Some((path.clone(), *listed.entries.get(path)?)))
            .filter(|(_, stat)| stat.is_file())
            .collect();
        let plan = self.plan(&wanted, &BTreeSet::new());
        if !plan.fetch.is_empty() {
            let _writing = self.writing.lock_ignoring_poison();
            let mut round = Round::new(&self.root, &self.beside.join(STAGING))?;
            let mut changed = Vec::new();
            self.fetch_all(&mut round, plan.fetch, &mut changed)?;
            drop(round);
            self.save(&self.manifest.lock_ignoring_poison());
        }
        Ok(Ignores::read(&self.root, &files))
    }

    /// What differs between the copy and `taken`, and what of `repair` no round wrote.
    fn plan(&self, taken: &BTreeMap<String, Stat>, repair: &BTreeSet<String>) -> Plan {
        let manifest = self.manifest.lock_ignoring_poison();
        let fetch = taken
            .iter()
            .filter(|(path, stat)| {
                manifest.files.get(*path).is_none_or(|kept| {
                    kept.there != **stat
                        || stat.unsure()
                        || repair.contains(*path)
                        || Here::of(&self.root.join(path)) != Some(kept.here)
                })
            })
            .map(|(path, stat)| (path.clone(), *stat))
            .collect();
        let delete = manifest
            .files
            .keys()
            .filter(|path| !taken.contains_key(*path))
            .cloned()
            .collect();
        let foreign = repair
            .iter()
            .filter(|path| !manifest.files.contains_key(*path) && differs_here(&self.root, path, &manifest))
            .cloned()
            .collect();
        Plan { fetch, delete, foreign }
    }

    /// Whether the round may go on, keeping only the deletions it may make: none where the listing is not whole,
    /// none of a mass the user did not confirm, and nothing at all where the folder there lists no file.
    fn may_delete(&self, taken: &BTreeMap<String, Stat>, listed: &Listed, plan: &mut Plan) -> bool {
        let kept = self.manifest.lock_ignoring_poison().files.len();
        if taken.is_empty() && listed.entries.is_empty() && kept > 0 {
            self.tell(Report::Held(Hold::Empty));
            return false;
        }
        if !listed.complete {
            plan.delete.clear();
        }
        let mut control = self.control.lock_ignoring_poison();
        let mass = plan.delete.len() > MASS && plan.delete.len() * 2 > kept;
        if mass && !control.allow_deletions {
            let count = plan.delete.len();
            plan.delete.clear();
            drop(control);
            self.tell(Report::Held(Hold::Deletions(count)));
            return true;
        }
        control.allow_deletions = false;
        true
    }

    /// Deletes, then fetches what `plan` says, and tells which files changed.
    fn apply(&self, plan: Plan) -> io::Result<()> {
        if plan.fetch.is_empty() && plan.delete.is_empty() && plan.foreign.is_empty() {
            return Ok(());
        }
        let _writing = self.writing.lock_ignoring_poison();
        let mut round = Round::new(&self.root, &self.beside.join(STAGING))?;
        let mut changed = Vec::new();
        for path in plan.delete.iter().chain(&plan.foreign) {
            match round.delete(path) {
                Ok(()) => changed.push(self.root.join(path)),
                Err(error) => ide_core::diag::report("deleting from a remote copy", error),
            }
        }
        {
            let mut manifest = self.manifest.lock_ignoring_poison();
            for path in &plan.delete {
                manifest.files.remove(path);
            }
        }
        let fetched = self.fetch_all(&mut round, plan.fetch, &mut changed);
        drop(round);
        self.save(&self.manifest.lock_ignoring_poison());
        if !changed.is_empty() {
            let rescan = changed.len() > RESCAN_AT;
            self.tell(Report::Synced { files: changed, rescan });
        }
        fetched
    }

    /// Fetches `files` in batches into `round`, noting each file written in `changed`.
    fn fetch_all(&self, round: &mut Round, files: Vec<(String, Stat)>, changed: &mut Vec<PathBuf>) -> io::Result<()> {
        let mut batch: BTreeMap<String, Stat> = BTreeMap::new();
        let mut bytes = 0u64;
        for (path, stat) in files {
            if !batch.is_empty() && (batch.len() >= BATCH_FILES || bytes + stat.size > BATCH_BYTES) {
                self.fetch_batch(round, &std::mem::take(&mut batch), changed)?;
                bytes = 0;
            }
            bytes += stat.size;
            batch.insert(path, stat);
        }
        if !batch.is_empty() {
            self.fetch_batch(round, &batch, changed)?;
        }
        Ok(())
    }

    fn fetch_batch(
        &self,
        round: &mut Round,
        batch: &BTreeMap<String, Stat>,
        changed: &mut Vec<PathBuf>,
    ) -> io::Result<()> {
        let bytes: u64 = batch.values().map(|stat| stat.size).sum();
        let limit = Duration::from_secs(30 + bytes / 1_000_000);
        let out = self.long.run(
            &scripts::archive(&self.folder),
            Some(&names(batch.keys())),
            limit,
            &self.short,
        )?;
        if out.code == scripts::NO_FOLDER {
            return Err(io::Error::new(io::ErrorKind::NotFound, "the folder there is gone"));
        }
        let unpacked = unpack(round, &out.stdout, batch);
        let mut manifest = self.manifest.lock_ignoring_poison();
        for (path, kept) in unpacked.kept {
            changed.push(self.root.join(&path));
            manifest.files.insert(path, kept);
        }
        if !unpacked.refused.is_empty() {
            ide_core::diag::report("unpacking a remote copy", unpacked.refused.join(", "));
        }
        Ok(())
    }

    /// Fetches the file `rel`, which the copy keeps from now on where the user `asked` for it.
    pub(super) fn fetch_one(&self, rel: &str, asked: bool) -> io::Result<()> {
        self.load();
        let probed = self
            .probed()?
            .ok_or_else(|| io::Error::other("the copy waits for the user's answer"))?;
        let input = names(std::iter::once(&rel.to_string()));
        let script = scripts::listing_of_input(&self.folder, probed.flavour);
        let out = self.short.run(&script, Some(&input), PROBE_LIMIT, &self.long)?;
        let listed = list::parse(&out.stdout, probed.flavour).map_err(io::Error::other)?;
        let stat = *listed.entries.get(rel).ok_or(io::ErrorKind::NotFound)?;
        {
            let manifest = self.manifest.lock_ignoring_poison();
            let mut known: Vec<String> = manifest.files.keys().filter(|path| *path != rel).cloned().collect();
            known.push(rel.to_string());
            if select::collisions(known.iter()).contains(rel) {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "its name collides in the copy",
                ));
            }
        }
        let wanted: BTreeMap<String, Stat> = [(rel.to_string(), stat)].into();
        let _writing = self.writing.lock_ignoring_poison();
        let mut round = Round::new(&self.root, &self.beside.join(STAGING))?;
        let limit = Duration::from_secs(30 + stat.size / 1_000_000);
        let out = self
            .short
            .run(&scripts::archive(&self.folder), Some(&input), limit, &self.long)?;
        let unpacked = unpack(&mut round, &out.stdout, &wanted);
        drop(round);
        let mut manifest = self.manifest.lock_ignoring_poison();
        let Some((_, kept)) = unpacked.kept.into_iter().next() else {
            return Err(io::Error::other(unpacked.refused.join(", ")));
        };
        manifest.files.insert(rel.to_string(), kept);
        if asked {
            manifest.asked.insert(rel.to_string());
        }
        self.save(&manifest);
        drop(manifest);
        self.tell(Report::Synced {
            files: vec![self.root.join(rel)],
            rescan: false,
        });
        Ok(())
    }
}

/// What a round takes of `listed`: the files the rules and the budget let through, without the names this Mac cannot
/// tell apart; and what to report about it.
pub(crate) fn chosen(
    listed: &Listed,
    budget: &crate::select::Budget,
    ignored: impl Fn(&str) -> bool,
    asked: &BTreeSet<String>,
) -> (BTreeMap<String, Stat>, Vec<Report>) {
    let (mut taken, left) = select::choose(&listed.entries, budget, ignored, asked);
    let clashing = select::collisions(taken.keys());
    for path in &clashing {
        taken.remove(path);
    }
    let mut reports = Vec::new();
    if !clashing.is_empty() || !listed.unnamed.is_empty() {
        let mut names: Vec<String> = clashing.into_iter().collect();
        names.extend(listed.unnamed.iter().cloned());
        reports.push(Report::Collisions(names));
    }
    if left.values().any(|why| *why == Left::Beyond) {
        reports.push(Report::Held(Hold::Beyond(listed.entries.len())));
    }
    (taken, reports)
}

/// The names `paths` as the archive job takes them: each after `./`, ended by NUL.
fn names<'a>(paths: impl Iterator<Item = &'a String>) -> Vec<u8> {
    let mut bytes = Vec::new();
    for path in paths {
        bytes.extend_from_slice(b"./");
        bytes.extend_from_slice(path.as_bytes());
        bytes.push(0);
    }
    bytes
}

/// What an archive brought into the copy, and what of it the copy refused.
pub(crate) struct Unpacked {
    pub(crate) kept: Vec<(String, Kept)>,
    pub(crate) refused: Vec<String>,
}

/// Writes the members of the archive `bytes` that `wanted` asked for into the copy through `round`: a file
/// as a file, a link as a link that stays inside the copy, a second name of a file as a copy of it; everything else,
/// and every path the listing did not name, is refused.
pub(crate) fn unpack(round: &mut Round, bytes: &[u8], wanted: &BTreeMap<String, Stat>) -> Unpacked {
    let (members, broken) = archive::members(bytes);
    let mut unpacked = Unpacked {
        kept: Vec::new(),
        refused: Vec::new(),
    };
    let mut written: BTreeSet<String> = BTreeSet::new();
    for member in &members {
        let Some((rel, stat)) = archive::safe(member.path()).and_then(|rel| {
            let stat = *wanted.get(&rel)?;
            Some((rel, stat))
        }) else {
            unpacked.refused.push(member.path().to_string());
            continue;
        };
        let here = match member {
            Member::File { data, .. } if stat.is_file() => Some(round.file(&rel, data, stat.mode)),
            Member::Link { target, .. } if stat.is_link() && archive::link_stays_inside(&rel, target) => {
                Some(round.link(&rel, target))
            }
            Member::Hard { target, .. } if stat.is_file() => archive::safe(target)
                .filter(|target| written.contains(target))
                .map(|target| round.read(&target).and_then(|data| round.file(&rel, &data, stat.mode))),
            _ => None,
        };
        match here {
            Some(Ok(here)) => {
                written.insert(rel.clone());
                unpacked.kept.push((rel, Kept { there: stat, here }));
            }
            Some(Err(error)) => unpacked.refused.push(format!("{rel}: {error}")),
            None => unpacked.refused.push(rel),
        }
    }
    if let Some(broken) = broken {
        unpacked.refused.push(broken.0);
    }
    unpacked
}

#[cfg(test)]
#[path = "round_tests.rs"]
mod tests;
