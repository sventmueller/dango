//! Which issues a maintainer released for work (E600): by the user's click in the app, kept beside the folder's logs with
//! the title and text it covers, or by the intake's label, judged by what the service says about it. Whatever the
//! service does not say means not released, and the issue waits for the click.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use ide_ci::{Account, Changed, Client, Issue, LabelEvidence, LabelSet, Standing};
use ide_factory::release::{IssueRelease, NotReleased, ReleaseHow, state_hash};
use ide_factory::workflow::IssueIntake;
use serde::{Deserialize, Serialize};

use super::store;
use crate::model::automation::ReleaseRefusal;

/// How many issues' labels one read asks about; each takes about five requests.
const MOST: usize = 20;
/// How long an answer that a label does not count holds for an unchanged issue, in seconds; a role may change meanwhile.
const HOLDS: i64 = 60 * 60;

/// The releases the user gave in the app, by the issue's page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Releases {
    releases: BTreeMap<String, KeptRelease>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct KeptRelease {
    pub(super) number: u64,
    #[serde(flatten)]
    pub(super) release: IssueRelease,
}

impl Releases {
    /// The release of `issue`, unless its title or text changed since.
    pub(super) fn of(&self, issue: &Issue) -> Option<&IssueRelease> {
        let kept = &self.releases.get(issue.url())?.release;
        kept.covers(issue.title(), issue.body()).then_some(kept)
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = (&str, &KeptRelease)> {
        self.releases.iter().map(|(url, kept)| (url.as_str(), kept))
    }
}

fn releases_file(project: &Path) -> PathBuf {
    project.join("releases.json")
}

pub(super) fn load(project: &Path) -> io::Result<Releases> {
    store::load(&releases_file(project))
}

/// Keeps `release` of the issue `number` at `url`; a damaged record is set aside at `wall`, whose issues wait again.
pub(super) fn keep(project: &Path, url: &str, number: u64, release: IssueRelease, wall: u64) -> io::Result<()> {
    let file = releases_file(project);
    let mut releases = match load(project) {
        Ok(releases) => releases,
        Err(error) if error.kind() == io::ErrorKind::InvalidData => {
            ide_core::diag::report("reading the releases of issues", error);
            store::set_aside(&file, wall)?;
            Releases::default()
        }
        Err(error) => return Err(error),
    };
    releases
        .releases
        .insert(url.to_string(), KeptRelease { number, release });
    store::write(&file, &releases)
}

/// Whether the label on `issue` is a maintainer's release of its title and text as they read now, under `evidence`.
pub(super) fn judge(issue: &Issue, evidence: &LabelEvidence) -> Result<IssueRelease, NotReleased> {
    let (person, at) = match &evidence.set {
        LabelSet::Not => return Err(NotReleased::NoLabel),
        LabelSet::Unknown | LabelSet::By { person: None, .. } => return Err(NotReleased::UnknownPerson),
        LabelSet::By {
            person: Some(person),
            at,
        } => (person, *at),
    };
    match evidence.standing {
        Standing::Unknown => return Err(NotReleased::UnknownRole),
        Standing::Below => return Err(NotReleased::BelowMaintainer),
        Standing::Maintainer => {}
    }
    if !evidence.same_text {
        return Err(NotReleased::TextChanged);
    }
    let mut unknown = false;
    for changed in [evidence.title, evidence.body] {
        match changed {
            // The services tell whole seconds, so a change in the label's own second may have come after it.
            Changed::At(changed) if changed >= at => return Err(NotReleased::TextChanged),
            Changed::At(_) | Changed::Never => {}
            Changed::Unknown => unknown = true,
        }
    }
    let at = u64::try_from(at).ok().and_then(|at| at.checked_mul(1000));
    match at {
        Some(at) if !unknown => Ok(IssueRelease::new(
            Some(person),
            at,
            ReleaseHow::Label,
            issue.title(),
            issue.body(),
        )),
        _ => Err(NotReleased::UnknownEdits),
    }
}

/// Only a confirmed role may replace the manual approval of an issue.
pub(super) fn maintainer(account: &Account) -> Result<(), ReleaseRefusal> {
    match account.standing {
        Standing::Maintainer => Ok(()),
        Standing::Below => Err(ReleaseRefusal::BelowMaintainer {
            by: account.name.clone(),
        }),
        Standing::Unknown => Err(ReleaseRefusal::Failed {
            message: splat_i18n::t(
                "Die Rolle deines Kontos konnte nicht geprüft werden. Versuche die Freigabe erneut.",
            )
            .into(),
        }),
    }
}

/// The user's click on `issue`, which they saw at `url` in the state `hash`.
pub(super) fn click(
    issue: &Issue,
    url: &str,
    hash: &str,
    account: &Account,
    at: u64,
) -> Result<IssueRelease, ReleaseRefusal> {
    if issue.url() != url || !issue.is_open() {
        return Err(ReleaseRefusal::NotOpen);
    }
    if state_hash(issue.title(), issue.body()) != hash {
        return Err(ReleaseRefusal::TextChanged);
    }
    maintainer(account)?;
    let by = account.name.as_deref();
    Ok(IssueRelease::new(
        by,
        at,
        ReleaseHow::Click,
        issue.title(),
        issue.body(),
    ))
}

/// The user's account at `client`; unknown where the service cannot say.
pub(super) fn account(client: ide_ci::Result<Client>) -> Account {
    client.and_then(|client| client.own_account()).unwrap_or_else(|error| {
        ide_core::diag::report("reading the role of the account that releases an issue", error);
        Account {
            name: None,
            standing: Standing::Unknown,
        }
    })
}

/// The number in an issue's page address, on every service its last part.
pub(super) fn number_of(url: &str) -> Option<u64> {
    url.rsplit('/').next()?.parse().ok()
}

/// Why labels did not count at the last look, by the issue's page.
#[derive(Debug, Clone, Default)]
pub(super) struct Judged(BTreeMap<String, Refusal>);

#[derive(Debug, Clone)]
struct Refusal {
    /// When the issue last changed at that look.
    updated: i64,
    asked: i64,
    why: NotReleased,
}

impl Judged {
    fn known(&self, issue: &Issue, now: i64) -> Option<NotReleased> {
        let refusal = self.0.get(issue.url())?;
        (Some(refusal.updated) == issue.updated() && now < refusal.asked + HOLDS).then_some(refusal.why)
    }

    fn note(&mut self, issue: &Issue, now: i64, why: NotReleased) {
        if let Some(updated) = issue.updated() {
            let refusal = Refusal {
                updated,
                asked: now,
                why,
            };
            self.0.insert(issue.url().to_string(), refusal);
        }
    }

    /// Takes over what a look that began with a copy of this found.
    pub(super) fn absorb(&mut self, newer: Judged) {
        self.0.extend(newer.0);
    }
}

/// What decides about the issues of one read.
pub(super) struct Look<'a> {
    pub(super) client: &'a Client,
    /// The confirmed intake, whose label may count.
    pub(super) intake: Option<&'a IssueIntake>,
    pub(super) kept: &'a Releases,
    pub(super) judged: Judged,
    pub(super) now: i64,
    asked: usize,
    /// The error that ended asking.
    pub(super) stopped: Option<ide_ci::Error>,
}

impl<'a> Look<'a> {
    pub(super) fn new(
        client: &'a Client,
        intake: Option<&'a IssueIntake>,
        kept: &'a Releases,
        judged: Judged,
        now: i64,
    ) -> Look<'a> {
        Look {
            client,
            intake,
            kept,
            judged,
            now,
            asked: 0,
            stopped: None,
        }
    }

    /// The oldest release can be anywhere in the service's list. Only a background batch
    /// continues past the interactive budget, stopping on the first service error.
    pub(super) fn release_for_batch(&mut self, issue: &Issue) -> Result<IssueRelease, NotReleased> {
        if self.asked == MOST {
            self.asked = 0;
        }
        self.release(issue)
    }

    /// The release of `issue`: the user's, else its label's where the project takes that for one.
    pub(super) fn release(&mut self, issue: &Issue) -> Result<IssueRelease, NotReleased> {
        if let Some(release) = self.kept.of(issue) {
            return Ok(release.clone());
        }
        let Some(intake) = self.intake.filter(|intake| intake.label_releases) else {
            return Err(NotReleased::LabelsOff);
        };
        if let Some(why) = self.judged.known(issue, self.now) {
            return Err(why);
        }
        if self.stopped.is_some() || self.asked >= MOST {
            return Err(NotReleased::NotAsked);
        }
        self.asked += 1;
        match self.client.label_evidence(issue, &intake.label) {
            Ok(evidence) => judge(issue, &evidence).inspect_err(|why| self.judged.note(issue, self.now, *why)),
            Err(error) => {
                self.stopped = Some(error);
                Err(NotReleased::NotAsked)
            }
        }
    }
}

#[cfg(test)]
mod tests;
