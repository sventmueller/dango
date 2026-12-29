//! The Leitstand's words in the user's language (E141): stations, conditions and their reasons, deviations, gates,
//! refusals and the sheet's problems, all of them typed values of `ide_factory` until here.

use ide_factory::budget::{BudgetScope, Spend, Unit};
use ide_factory::evidence::{Deviation, Invalidation};
use ide_factory::gates::{GateFailure, GateStep};
use ide_factory::ids::BranchName;
use ide_factory::options::{ChangeRefusal, OptionProblem, SheetNote};
use ide_factory::panel::{Hold, Row};
use ide_factory::split::SplitProblem;
use ide_factory::station::{
    Condition, FailReason, PauseReason, PredecessorStop, RiskClass, Role, Station, TakeOverBlocker, WaitReason,
};
use ide_factory::workflow::recurring::Interval;
use ide_factory::workflow::rules::Loosening;
use ide_factory::workflow::{Expected, WorkflowError, WorkflowErrorKind};
use ide_factory::{Order, Refusal, Refused};
use splat_i18n::{t, tf};

mod release;
mod restored;
mod steps;

pub use release::{no_order, not_released, release_refusal, released_by};
pub use restored::restore_problem;

pub fn station(station: Station) -> &'static str {
    match station {
        Station::Intake => t("Eingang"),
        Station::Spec => t("Spezifikation"),
        Station::Build => t("Bau"),
        Station::Review => t("Prüfung"),
        Station::Acceptance => t("Abnahme"),
        Station::TakeOver => t("Übernahme"),
        Station::Done => t("Erledigt"),
    }
}

pub fn role(role: Role) -> &'static str {
    match role {
        Role::Planner => t("Planer"),
        Role::Builder => t("Builder"),
        Role::Reviewer => t("Prüfer"),
        Role::Scout => t("Helfer"),
    }
}

pub fn risk(class: RiskClass) -> &'static str {
    match class {
        RiskClass::Low => t("niedrig"),
        RiskClass::Medium => t("mittel"),
        RiskClass::High => t("hoch"),
    }
}

/// How a condition looks: its shape and words, never its colour alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    /// The factory works on it.
    Running,
    /// It waits for the user: the red dot.
    Waiting,
    /// It paused by itself.
    Paused,
    /// Its station failed.
    Failed,
    /// The user aborted it.
    Aborted,
    /// It is taken over.
    Done,
}

impl Tone {
    pub fn of(station: Station, condition: &Condition) -> Tone {
        match condition {
            _ if station == Station::Done => Tone::Done,
            Condition::Running => Tone::Running,
            Condition::Waiting(_) => Tone::Waiting,
            Condition::Paused(_) => Tone::Paused,
            Condition::Failed(_) => Tone::Failed,
            Condition::Aborted => Tone::Aborted,
        }
    }

    /// The SF Symbol that shows it, a different shape for each tone.
    pub fn symbol(self) -> &'static str {
        match self {
            Tone::Running => "play.circle",
            Tone::Waiting => "exclamationmark.circle.fill",
            Tone::Paused => "pause.circle",
            Tone::Failed => "xmark.octagon",
            Tone::Aborted => "slash.circle",
            Tone::Done => "checkmark.circle",
        }
    }

    /// Its word, which VoiceOver reads with the symbol.
    pub fn word(self) -> &'static str {
        match self {
            Tone::Running => t("läuft"),
            Tone::Waiting => t("wartet"),
            Tone::Paused => t("pausiert"),
            Tone::Failed => t("gescheitert"),
            Tone::Aborted => t("abgebrochen"),
            Tone::Done => t("erledigt"),
        }
    }
}

/// What a condition says, with its reason: "wartet: Nachweis abnehmen".
pub fn condition(station: Station, condition: &Condition) -> String {
    let tone = Tone::of(station, condition);
    let reason = match condition {
        _ if tone == Tone::Done => None,
        Condition::Running | Condition::Aborted => None,
        Condition::Waiting(why) => Some(wait(why)),
        Condition::Paused(why) => Some(pause(why)),
        Condition::Failed(why) => Some(fail(why)),
    };
    match reason {
        Some(reason) => tf("{}: {}", &[tone.word(), &reason]),
        None => tone.word().to_string(),
    }
}

/// What a condition says, or why an order that runs is held back for now.
pub fn status(station: Station, condition: &Condition, held: Option<&Hold>) -> String {
    match held {
        Some(Hold::Slot { limit }) => tf("eingereiht: höchstens {} Aufträge gleichzeitig", &[&limit.to_string()]),
        Some(Hold::Overlap { title }) => tf("eingereiht: erlaubte Pfade überschneiden sich mit „{}“", &[title]),
        Some(Hold::Queue { branch }) => tf("eingereiht: Übernahme in {} nach dem Auftrag davor", &[branch.as_str()]),
        Some(Hold::Predecessors { titles }) => tf("eingereiht: wartet auf {}", &[&quoted(titles)]),
        Some(Hold::Parts { finished, total }) => tf(
            "läuft in Teilaufträgen: {} von {} fertig",
            &[&finished.to_string(), &total.to_string()],
        ),
        None => self::condition(station, condition),
    }
}

/// What the order of `row` does or why it does nothing.
pub fn row_status(row: &Row) -> String {
    if row.newer() {
        return newer().into();
    }
    status(row.station(), row.condition(), row.held())
}

pub fn order_condition(order: &Order) -> String {
    if order.newer() {
        return newer().into();
    }
    if let (Condition::Aborted, Some(fault)) = (order.condition(), order.work().cleanup_fault()) {
        return tf(
            "{}: {}",
            &[
                &condition(order.station(), &Condition::Aborted),
                &super::faults::words(fault),
            ],
        );
    }
    condition(order.station(), order.condition())
}

/// Said of an order whose log a newer build went on with.
fn newer() -> &'static str {
    t("nur lesbar: von einer neueren Version fortgesetzt")
}

/// Why an order waits for the user.
pub fn wait(reason: &WaitReason) -> String {
    match reason {
        WaitReason::SpecApproval => t("Spezifikation freigeben").into(),
        WaitReason::Acceptance => t("Prüfbericht abnehmen").into(),
        WaitReason::Question { .. } => t("Rückfrage des Agenten").into(),
        WaitReason::CancelledTurn => t("Zug abgebrochen").into(),
        WaitReason::CriteriaObjection { .. } => t("Einwand des Builders gegen die Kriterien").into(),
        WaitReason::AgentConfigChanged { paths } => tf("Agenten-Konfiguration geändert: {}", &[&paths.join(", ")]),
        WaitReason::LateSpecApproval => t("Spezifikation nachträglich freigeben").into(),
        WaitReason::RefsChanged { refs } => tf("Refs des Repositorys geändert: {}", &[&refs.join(", ")]),
        WaitReason::GateCommandsChanged => t("Prüfbefehle geändert, bitte bestätigen").into(),
        WaitReason::NoGatePlan => t("Kein Prüfplan").into(),
        WaitReason::NoReviewer => t("Kein Prüfer eines anderen Herstellers bereit").into(),
        WaitReason::NoAgent => t("Kein Agent der Rolle bereit").into(),
        WaitReason::Unclear => t("Prüfer unsicher").into(),
        WaitReason::ReviewRoundsSpent => t("Prüfrunden aufgebraucht").into(),
        WaitReason::ByHand => t("Von Hand").into(),
        WaitReason::TakeOverBlocked {
            blocker: TakeOverBlocker::OtherBranch(Some(branch)),
        } => tf("Arbeitskopie auf Branch {}", &[branch.as_str()]),
        WaitReason::TakeOverBlocked {
            blocker: TakeOverBlocker::OtherBranch(None),
        } => t("Arbeitskopie auf keinem Branch").into(),
        WaitReason::TakeOverBlocked {
            blocker: TakeOverBlocker::Dirty,
        } => t("Arbeitskopie hat uncommittete Änderungen").into(),
        WaitReason::Clarification { .. } => t("Rückfragen des Planers").into(),
        WaitReason::SplitApproval => t("Aufteilung freigeben").into(),
        WaitReason::PredecessorStopped { stop, .. } => match stop {
            PredecessorStop::Failed => t("Vorgänger gescheitert").into(),
            PredecessorStop::Aborted => t("Vorgänger abgebrochen").into(),
            PredecessorStop::BranchKept => t("Vorgänger nur als Branch behalten").into(),
        },
    }
}

/// Titles as a list in quotes: "„A“, „B“".
fn quoted(titles: &[String]) -> String {
    titles
        .iter()
        .map(|title| format!("„{title}“"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn pause(reason: &PauseReason) -> String {
    match reason {
        PauseReason::Budget { scope } => tf("Budget aufgebraucht ({})", &[&budget_scope(scope)]),
        PauseReason::Quota => t("Kontingent erschöpft").into(),
        PauseReason::Sleep => t("Mac schläft").into(),
        PauseReason::AppEnded => t("App beendet").into(),
        PauseReason::LogUnwritable => t("Protokoll nicht schreibbar").into(),
        PauseReason::InvalidWorkflow => t("Workflow-Datei ungültig").into(),
        PauseReason::NoWindow => t("Kein Fenster des Ordners").into(),
        PauseReason::StreamGap => t("Lücke im Ereignisstrom").into(),
    }
}

fn budget_scope(scope: &BudgetScope) -> String {
    match scope {
        BudgetScope::Order => t("Auftrag").into(),
        BudgetScope::Day => t("Tag").into(),
        BudgetScope::Provider(service) => service.clone(),
    }
}

pub fn fail(reason: &FailReason) -> String {
    match reason {
        FailReason::AttemptsSpent => t("Alle Versuche gescheitert").into(),
        FailReason::TurnsSpent => t("Züge aufgebraucht").into(),
        FailReason::Effect { effect, fault } => tf("{}: {}", &[steps::step(effect), &super::faults::words(fault)]),
    }
}

pub fn deviation(deviation: &Deviation) -> String {
    match deviation {
        Deviation::SecretsNotChecked => t("Secrets nicht geprüft (gitleaks fehlt)").into(),
        Deviation::AgentConfigChanged { paths } => tf("Agenten-Konfiguration geändert: {}", &[&paths.join(", ")]),
        Deviation::ChecksChanged { paths } => tf("Prüfrelevante Dateien geändert: {}", &[&paths.join(", ")]),
        Deviation::SameVendorReview => t("Prüfung ohne Herstellerwechsel").into(),
        Deviation::AgentSwitched { role: r, from, to } => tf(
            "Agentenwechsel als {}: {} → {}",
            &[role(*r), &from.to_string(), &to.to_string()],
        ),
        Deviation::ModelSwitched { role: r, model } => tf("Modellwechsel als {}: {}", &[role(*r), model]),
        Deviation::Interventions { count } => tf("Eingriffe: {}", &[&count.to_string()]),
        Deviation::ByHand => t("Von Hand bearbeitet").into(),
        Deviation::Unmetered => t("Verbrauch ohne verlässliche Zahl").into(),
        Deviation::BudgetOvershoot => t("Budget um einen Zug überschritten").into(),
        Deviation::QuotaUnknown => t("Kontingent unbekannt").into(),
        Deviation::CredentialsCopied => t("Dateien mit Zugangsdaten mitkopiert").into(),
        Deviation::BaseUpdated => t("Basis aktualisiert").into(),
        Deviation::TieBreak {
            role: r,
            chosen,
            over,
            percent,
            over_percent,
        } => tf(
            "Gleichstand als {} nach Erstdurchlaufquote entschieden: {} ({} %) vor {} ({} %)",
            &[
                role(*r),
                &agent(Some(&chosen.agent.to_string()), chosen.model.as_deref()),
                &percent.to_string(),
                &agent(Some(&over.agent.to_string()), over.model.as_deref()),
                &over_percent.to_string(),
            ],
        ),
    }
}

/// "claude · opus", "claude", or nothing before any agent worked.
pub fn agent(agent: Option<&str>, model: Option<&str>) -> String {
    match (agent, model) {
        (Some(agent), Some(model)) => format!("{agent} · {model}"),
        (Some(agent), None) => agent.to_string(),
        (None, _) => String::new(),
    }
}

pub fn invalidation(why: Invalidation) -> &'static str {
    match why {
        Invalidation::Tree => t("Stand geändert"),
        Invalidation::Rules => t("Regelsatz geändert"),
        Invalidation::Base => t("Basis geändert"),
        Invalidation::Manifest => t("Eingaben geändert"),
        Invalidation::Criteria => t("Kriterien geändert"),
        Invalidation::ByHand => t("Von Hand bearbeitet"),
        Invalidation::PartialAcceptance => t("Abschnitte verworfen"),
    }
}

/// Why G2 is asked again for an order taken over into `branch`, after `why` voided the state the user accepted;
/// `reviewed` whether a reviewer judges the order beside its gates.
pub fn reacceptance(why: Invalidation, branch: Option<&BranchName>, reviewed: bool) -> String {
    match (why, branch) {
        (Invalidation::Base, Some(branch)) if !reviewed => tf(
            "Erneut abzunehmen: Seit deiner Abnahme hat sich {} geändert. Die Übernahme hat den neuen Stand eingemischt, die Prüfschritte haben ihn geprüft.",
            &[branch.as_str()],
        ),
        (other, _) if !reviewed => tf(
            "Erneut abzunehmen: Der abgenommene Stand gilt nicht mehr ({}). Die Prüfschritte haben den neuen Stand geprüft.",
            &[invalidation(other)],
        ),
        (Invalidation::Base, Some(branch)) => tf(
            "Erneut abzunehmen: Seit deiner Abnahme hat sich {} geändert. Die Übernahme hat den neuen Stand eingemischt, Prüfschritte und Prüfer haben ihn geprüft.",
            &[branch.as_str()],
        ),
        (other, _) => tf(
            "Erneut abzunehmen: Der abgenommene Stand gilt nicht mehr ({}). Prüfschritte und Prüfer haben den neuen Stand geprüft.",
            &[invalidation(other)],
        ),
    }
}

/// The name of a step of the review row; a gate command's is its own.
pub fn gate_step(step: GateStep, name: &str) -> String {
    match step {
        GateStep::PathScope => t("Erlaubte Pfade").into(),
        GateStep::Secrets => t("Secrets-Prüfung").into(),
        GateStep::Command(_) => name.to_string(),
        GateStep::Reviewer => t("Prüfer").into(),
    }
}

pub fn gate_failure(failure: &GateFailure) -> String {
    match failure {
        GateFailure::OutsideScope { paths } => tf("Außerhalb der erlaubten Pfade: {}", &[&paths.join(", ")]),
        GateFailure::Secrets { count } => tf("Secrets gefunden: {}", &[&count.to_string()]),
        GateFailure::Exit { code } => tf("Exit-Status {}", &[&code.to_string()]),
        GateFailure::TimedOut => t("Zeit überschritten").into(),
        GateFailure::OutputCut => t("Ausgabe zu lang").into(),
        GateFailure::Ended => t("Ohne Status beendet").into(),
        GateFailure::NoTests => t("Keine Tests ausgeführt").into(),
        GateFailure::Reviewer { not_met } => tf("Nicht erfüllt: {}", &[&not_met.join(", ")]),
        GateFailure::LeftBehind { paths } => tf("Hinterlassene Dateien: {}", &[&paths.join(", ")]),
    }
}

/// What `spend` used, in the units that counted: "1,20 $ · 34000 Tokens".
pub fn spend(spend: &Spend) -> String {
    let mut parts = Vec::new();
    if spend.dollars() > 0.0 {
        parts.push(dollars(spend.dollars()));
    }
    if spend.tokens() > 0 {
        parts.push(tf("{} Tokens", &[&spend.tokens().to_string()]));
    }
    if spend.window_share() > 0.0 {
        parts.push(tf("{} % Fenster", &[&format!("{:.0}", spend.window_share() * 100.0)]));
    }
    if parts.is_empty() {
        return t("nichts").into();
    }
    parts.join(" · ")
}

/// An amount of US dollars to the cent, with the decimal separator and the currency's place of the user's language.
pub fn dollars(amount: f64) -> String {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a budget or a spending, never negative and far below 2^64 cents"
    )]
    let cents = (amount.max(0.0) * 100.0).round() as u64;
    tf("{},{} $", &[&(cents / 100).to_string(), &format!("{:02}", cents % 100)])
}

pub fn unit(unit: Unit) -> &'static str {
    match unit {
        Unit::Dollars => t("Dollar"),
        Unit::Tokens => t("Tokens"),
        Unit::WindowShare => t("Fensteranteil"),
    }
}

/// A span of time, to the minute once it is longer than one: "45 s", "12 min", "2 h 5 min".
pub fn duration(ms: u64) -> String {
    let seconds = ms / 1000;
    if seconds < 60 {
        return tf("{} s", &[&seconds.to_string()]);
    }
    let minutes = seconds / 60;
    if minutes < 60 {
        return tf("{} min", &[&minutes.to_string()]);
    }
    tf(
        "{} h {} min",
        &[&(minutes / 60).to_string(), &(minutes % 60).to_string()],
    )
}

/// An amount of disk space.
pub fn bytes(bytes: u64) -> String {
    const GIB: u64 = 1 << 30;
    const MIB: u64 = 1 << 20;
    if bytes >= GIB {
        tf("{} GB", &[&format!("{:.1}", ratio(bytes, GIB))])
    } else {
        tf("{} MB", &[&(bytes / MIB).to_string()])
    }
}

#[expect(clippy::cast_precision_loss, reason = "a size shown to one decimal")]
fn ratio(a: u64, b: u64) -> f64 {
    a as f64 / b as f64
}

pub fn refusal(refusal: &Refusal) -> String {
    match &refusal.why {
        Refused::UnknownOrder => t("Diesen Auftrag gibt es nicht mehr.").into(),
        Refused::Exists => t("Einen Auftrag mit dieser Kennung gibt es schon.").into(),
        Refused::Sheet { check } => check.problems.iter().map(problem).collect::<Vec<_>>().join(" "),
        Refused::NotNow => t("Das geht an dieser Stelle des Auftrags nicht.").into(),
        Refused::StaleEvidence => t("Der Prüfbericht ist nicht mehr aktuell.").into(),
        Refused::OpenDiffFirst => t("Bei hoher Risikoklasse zuerst den Diff öffnen.").into(),
        Refused::Option { refusal } => change_refusal(refusal),
        Refused::StaleConfirmation => t("Die Prüfbefehle haben sich inzwischen geändert.").into(),
        Refused::Split { problem } => split_problem(problem),
    }
}

/// Why a split cannot stand, with its parts counted from one.
pub fn split_problem(problem: &SplitProblem) -> String {
    let n = |part: &usize| part.saturating_add(1).to_string();
    match problem {
        SplitProblem::Unreadable => t("Die Aufteilung lässt sich nicht lesen.").into(),
        SplitProblem::TooFew { .. } => t("Es bleibt kein Teilauftrag übrig.").into(),
        SplitProblem::TooMany { count } => tf("{} Teilaufträge sind zu viele.", &[&count.to_string()]),
        SplitProblem::MissingTitle { part } => tf("Teilauftrag {} hat keinen Titel.", &[&n(part)]),
        SplitProblem::MissingCriteria { part } => tf("Teilauftrag {} hat kein Kriterium.", &[&n(part)]),
        SplitProblem::BadScope { part, pattern, .. } => {
            tf("Teilauftrag {}: Das Muster „{}“ ist ungültig.", &[&n(part), pattern])
        }
        SplitProblem::SelfDependency { part } => tf("Teilauftrag {} baut auf sich selbst auf.", &[&n(part)]),
        SplitProblem::UnknownDependency { part, after } => tf(
            "Teilauftrag {} baut auf Teilauftrag {} auf, den es nicht gibt.",
            &[&n(part), &n(after)],
        ),
        SplitProblem::Cycle { parts } => {
            let list: Vec<String> = parts.iter().map(n).collect();
            tf(
                "Die Teilaufträge {} bauen im Kreis aufeinander auf.",
                &[&list.join(", ")],
            )
        }
        SplitProblem::Nested => t("Ein Teilauftrag lässt sich nicht noch einmal aufteilen.").into(),
        SplitProblem::UnknownPart { part } => tf("Teilauftrag {} gibt es nicht.", &[&n(part)]),
        SplitProblem::MergeWithItself { part } => tf(
            "Teilauftrag {} lässt sich nicht mit sich selbst zusammenlegen.",
            &[&n(part)],
        ),
    }
}

pub fn change_refusal(refusal: &ChangeRefusal) -> String {
    match refusal {
        ChangeRefusal::StationBegun { station: s } => tf("Die Station {} hat schon begonnen.", &[station(*s)]),
        ChangeRefusal::BelowSpent { unit: u } => tf("Weniger als schon verbraucht ({}).", &[unit(*u)]),
        ChangeRefusal::Problem { problem: p } => problem(p),
    }
}

/// What keeps the sheet's order from starting.
pub fn problem(problem: &OptionProblem) -> String {
    match problem {
        OptionProblem::MissingTitle => t("Der Titel fehlt.").into(),
        OptionProblem::MissingGoal => t("Das Ziel fehlt.").into(),
        OptionProblem::MissingCriteria => t("Mindestens ein Kriterium fehlt.").into(),
        OptionProblem::BadScope { pattern, message } => tf("Das Muster „{}“ ist ungültig: {}", &[pattern, message]),
        OptionProblem::CannotTakeRole { role: r } => tf("Der gewählte Agent kann nicht {} sein.", &[role(*r)]),
        OptionProblem::SameVendor => t("Builder und Prüfer stammen vom selben Hersteller.").into(),
        OptionProblem::SkipNeedsLowRisk => t("Ohne Freigabe nur bei Risikoklasse niedrig.").into(),
        OptionProblem::SkipNotAllowed => t("Das Projekt erlaubt keine Spezifikation ohne Freigabe.").into(),
        OptionProblem::SkipNotForIssues => {
            t("Bei Aufträgen aus Issues lässt sich die Freigabe nicht überspringen.").into()
        }
        OptionProblem::InvalidWorkflow => t("Die Workflow-Datei ist ungültig.").into(),
        OptionProblem::SecretInAttachment { path } => tf(
            "Der Anhang „{}“ enthält etwas, das wie ein Geheimnis aussieht.",
            &[path],
        ),
        OptionProblem::Services { why } => super::services::refusal(*why).into(),
        OptionProblem::MissingAttachment { path } => tf("Der Anhang „{}“ lässt sich nicht lesen.", &[path]),
        OptionProblem::UncheckedAttachment { path } => tf(
            "Der Anhang „{}“ lässt sich nicht auf Geheimnisse prüfen: gitleaks fehlt oder scheitert.",
            &[path],
        ),
    }
}

/// What the sheet says without keeping the order from starting.
pub fn note(note: &SheetNote) -> &'static str {
    match note {
        SheetNote::StartsAtHead => {
            t("Die Arbeitskopie hat uncommittete Änderungen; der Auftrag beginnt ohne sie bei HEAD.")
        }
        SheetNote::WithoutVendorChange => t("Ohne Herstellerwechsel: Der Prüfer stammt vom Hersteller eines Builders."),
    }
}

/// The four steps of an order as the empty Software Factory tab explains them: an SF Symbol, a title and a sentence
/// each.
pub fn steps() -> [(&'static str, &'static str, String); 4] {
    [
        (
            "square.and.pencil",
            t("Beschreiben"),
            t("Du beschreibst ein Ziel und woran man erkennt, dass es erreicht ist.").into(),
        ),
        (
            "list.bullet.clipboard",
            t("Planen"),
            t("Sind Agenten zweier Hersteller bereit, schreibt ein Planer daraus eine Spezifikation mit prüfbaren Kriterien, die du freigibst.").into(),
        ),
        (
            "hammer",
            t("Bauen und prüfen"),
            t("Ein Agent baut in einer eigenen Kopie des Projekts. Die Prüfbefehle des Projekts und ein Prüfer eines anderen Herstellers prüfen das Ergebnis.").into(),
        ),
        (
            "checkmark.seal",
            t("Abnehmen"),
            tf(
                "Du liest den Prüfbericht und den Diff und entscheidest, was in deinen Branch kommt. Ohne deine Abnahme übernimmt {} nichts.",
                &[ide_product::NAME],
            ),
        ),
    ]
}

/// What a work order is, under "Noch kein Auftrag" in the panel and above the steps in the tab.
pub fn order_explained() -> String {
    tf(
        "Ein Auftrag ist ein Ziel mit prüfbaren Kriterien, das {} in einem eigenen Worktree baut und prüft.",
        &[ide_product::NAME],
    )
}

/// What a loosening the workflow file asks for allows, for the user to confirm on this Mac.
pub fn loosening(loosening: &Loosening) -> String {
    match loosening {
        Loosening::SkipSpecApproval => {
            t("Die Workflow-Datei lässt Aufträge niedriger Risikoklasse ohne Freigabe der Spezifikation laufen.").into()
        }
        Loosening::IssueIntake { intake } if intake.label_releases => tf(
            "Die Workflow-Datei nimmt Issues mit dem Label „{}“ von {} automatisch als Aufträge an. Setzt ein Maintainer das Label, gilt das als Freigabe des Issues.",
            &[&intake.label, &intake.authors.join(", ")],
        ),
        Loosening::IssueIntake { intake } => tf(
            "Die Workflow-Datei nimmt freigegebene Issues mit dem Label „{}“ von {} automatisch als Aufträge an.",
            &[&intake.label, &intake.authors.join(", ")],
        ),
        Loosening::ReviewerPreferred => t("Die Workflow-Datei lässt einen Prüfer desselben Herstellers zu.").into(),
        Loosening::CopyCredentials { paths } => tf(
            "Die Workflow-Datei kopiert Dateien mit Zugangsdaten in die Worktrees: {}",
            &[&paths.join(", ")],
        ),
        Loosening::Tools { role, tools } => tf(
            "Die Workflow-Datei schaltet für die Rolle {} Werkzeuge ein: {}",
            &[self::role(*role), &tools.join(", ")],
        ),
        Loosening::RecurringOrders { orders } => {
            let list: Vec<String> = orders
                .iter()
                .map(|o| tf("„{}“ ({})", &[o.title(), &interval(o.interval())]))
                .collect();
            tf(
                "Die Workflow-Datei legt wiederkehrende Aufträge selbst an: {}",
                &[&list.join(", ")],
            )
        }
    }
}

/// How often a recurring order comes: "wöchentlich", "alle 14 Tage".
pub fn interval(interval: Interval) -> String {
    match interval {
        Interval::Daily => t("täglich").into(),
        Interval::Weekly => t("wöchentlich").into(),
        Interval::Days(days) => tf("alle {} Tage", &[&days.to_string()]),
    }
}

/// What is wrong with the workflow file, with its key and place.
pub fn workflow_error(error: &WorkflowError) -> String {
    let what = match &error.kind {
        WorkflowErrorKind::Syntax { message } => tf("Kein gültiges TOML: {}", &[message]),
        WorkflowErrorKind::UnknownKey => t("Unbekannter Schlüssel").into(),
        WorkflowErrorKind::WrongKind { expected } => tf("Erwartet: {}", &[&expected_words(expected)]),
        WorkflowErrorKind::NewerVersion { found, supported } => tf(
            "Version {} ist neuer als die gelesene Version {}",
            &[&found.to_string(), &supported.to_string()],
        ),
        WorkflowErrorKind::Pattern { pattern, message } => tf("Das Muster „{}“ ist ungültig: {}", &[pattern, message]),
        WorkflowErrorKind::EmptyCommand => t("Prüfbefehl ohne Befehl").into(),
        WorkflowErrorKind::DuplicateGate { name } => tf("Zwei Prüfbefehle heißen „{}“", &[name]),
        WorkflowErrorKind::CopyOutsideRepository { path } => tf("„{}“ liegt außerhalb des Repositorys", &[path]),
        WorkflowErrorKind::CopyWholeRepository { path } => tf("„{}“ ist das ganze Repository", &[path]),
        WorkflowErrorKind::ImagesInsideRepository { path } => tf("„{}“ liegt im Repository", &[path]),
        WorkflowErrorKind::BadVariableName { name } => tf("„{}“ ist kein gültiger Variablenname", &[name]),
        WorkflowErrorKind::Missing => t("Fehlt oder ist leer").into(),
        WorkflowErrorKind::BadInterval { value } => tf(
            "„{}“ ist kein Abstand; erlaubt sind daily, weekly oder Tage wie 14d",
            &[value],
        ),
        WorkflowErrorKind::DuplicateRecurring { title } => tf("Zwei wiederkehrende Aufträge heißen „{}“", &[title]),
    };
    match (error.key.is_empty(), error.line) {
        (true, None) => what,
        (true, Some(line)) => tf("Zeile {}: {}", &[&line.to_string(), &what]),
        (false, None) => tf("{}: {}", &[&error.key, &what]),
        (false, Some(line)) => tf("{} (Zeile {}): {}", &[&error.key, &line.to_string(), &what]),
    }
}

fn expected_words(expected: &Expected) -> String {
    match expected {
        Expected::Text => t("ein Text").into(),
        Expected::Count => t("eine ganze Zahl").into(),
        Expected::Number => t("eine Zahl").into(),
        Expected::Switch => t("true oder false").into(),
        Expected::Texts => t("eine Liste von Texten").into(),
        Expected::Table => t("eine Tabelle").into(),
        Expected::Tables => t("eine Liste von Tabellen").into(),
        Expected::OneOf(words) => words.join(", "),
    }
}

/// When `role` runs, beside its list in the project's dialog.
pub fn role_when(role: ide_factory::station::Role) -> &'static str {
    use ide_factory::station::Role;
    match role {
        Role::Planner => t("Läuft bei Ablauf „Mit Planung“."),
        Role::Builder => t("Läuft in jedem Auftrag."),
        Role::Reviewer => t("Läuft, wenn ein zweiter Hersteller bereit ist."),
        Role::Scout => t("Läuft für Regelvorschläge."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dollars_go_to_the_cent_through_the_language_s_pattern() {
        assert_eq!(dollars(1.2), tf("{},{} $", &["1", "20"]));
        assert_eq!(dollars(0.05), tf("{},{} $", &["0", "05"]));
        assert_eq!(dollars(12.0), tf("{},{} $", &["12", "00"]));
    }

    #[test]
    fn spans_of_time_read_to_the_minute() {
        assert_eq!(duration(45_000), "45 s");
        assert_eq!(duration(12 * 60_000 + 5_000), "12 min");
        assert_eq!(duration(125 * 60_000), "2 h 5 min");
    }

    #[test]
    fn every_tone_has_a_shape_of_its_own() {
        let tones = [
            Tone::Running,
            Tone::Waiting,
            Tone::Paused,
            Tone::Failed,
            Tone::Aborted,
            Tone::Done,
        ];
        let shapes: std::collections::HashSet<&str> = tones.iter().map(|t| t.symbol()).collect();
        assert_eq!(shapes.len(), tones.len());
    }

    #[test]
    fn a_waiting_order_names_its_reason() {
        let words = condition(Station::Acceptance, &Condition::Waiting(WaitReason::Acceptance));
        assert!(words.contains(t("Prüfbericht abnehmen")), "{words}");
        assert_eq!(condition(Station::Done, &Condition::Running), t("erledigt"));
    }

    /// Every value of a list of reasons reads as words of its own.
    fn distinct(words: &[String]) {
        let unique: std::collections::HashSet<&String> = words.iter().collect();
        assert_eq!(unique.len(), words.len(), "{words:?}");
        assert!(words.iter().all(|w| !w.is_empty()), "{words:?}");
    }

    #[test]
    fn every_reason_to_wait_pause_or_fail_reads_differently() {
        let paths = vec!["AGENTS.md".to_string()];
        let waits = [
            WaitReason::SpecApproval,
            WaitReason::Acceptance,
            WaitReason::CancelledTurn,
            WaitReason::AgentConfigChanged { paths: paths.clone() },
            WaitReason::LateSpecApproval,
            WaitReason::RefsChanged {
                refs: vec!["refs/heads/main".into()],
            },
            WaitReason::GateCommandsChanged,
            WaitReason::NoGatePlan,
            WaitReason::NoReviewer,
            WaitReason::NoAgent,
            WaitReason::Unclear,
            WaitReason::ReviewRoundsSpent,
            WaitReason::ByHand,
            WaitReason::TakeOverBlocked {
                blocker: TakeOverBlocker::OtherBranch(Some(BranchName::new("dev"))),
            },
            WaitReason::TakeOverBlocked {
                blocker: TakeOverBlocker::Dirty,
            },
        ];
        let words: Vec<String> = waits.iter().map(wait).collect();
        distinct(&words);
        assert!(words[3].contains("AGENTS.md") && words[13].contains("dev"), "{words:?}");

        let pauses = [
            PauseReason::Budget {
                scope: BudgetScope::Order,
            },
            PauseReason::Budget {
                scope: BudgetScope::Day,
            },
            PauseReason::Budget {
                scope: BudgetScope::Provider("Anthropic".into()),
            },
            PauseReason::Quota,
            PauseReason::Sleep,
            PauseReason::AppEnded,
            PauseReason::LogUnwritable,
            PauseReason::InvalidWorkflow,
            PauseReason::NoWindow,
            PauseReason::StreamGap,
        ];
        let words: Vec<String> = pauses.iter().map(pause).collect();
        distinct(&words);
        assert!(words[2].contains("Anthropic"), "{}", words[2]);

        let fails = [
            FailReason::AttemptsSpent,
            FailReason::TurnsSpent,
            FailReason::Effect {
                effect: "push".into(),
                fault: ide_factory::fault::Fault::said("rejected"),
            },
        ];
        let words: Vec<String> = fails.iter().map(fail).collect();
        distinct(&words);
        assert_eq!(words[2], "push: rejected");
    }

    #[test]
    fn deviations_invalidations_and_gate_failures_name_what_happened() {
        let paths = vec!["Makefile".to_string()];
        let deviations = [
            Deviation::SecretsNotChecked,
            Deviation::AgentConfigChanged { paths: paths.clone() },
            Deviation::ChecksChanged { paths: paths.clone() },
            Deviation::SameVendorReview,
            Deviation::ModelSwitched {
                role: Role::Builder,
                model: "opus".into(),
            },
            Deviation::Interventions { count: 3 },
            Deviation::ByHand,
            Deviation::Unmetered,
            Deviation::BudgetOvershoot,
            Deviation::QuotaUnknown,
            Deviation::CredentialsCopied,
            Deviation::BaseUpdated,
        ];
        let words: Vec<String> = deviations.iter().map(deviation).collect();
        distinct(&words);
        assert!(words[4].contains("opus") && words[5].contains('3'), "{words:?}");

        let whys = [
            Invalidation::Tree,
            Invalidation::Rules,
            Invalidation::Base,
            Invalidation::Manifest,
            Invalidation::Criteria,
            Invalidation::ByHand,
            Invalidation::PartialAcceptance,
        ];
        distinct(&whys.iter().map(|w| invalidation(*w).to_string()).collect::<Vec<_>>());
        let main = BranchName::new("main");
        assert!(reacceptance(Invalidation::Base, Some(&main), true).contains("main"));
        assert!(!reacceptance(Invalidation::Base, Some(&main), false).contains(role(Role::Reviewer)));
        assert!(reacceptance(Invalidation::Rules, Some(&main), true).contains(invalidation(Invalidation::Rules)));

        assert_eq!(gate_step(GateStep::Command(0), "cargo test"), "cargo test");
        distinct(&[
            gate_step(GateStep::PathScope, ""),
            gate_step(GateStep::Secrets, ""),
            gate_step(GateStep::Reviewer, ""),
        ]);
        let failures = [
            GateFailure::OutsideScope { paths: paths.clone() },
            GateFailure::Secrets { count: 2 },
            GateFailure::Exit { code: 101 },
            GateFailure::TimedOut,
            GateFailure::OutputCut,
            GateFailure::Ended,
            GateFailure::NoTests,
            GateFailure::Reviewer {
                not_met: vec!["K1".into()],
            },
            GateFailure::LeftBehind { paths },
        ];
        let words: Vec<String> = failures.iter().map(gate_failure).collect();
        distinct(&words);
        assert!(words[2].contains("101") && words[7].contains("K1"), "{words:?}");
    }

    #[test]
    fn spending_sizes_and_intervals_read_in_their_units() {
        assert_eq!(spend(&Spend::new(0.0, 0, 0.0)), t("nichts"));
        let all = spend(&Spend::new(1.2, 34_000, 0.25));
        assert_eq!(all.matches(" · ").count(), 2, "{all}");
        assert!(all.contains("34000") && all.contains("25"), "{all}");
        distinct(&[Unit::Dollars, Unit::Tokens, Unit::WindowShare].map(|u| unit(u).to_string()));
        assert_eq!(bytes(5 << 20), "5 MB");
        assert_eq!(bytes(3 << 29), tf("{} GB", &["1.5"]));
        distinct(&[
            interval(Interval::Daily),
            interval(Interval::Weekly),
            interval(Interval::Days(14)),
        ]);
        assert!(interval(Interval::Days(14)).contains("14"));
    }

    #[test]
    fn problems_of_the_sheet_and_the_workflow_file_say_where_they_are() {
        let problems = [
            OptionProblem::MissingTitle,
            OptionProblem::MissingGoal,
            OptionProblem::MissingCriteria,
            OptionProblem::BadScope {
                pattern: "src/[".into(),
                message: "unclosed".into(),
            },
            OptionProblem::CannotTakeRole { role: Role::Reviewer },
            OptionProblem::SameVendor,
            OptionProblem::SkipNeedsLowRisk,
            OptionProblem::SkipNotAllowed,
            OptionProblem::SkipNotForIssues,
            OptionProblem::InvalidWorkflow,
            OptionProblem::Services {
                why: ide_factory::services::NoServices::ForeignText,
            },
        ];
        let words: Vec<String> = problems.iter().map(problem).collect();
        distinct(&words);
        assert!(
            words[3].contains("src/[") && words[3].contains("unclosed"),
            "{}",
            words[3]
        );
        assert_ne!(note(&SheetNote::StartsAtHead), note(&SheetNote::WithoutVendorChange));
        assert!(order_explained().contains(ide_product::NAME));
        assert!(steps()[3].2.contains(ide_product::NAME));

        let kinds = [
            WorkflowErrorKind::Syntax { message: "eof".into() },
            WorkflowErrorKind::UnknownKey,
            WorkflowErrorKind::WrongKind {
                expected: Expected::Text,
            },
            WorkflowErrorKind::WrongKind {
                expected: Expected::Count,
            },
            WorkflowErrorKind::WrongKind {
                expected: Expected::Number,
            },
            WorkflowErrorKind::WrongKind {
                expected: Expected::Switch,
            },
            WorkflowErrorKind::WrongKind {
                expected: Expected::Texts,
            },
            WorkflowErrorKind::WrongKind {
                expected: Expected::Table,
            },
            WorkflowErrorKind::WrongKind {
                expected: Expected::Tables,
            },
            WorkflowErrorKind::WrongKind {
                expected: Expected::OneOf(["low", "high"].map(String::from).to_vec()),
            },
            WorkflowErrorKind::NewerVersion { found: 3, supported: 1 },
            WorkflowErrorKind::Pattern {
                pattern: "*[".into(),
                message: "bad".into(),
            },
            WorkflowErrorKind::EmptyCommand,
            WorkflowErrorKind::DuplicateGate { name: "lint".into() },
            WorkflowErrorKind::CopyOutsideRepository { path: "../x".into() },
            WorkflowErrorKind::CopyWholeRepository { path: ".".into() },
            WorkflowErrorKind::ImagesInsideRepository { path: "img".into() },
            WorkflowErrorKind::BadVariableName { name: "1a".into() },
            WorkflowErrorKind::Missing,
            WorkflowErrorKind::BadInterval { value: "often".into() },
            WorkflowErrorKind::DuplicateRecurring { title: "deps".into() },
        ];
        let error = |key: &str, line, kind: &WorkflowErrorKind| WorkflowError {
            key: key.into(),
            line,
            column: None,
            kind: kind.clone(),
        };
        let words: Vec<String> = kinds.iter().map(|k| workflow_error(&error("", None, k))).collect();
        distinct(&words);
        assert!(words[9].contains("low, high"), "{}", words[9]);
        let kind = &WorkflowErrorKind::UnknownKey;
        let bare = workflow_error(&error("", None, kind));
        assert_eq!(
            workflow_error(&error("", Some(4), kind)),
            tf("Zeile {}: {}", &["4", &bare])
        );
        assert_eq!(
            workflow_error(&error("limits.turns", None, kind)),
            format!("limits.turns: {bare}")
        );
        assert!(workflow_error(&error("limits.turns", Some(4), kind)).starts_with("limits.turns ("));
    }
}
