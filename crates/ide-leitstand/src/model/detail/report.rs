//! The test report of an order in two levels (E225): on top each criterion with the reviewer's judgement, how many
//! checks passed, the costs, and only those deviations that bear on the judgement; below, folded, the notes that do
//! not, commit, fingerprint, the checks' logs, the review rounds and where each turn's work came from.

use ide_core::json::{As, List, Maybe, named_fields};
use ide_factory::evidence::{Deviation, Evidence, GateRecord};
use ide_factory::order::Order;
use ide_factory::verdict::{Judgement, RoundOutcome};
use splat_i18n::{t, tf};

use super::super::list::agent;
use super::super::words;

named_fields! {
    Checks { passed: usize, total: usize }
}

named_fields! {
    Finding { file: String, line: Option<u32>, text: String }
}

/// How the reviewer judged a criterion, or that it has not yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Met,
    NotMet,
    Unclear,
    /// Not judged yet, or judged by no reviewer.
    Open,
}

impl Mark {
    /// The SF Symbol, a shape of its own for each (E101).
    pub fn symbol(self) -> &'static str {
        match self {
            Mark::Met => "checkmark.circle.fill",
            Mark::NotMet => "xmark.circle.fill",
            Mark::Unclear => "questionmark.circle.fill",
            Mark::Open => "circle",
        }
    }

    /// Its word for VoiceOver.
    pub fn words(self) -> &'static str {
        match self {
            Mark::Met => t("erfüllt"),
            Mark::NotMet => t("nicht erfüllt"),
            Mark::Unclear => t("unklar"),
            Mark::Open => t("noch nicht beurteilt"),
        }
    }
}

/// A criterion with the reviewer's last judgement.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Criterion {
    text: String,
    mark: Mark,
    reason: Option<String>,
}

impl Criterion {
    /// "K1 the export holds every row".
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn mark(&self) -> Mark {
        self.mark
    }

    /// The reviewer's reason, once it judged.
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }
}

/// An order's test report as its tab shows it.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Report {
    criteria: Vec<Criterion>,
    /// Checks passed and checks that ran, once any ran.
    #[serde(default, with = "As::<Maybe<Checks>>")]
    checks: Option<(usize, usize)>,
    deviations: Vec<String>,
    notes: Vec<String>,
    validity: Option<String>,
    details: Vec<String>,
    gates: Vec<String>,
    rounds: Vec<String>,
    costs: Vec<String>,
    provenance: Vec<String>,
    /// The last round's findings: file, line and words.
    #[serde(with = "As::<List<Finding>>")]
    findings: Vec<(String, Option<u32>, String)>,
}

impl Report {
    pub fn new(order: &Order) -> Report {
        let evidence = order.review().evidence();
        let all = evidence.map_or_else(|| order.deviations(), Evidence::deviations);
        let (deviations, notes): (Vec<_>, Vec<_>) = all.iter().partition(|d| bears_on_judgement(d));
        let ran: Vec<&GateRecord> = order.review().gates().iter().filter(|g| !g.skipped).collect();
        Report {
            criteria: criteria(order),
            checks: (!ran.is_empty()).then(|| (ran.iter().filter(|g| g.failure.is_none()).count(), ran.len())),
            deviations: deviations.into_iter().map(words::deviation).collect(),
            notes: notes.into_iter().map(words::deviation).collect(),
            validity: evidence.map(|e| match e.invalid() {
                None => t("Prüfbericht gültig").to_string(),
                Some(why) => tf("Prüfbericht ungültig: {}", &[words::invalidation(why)]),
            }),
            details: evidence.map(details).unwrap_or_default(),
            gates: order.review().gates().iter().map(gate_words).collect(),
            rounds: rounds(order),
            costs: costs(order),
            provenance: provenance(order),
            findings: findings(order),
        }
    }

    /// The notes beside each of the hunks of `file` whose new lines start at and run for the pairs in `hunks`: the
    /// last round's findings on those lines, and those of the file without a line beside its first hunk (E224).
    pub fn hunk_notes(&self, file: &str, hunks: &[(u32, u32)]) -> Vec<Vec<String>> {
        let mut notes = vec![Vec::new(); hunks.len()];
        for (_, line, words) in self.findings.iter().filter(|(path, ..)| path == file) {
            let at = match line {
                Some(line) => hunks
                    .iter()
                    .position(|(start, count)| (*start..start + (*count).max(1)).contains(line)),
                None => (!hunks.is_empty()).then_some(0),
            };
            if let Some(at) = at {
                notes[at].push(words.clone());
            }
        }
        notes
    }

    /// Each criterion with the reviewer's last judgement.
    pub fn criteria(&self) -> &[Criterion] {
        &self.criteria
    }

    /// "3 von 4 Prüfungen bestanden", once a check ran.
    pub fn checks(&self) -> Option<String> {
        let (passed, ran) = self.checks?;
        Some(tf(
            "{} von {} Prüfschritten bestanden",
            &[&passed.to_string(), &ran.to_string()],
        ))
    }

    /// What deviates in a way that bears on the judgement, first in the report (R70).
    pub fn deviations(&self) -> &[String] {
        &self.deviations
    }

    /// What the report records without it bearing on the judgement, such as a path without a reliable figure.
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    /// Whether the report is valid, once there is one.
    pub fn validity(&self) -> Option<&str> {
        self.validity.as_deref()
    }

    /// Commit, fingerprint and the checks' pictures.
    pub fn details(&self) -> &[String] {
        &self.details
    }

    /// Each check with result, duration and log excerpt.
    pub fn gates(&self) -> &[String] {
        &self.gates
    }

    /// The reviewer's rounds with verdicts and findings.
    pub fn rounds(&self) -> &[String] {
        &self.rounds
    }

    /// Runtime and spending per station.
    pub fn costs(&self) -> &[String] {
        &self.costs
    }

    /// Where each turn's work came from.
    pub fn provenance(&self) -> &[String] {
        &self.provenance
    }
}

/// Whether `deviation` is one the user weighs before accepting; the others are bookkeeping (E225).
pub(crate) fn bears_on_judgement(deviation: &Deviation) -> bool {
    !matches!(
        deviation,
        Deviation::Unmetered
            | Deviation::QuotaUnknown
            | Deviation::BudgetOvershoot
            | Deviation::BaseUpdated
            | Deviation::TieBreak { .. }
    )
}

/// The criteria with the verdicts of the last round that judged them.
fn criteria(order: &Order) -> Vec<Criterion> {
    let last = order.review().log().iter().rev().find(|r| !r.verdicts.is_empty());
    order
        .criteria()
        .iter()
        .map(|criterion| {
            let verdict = last.and_then(|round| round.verdicts.iter().find(|v| v.id == criterion.id()));
            Criterion {
                text: format!("{} {}", criterion.id(), criterion.text()),
                mark: verdict.map_or(Mark::Open, |v| Mark::of(v.verdict)),
                reason: verdict.map(|v| v.reason.clone()).filter(|r| !r.trim().is_empty()),
            }
        })
        .collect()
}

fn details(evidence: &Evidence) -> Vec<String> {
    let mut lines = vec![
        tf("Commit {}", &[&evidence.commit()[..evidence.commit().len().min(12)]]),
        tf(
            "Fingerabdruck {}",
            &[&evidence.fingerprint()[..evidence.fingerprint().len().min(16)]],
        ),
    ];
    lines.extend(evidence.images().iter().map(|image| tf("Bild: {}", &[image])));
    lines
}

fn costs(order: &Order) -> Vec<String> {
    order
        .costs()
        .iter()
        .filter_map(|cost| {
            let station = cost.station?;
            Some(tf(
                "{}: {} · {}",
                &[
                    words::station(station),
                    &words::duration(cost.runtime_ms),
                    &words::spend(&cost.spend),
                ],
            ))
        })
        .collect()
}

fn provenance(order: &Order) -> Vec<String> {
    order
        .provenance()
        .iter()
        .map(|p| {
            let who = agent(Some(&p.agent.to_string()), p.model.as_deref());
            let commit = p.commit.as_deref().map_or("", |c| &c[..c.len().min(8)]);
            tf("{}: {} {}", &[words::role(p.role), &who, commit])
                .trim_end()
                .to_string()
        })
        .collect()
}

fn gate_words(record: &GateRecord) -> String {
    let name = words::gate_step(record.step, &record.name);
    let result = match (&record.failure, record.skipped) {
        (_, true) => t("übersprungen").to_string(),
        (Some(failure), false) => tf("gescheitert: {}", &[&words::gate_failure(failure)]),
        (None, false) => t("bestanden").to_string(),
    };
    let mut line = tf("{}: {}", &[&name, &result]);
    if let Some(command) = &record.command {
        line = tf("{} · {}", &[&line, &words::duration(command.duration_ms)]);
        let excerpt = command.excerpt.trim();
        if !excerpt.is_empty() {
            line = format!("{line}\n{excerpt}");
        }
    }
    line
}

fn findings(order: &Order) -> Vec<(String, Option<u32>, String)> {
    order
        .review()
        .log()
        .last()
        .map(|round| {
            round
                .findings
                .iter()
                .map(|f| {
                    let place = f.line.map_or_else(String::new, |line| {
                        format!("{}: ", tf("Zeile {}", &[&line.to_string()]))
                    });
                    let words = format!("{} ({}): {place}{}", t("Befund"), severity(f.severity), f.text);
                    (f.file.clone(), f.line, words)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn severity(severity: ide_factory::verdict::Severity) -> &'static str {
    match severity {
        ide_factory::verdict::Severity::Low => t("niedrig"),
        ide_factory::verdict::Severity::Medium => t("mittel"),
        ide_factory::verdict::Severity::High => t("hoch"),
    }
}

fn rounds(order: &Order) -> Vec<String> {
    order
        .review()
        .log()
        .iter()
        .enumerate()
        .map(|(index, round)| {
            let outcome = match &round.outcome {
                RoundOutcome::Passed => t("bestanden").to_string(),
                RoundOutcome::Rework { not_met } => tf("zurück an den Builder: {}", &[&not_met.join(", ")]),
                RoundOutcome::Unclear { criteria } => tf("unklar: {}", &[&criteria.join(", ")]),
                RoundOutcome::Invalid { duplicates } => {
                    tf("ungültig, doppelt beurteilt: {}", &[&duplicates.join(", ")])
                }
            };
            let mut lines = vec![tf("Runde {}: {}", &[&(index + 1).to_string(), &outcome])];
            for verdict in &round.verdicts {
                lines.push(tf(
                    "{}: {} – {}",
                    &[&verdict.id, Mark::of(verdict.verdict).words(), &verdict.reason],
                ));
            }
            for finding in &round.findings {
                let place = finding
                    .line
                    .map_or_else(|| finding.file.clone(), |line| format!("{}:{line}", finding.file));
                lines.push(tf("Befund {}: {}", &[&place, &finding.text]));
            }
            lines.join("\n")
        })
        .collect()
}

impl Mark {
    fn of(judgement: Judgement) -> Mark {
        match judgement {
            Judgement::Met => Mark::Met,
            Judgement::NotMet => Mark::NotMet,
            Judgement::Unclear => Mark::Unclear,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_deviations_that_bear_on_the_judgement_stay_on_top() {
        assert!(bears_on_judgement(&Deviation::SecretsNotChecked));
        assert!(bears_on_judgement(&Deviation::SameVendorReview));
        assert!(bears_on_judgement(&Deviation::ByHand));
        assert!(!bears_on_judgement(&Deviation::QuotaUnknown));
        assert!(!bears_on_judgement(&Deviation::Unmetered));
        assert!(!bears_on_judgement(&Deviation::BaseUpdated));
    }
}

#[cfg(test)]
mod hunk_tests {
    use super::*;

    #[test]
    fn a_finding_stands_beside_the_hunk_of_its_line_and_one_without_a_line_beside_the_first() {
        let report = Report {
            findings: vec![
                ("src/a.rs".into(), Some(14), "late".into()),
                ("src/a.rs".into(), None, "general".into()),
                ("src/a.rs".into(), Some(99), "elsewhere".into()),
                ("src/b.rs".into(), Some(1), "other file".into()),
            ],
            ..Report::default()
        };
        let notes = report.hunk_notes("src/a.rs", &[(1, 5), (12, 4)]);
        assert_eq!(notes, vec![vec!["general".to_string()], vec!["late".to_string()]]);
    }
}
