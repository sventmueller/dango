//! One round of the copy (E210): who the server is, the listing, what the copy takes, what changed by inode, change
//! time and size, deletions only after a whole listing and never by the mass unasked, then the files in batches.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::MutexGuard;
use std::time::Duration;

use ide_core::{LockIgnoringPoison, LockRepairing};

use super::control::{Probed, Stranger};
use super::{Hold, Inner, Report, STAGING};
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
/// How long an archive may take to pack there, beyond a second for each megabyte of it.
const PACK_LIMIT: Duration = Duration::from_secs(30);
/// How long the line may bring nothing of an archive before it counts as gone.
const IDLE_LIMIT: Duration = Duration::from_secs(60);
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

struct Plan {
    fetch: Vec<(String, Stat)>,
    delete: Vec<String>,
    /// Files in the copy that no round wrote.
    foreign: Vec<String>,
}

impl Inner {
    /// The links the copy refused; without them each is only fetched once more.
    pub(super) fn refused(&self) -> MutexGuard<'_, BTreeMap<String, Stat>> {
        self.refused.lock_or_reset("the links a remote copy refused")
    }

    pub(super) fn round(&self) -> io::Result<()> {
        self.load();
        self.touched().clear();
        self.drop_leading_out();
        let known = self.control().probed().cloned();
        let probed = match known {
            Some(probed) => probed,
            None => {
                let (identity, probed) = self.probe()?;
                let confirmed = self.control().is_confirmed(&identity);
                if confirmed {
                    self.start_anew(identity.clone());
                }
                if !self.follow(identity, &probed) {
                    return Ok(());
                }
                probed
            }
        };
        let pending = self.control().has_yes();
        let identity = self.manifest().identity.clone();
        if let Some(identity) = identity.filter(|_| pending) {
            let runs = self.runs_there(&identity);
            self.tell(Report::RunsThere(runs));
        }
        let listing = {
            let control = self.control();
            control.listing.unwrap_or(if control.runs_there() == Some(true) {
                Listing::Git
            } else {
                Listing::Find
            })
        };
        self.touched().clear();
        let Some(listed) = self.list(&probed, listing)? else {
            self.tell(Report::Held(Hold::Locked));
            return Ok(());
        };
        self.control().forget_lock();
        let ignores = match listing {
            Listing::Find => Some(self.ignore_rules(&listed)?),
            Listing::Git => None,
        };
        let asked = self.manifest().asked.clone();
        let ignored = |path: &str| ignores.as_ref().is_some_and(|rules| rules.ignores(&self.root, path));
        let (taken, reports) = chosen(&listed, &self.budget, ignored, &asked);
        for report in reports {
            self.tell(report);
        }
        self.refused().retain(|path, _| taken.contains_key(path));
        let repair = std::mem::take(&mut self.control().repair);
        let mut plan = self.plan(&taken, &repair);
        if !self.may_delete(&taken, &listed, &mut plan) {
            return Ok(());
        }
        self.apply(plan)
    }

    /// The probe's findings, from the probe of this connection or a new one; `None` while the user is asked whether
    /// the copy may follow a new server or folder.
    pub(super) fn probed(&self) -> io::Result<Option<Probed>> {
        {
            let control = self.control();
            if control.asks() {
                return Ok(None);
            }
            if let Some(probed) = control.probed() {
                return Ok(Some(probed.clone()));
            }
        }
        let (identity, probed) = self.probe()?;
        Ok(self.follow(identity, &probed).then_some(probed))
    }

    /// Asks the connection whom it reaches and how the server speaks.
    fn probe(&self) -> io::Result<(Identity, Probed)> {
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
        let probed = Probed {
            flavour,
            platform: super::Platform {
                system: value("system=").to_string(),
                machine: value("machine=").to_string(),
            },
        };
        Ok((identity, probed))
    }

    /// Has the copy follow `identity`, which the probe of this connection found, or the user be asked where the copy is
    /// of another one; whether it follows.
    fn follow(&self, identity: Identity, probed: &Probed) -> bool {
        {
            let mut manifest = self.manifest.lock_ignoring_poison();
            match manifest.identity.clone() {
                None => {
                    manifest.identity = Some(identity.clone());
                    self.save(&manifest);
                }
                Some(was) if was != identity => {
                    // Under the manifest's lock, as a round may be starting the copy anew from `identity` right now.
                    let stranger = self.control().stranger(&identity);
                    drop(manifest);
                    self.tell(Report::RunsThere(false));
                    if stranger == Stranger::Ask {
                        self.tell(Report::IdentityChanged { was, now: identity });
                    }
                    return false;
                }
                Some(_) => {}
            }
        }
        let runs = self.runs_there(&identity);
        self.control().found(probed.clone());
        self.tell(Report::RunsThere(runs));
        true
    }

    /// Whether programs may run at `identity`, taking the user's yes given meanwhile as one for it.
    fn runs_there(&self, identity: &Identity) -> bool {
        let allowed = self.control().take_yes(identity);
        let mut manifest = self.manifest.lock_ignoring_poison();
        if allowed && manifest.runs_there.as_ref() != Some(identity) {
            manifest.runs_there = Some(identity.clone());
            self.save(&manifest);
        }
        let runs = manifest.runs_there.as_ref() == Some(identity);
        drop(manifest);
        self.control().follows(identity, runs);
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
            self.fetch_all(plan.fetch, &mut Vec::new())?;
            self.save(&self.manifest.lock_ignoring_poison());
        }
        Ok(Ignores::read(&self.root, &files))
    }

    /// What differs between the copy and `taken`, and what of `repair` no round wrote.
    fn plan(&self, taken: &BTreeMap<String, Stat>, repair: &BTreeSet<String>) -> Plan {
        let manifest = self.manifest.lock_ignoring_poison();
        let refused = self.refused();
        let fetch = taken
            .iter()
            .filter(|(path, stat)| stat.unsure() || refused.get(*path) != Some(*stat))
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
        let mut control = self.control();
        control.forget_empty();
        // The question about a mass of deletions and its answer wait for a listing that is whole.
        if !listed.complete {
            plan.delete.clear();
            return true;
        }
        let mass = plan.delete.len() > MASS && plan.delete.len() * 2 > kept;
        if mass && !control.allow_deletions {
            let count = plan.delete.len();
            plan.delete.clear();
            drop(control);
            self.tell(Report::Held(Hold::Deletions(count)));
            return true;
        }
        control.allow_deletions = false;
        control.forget_deletions();
        true
    }

    /// Removes the links of the copy that may lead out of it, which an earlier version of the app let in.
    fn drop_leading_out(&self) {
        let leading: Vec<String> = {
            let manifest = self.manifest.lock_ignoring_poison();
            let links = manifest.files.iter().filter(|(_, kept)| kept.there.is_link());
            links
                .filter(|(path, _)| self.leads_out_at(path, path))
                .map(|(path, _)| path.clone())
                .collect()
        };
        if leading.is_empty() {
            return;
        }
        let plan = Plan {
            fetch: Vec::new(),
            delete: leading,
            foreign: Vec::new(),
        };
        if let Err(error) = self.apply(plan) {
            ide_core::diag::report("removing links that lead out of a remote copy", error);
        }
    }

    /// Whether the copy's link `path` could lead out of the copy if it lay at `at`.
    pub(super) fn leads_out_at(&self, path: &str, at: &str) -> bool {
        std::fs::read_link(self.root.join(path))
            .is_ok_and(|target| !(target.to_str()).is_some_and(|target| archive::link_stays_inside(at, target)))
    }

    /// Deletes, then fetches what `plan` says, and tells which files changed.
    fn apply(&self, plan: Plan) -> io::Result<()> {
        if plan.fetch.is_empty() && plan.delete.is_empty() && plan.foreign.is_empty() {
            return Ok(());
        }
        let mut changed = Vec::new();
        self.delete_gone(&plan, &mut changed)?;
        let fetched = self.fetch_all(plan.fetch, &mut changed);
        self.save(&self.manifest.lock_ignoring_poison());
        if !changed.is_empty() {
            let rescan = changed.len() > RESCAN_AT;
            self.tell(Report::Synced { files: changed, rescan });
        }
        fetched
    }

    /// Deletes what `plan` says from the copy and its manifest, noting each file in `changed`.
    fn delete_gone(&self, plan: &Plan, changed: &mut Vec<PathBuf>) -> io::Result<()> {
        if plan.delete.is_empty() && plan.foreign.is_empty() {
            return Ok(());
        }
        let _writing = self.writing();
        let mut round = Round::new(&self.root, &self.beside.join(STAGING))?;
        let touched = self.touched_among(plan.delete.iter().chain(&plan.foreign));
        let mut manifest = self.manifest.lock_ignoring_poison();
        for path in plan.delete.iter().chain(&plan.foreign) {
            if touched.contains(path) {
                continue;
            }
            match round.delete(path) {
                Ok(()) => {
                    changed.push(self.root.join(path));
                    manifest.files.remove(path);
                }
                // It stays in the manifest, so the next round tries again.
                Err(error) => ide_core::diag::report("deleting from a remote copy", error),
            }
        }
        Ok(())
    }

    /// Which of `paths` changed through this Mac since the round began, so that what the round knows of them may be
    /// older than what the copy holds; where there are any, one more round looks at them. Asked under `writing`.
    fn touched_among<'a>(&self, paths: impl Iterator<Item = &'a String>) -> BTreeSet<String> {
        let found: BTreeSet<String> = {
            let touched = self.touched();
            paths.filter(|path| touched.covers(path)).cloned().collect()
        };
        if !found.is_empty() {
            self.control().once_more();
        }
        found
    }

    /// Fetches `files` in batches, noting each file written in `changed`.
    fn fetch_all(&self, files: Vec<(String, Stat)>, changed: &mut Vec<PathBuf>) -> io::Result<()> {
        let mut batch: BTreeMap<String, Stat> = BTreeMap::new();
        let mut bytes = 0u64;
        for (path, stat) in files {
            if !batch.is_empty() && (batch.len() >= BATCH_FILES || bytes + stat.size > BATCH_BYTES) {
                self.fetch_batch(&std::mem::take(&mut batch), changed)?;
                bytes = 0;
            }
            bytes += stat.size;
            batch.insert(path, stat);
        }
        if !batch.is_empty() {
            self.fetch_batch(&batch, changed)?;
        }
        Ok(())
    }

    fn manifest(&self) -> MutexGuard<'_, Manifest> {
        self.manifest.lock_ignoring_poison()
    }

    /// Saves the manifest with the new files of `batch` in it before the copy has them, so that a round after a crash
    /// knows them; no file is as such an entry says, so that round fetches it again or deletes it.
    fn save_expecting(&self, batch: &BTreeMap<String, Stat>) {
        let mut expecting = {
            let manifest = self.manifest();
            if batch.keys().all(|path| manifest.files.contains_key(path)) {
                return;
            }
            manifest.clone()
        };
        let here = Here {
            inode: 0,
            ctime: 0,
            ctime_ns: 0,
            size: 0,
        };
        for (path, there) in batch {
            expecting
                .files
                .entry(path.clone())
                .or_insert(Kept { there: *there, here });
        }
        self.save(&expecting);
    }

    /// Fetches `batch`, holding `writing` only once it arrived, so that a save never waits for the line.
    fn fetch_batch(&self, batch: &BTreeMap<String, Stat>, changed: &mut Vec<PathBuf>) -> io::Result<()> {
        let bytes: u64 = batch.values().map(|stat| stat.size).sum();
        let out = self.long.run_while_it_comes(
            &scripts::archive(&self.folder),
            Some(&names(batch.keys())),
            PACK_LIMIT + Duration::from_secs(bytes / 1_000_000),
            IDLE_LIMIT,
            &self.short,
        )?;
        if out.code == scripts::NO_FOLDER {
            return Err(io::Error::new(io::ErrorKind::NotFound, "the folder there is gone"));
        }
        let _writing = self.writing();
        let mut round = Round::new(&self.root, &self.beside.join(STAGING))?;
        let touched = self.touched_among(batch.keys());
        self.save_expecting(batch);
        let unpacked = unpack(&mut round, &out.stdout, batch, &touched);
        let mut manifest = self.manifest();
        for (path, stat) in unpacked.outside {
            // What the copy held under the name is gone there.
            if manifest.files.contains_key(&path) {
                match round.delete(&path) {
                    Ok(()) => {
                        manifest.files.remove(&path);
                        changed.push(self.root.join(&path));
                    }
                    Err(error) => {
                        ide_core::diag::report("deleting from a remote copy", error);
                        continue;
                    }
                }
            }
            self.refused().insert(path, stat);
        }
        drop(round);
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
        let kept = |manifest: &Manifest| manifest.files.get(rel).copied();
        let before = kept(&self.manifest.lock_ignoring_poison());
        let probed = self
            .probed()?
            .ok_or_else(|| io::Error::other("the copy waits for the user's answer"))?;
        let input = names(std::iter::once(&rel.to_string()));
        let script = scripts::listing_of_input(&self.folder, probed.flavour);
        let out = self.short.run(&script, Some(&input), PROBE_LIMIT, &self.long)?;
        let listed = list::parse(&out.stdout, probed.flavour).map_err(io::Error::other)?;
        let stat = match listed.entries.get(rel) {
            Some(stat) => *stat,
            None if listed.complete => return Err(io::ErrorKind::NotFound.into()),
            None => return Err(io::Error::other("the file there could not be looked at")),
        };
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
        let out = self.short.run_while_it_comes(
            &scripts::archive(&self.folder),
            Some(&input),
            PACK_LIMIT + Duration::from_secs(stat.size / 1_000_000),
            IDLE_LIMIT,
            &self.long,
        )?;
        let _writing = self.writing();
        let mut manifest = self.manifest.lock_ignoring_poison();
        let now = kept(&manifest);
        if now != before {
            // A save or a round was quicker, so what arrived here may be the older content.
            if now.is_none() {
                return Err(io::Error::from(io::ErrorKind::NotFound));
            }
            if asked && manifest.asked.insert(rel.to_string()) {
                self.save(&manifest);
            }
            return Ok(());
        }
        let mut round = Round::new(&self.root, &self.beside.join(STAGING))?;
        let unpacked = unpack(&mut round, &out.stdout, &wanted, &BTreeSet::new());
        drop(round);
        self.touched().add(rel);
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
    /// The links among them that would lead out of the copy, as the listing had them.
    pub(crate) outside: Vec<(String, Stat)>,
}

/// Writes the members of the archive `bytes` that `wanted` asked for into the copy through `round`: a file
/// as a file, a link as a link that stays inside the copy, a second name of a file as a copy of it; everything else,
/// and every path the listing did not name, is refused. What is in `newer` stays as the copy has it.
pub(crate) fn unpack(
    round: &mut Round,
    bytes: &[u8],
    wanted: &BTreeMap<String, Stat>,
    newer: &BTreeSet<String>,
) -> Unpacked {
    let (members, broken) = archive::members(bytes);
    let mut unpacked = Unpacked {
        kept: Vec::new(),
        refused: Vec::new(),
        outside: Vec::new(),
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
        if newer.contains(&rel) {
            continue;
        }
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
            None => {
                if matches!(member, Member::Link { .. }) && stat.is_link() {
                    unpacked.outside.push((rel.clone(), stat));
                }
                unpacked.refused.push(rel);
            }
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
