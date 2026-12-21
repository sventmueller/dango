//! The tab of one order (E175): its timeline from the log, the request that waits for the user as a card, the
//! evidence package with the deviations first, the sections of its diff for a partial acceptance (C55), and which of
//! the order's commands fit where it stands; built from `ide_factory`'s order, the view only shows it.

use std::collections::BTreeSet;

use ide_core::json::{As, Maybe, named_fields};
use ide_factory::intake::{DiffLine, line_diff};
use ide_factory::order::Order;
use ide_factory::station::{Asked, Condition, RiskClass, Role, Station, WaitReason};
use ide_factory::{HunkId, InputKind, OrderId, RequestId};
use splat_i18n::{t, tf};

use super::list::agent;
use super::words::{self, Tone};
pub use now::{NowStep, STEPS};
pub use report::{Criterion, Mark, Report};
pub use split::{Child, PartChoice, PartView};

named_fields! {
    Question { request: RequestId, asked: Asked }
}

named_fields! {
    IssueChange { lines: Vec<String>, can_take: bool }
}

/// A section of the order's diff, which G2 can reject (C55).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Section {
    id: HunkId,
    file: String,
    header: String,
}

impl Section {
    /// The section `id` of `file`, headed `header` as git heads a hunk.
    pub fn new(id: HunkId, file: &str, header: &str) -> Section {
        Section {
            id,
            file: file.to_string(),
            header: header.to_string(),
        }
    }

    pub fn id(&self) -> &HunkId {
        &self.id
    }

    /// "src/a.rs @@ -3,4 +3,6 @@".
    pub fn title(&self) -> String {
        format!("{} {}", self.file, self.header)
    }
}

/// Where a station stands on the order's timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Passage {
    /// The order went through it.
    Passed,
    /// The order stands there.
    Current,
    /// The log names it skipped, as the specification in stage 1.
    Skipped,
    /// Still ahead.
    Ahead,
}

/// The wall clock a model was read at; two readings of the same order count as equal whatever their time, so a tick
/// alone rebuilds no tab.
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
struct ReadAt(u64);

impl PartialEq for ReadAt {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for ReadAt {}

impl ReadAt {
    fn age(&mut self, ms: u64) {
        self.0 = self.0.saturating_add(ms);
    }
}

/// A station on the timeline.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Stage {
    station: Station,
    passage: Passage,
    /// Its words before the time since the order entered it.
    head: String,
    /// When the order last entered it (wall clock).
    entered: Option<u64>,
    /// The agent and model of its role, after that time.
    agent: Option<String>,
    read_at: ReadAt,
}

impl Stage {
    pub fn station(&self) -> Station {
        self.station
    }

    /// Where it stands.
    pub fn passage(&self) -> Passage {
        self.passage
    }

    /// The SF Symbol of its passage, a shape of its own for each.
    pub fn symbol(&self) -> &'static str {
        match self.passage {
            Passage::Passed => "checkmark.circle.fill",
            Passage::Current => "circle.inset.filled",
            Passage::Skipped => "arrow.uturn.forward.circle",
            Passage::Ahead => "circle",
        }
    }

    /// How long until its age in [`Self::words`] reads differently, in seconds and then in minutes.
    pub fn age_moves_in(&self) -> Option<std::time::Duration> {
        let age = self.read_at.0.saturating_sub(self.entered?);
        let step = if age < 60_000 { 1_000 } else { 60_000 };
        Some(std::time::Duration::from_millis(step - age % step))
    }

    /// "Bau – erledigt · 12 min · 1,20 $ · vor 3 min · claude · opus", its age as of the time it was read.
    pub fn words(&self) -> String {
        let age = self
            .entered
            .map(|at| tf("vor {}", &[&words::duration(self.read_at.0.saturating_sub(at))]));
        std::iter::once(self.head.clone())
            .chain(age)
            .chain(self.agent.clone())
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

/// A command of an order, from its tab, the panel's and the table's menus and "Ablage ▸ Auftrag".
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Command {
    /// G1.
    Approve,
    /// G2, with the sections the user rejected.
    Accept,
    /// G2 that keeps the branch and then publishes it as a merge request (E177).
    AcceptAsChange,
    /// G2 without the take-over: the order's branch stays, its worktree goes (E177 without O2).
    KeepBranch,
    /// Shows the diff, which G2 at class high needs first (R70).
    OpenDiff,
    /// Opens the session of the current role to read.
    OpenSession,
    /// Opens the Markdown files the specification's path scope names in the editor, as the order wrote them in its
    /// worktree or, once it is done, as the take-over kept them.
    OpenReport,
    /// Opens a terminal in the order's worktree.
    OpenTerminal,
    /// Pushes the kept branch, opens a merge request and comments the order's issue, or goes on where that stopped
    /// (E177).
    Publish,
    /// Opens the merge request publishing opened or found, in the browser tab (E77).
    ShowChange,
    /// Opens the forge's page for a new merge request of the branch the order's work is on, in the browser tab (E77,
    /// E177 without O2).
    MergeRequest,
    /// Back to the builder with a comment.
    BackToBuilder,
    /// New criteria, one per line (E184).
    ChangeCriteria,
    /// The user takes the station over (E184).
    ByHand,
    /// The station goes back to the Leitstand (E184).
    BackToLeitstand,
    /// Goes on after a pause (E167).
    Resume,
    /// Lets a wait or a failure pass.
    Continue,
    /// Removes the worktree and ends the order, after a sheet.
    Abort,
    /// Deletes the finished order with its log and kept reports, after a sheet.
    Delete,
}

impl Command {
    /// Every command, in the order the tab and the menus list them.
    pub const ALL: [Command; 19] = [
        Command::Approve,
        Command::Accept,
        Command::AcceptAsChange,
        Command::KeepBranch,
        Command::OpenDiff,
        Command::OpenSession,
        Command::OpenReport,
        Command::OpenTerminal,
        Command::Publish,
        Command::ShowChange,
        Command::MergeRequest,
        Command::BackToBuilder,
        Command::ChangeCriteria,
        Command::ByHand,
        Command::BackToLeitstand,
        Command::Resume,
        Command::Continue,
        Command::Abort,
        Command::Delete,
    ];

    /// Its title on a button and in a menu; "…" where a dialog asks for more.
    pub fn title(self) -> &'static str {
        match self {
            Command::Approve => t("Freigeben"),
            Command::Accept => t("Abnehmen"),
            Command::AcceptAsChange => t("Abnehmen und Merge Request"),
            Command::KeepBranch => t("Abnehmen und Branch behalten"),
            Command::Publish => t("Als Merge Request"),
            Command::ShowChange => t("Merge Request öffnen"),
            Command::MergeRequest => t("Merge Request anlegen"),
            Command::OpenDiff => t("Diff öffnen"),
            Command::OpenSession => t("Sitzung öffnen"),
            Command::OpenReport => t("Bericht öffnen"),
            Command::OpenTerminal => t("Im Terminal öffnen"),
            Command::BackToBuilder => t("Zurück an den Builder …"),
            Command::ChangeCriteria => t("Kriterien ändern …"),
            Command::ByHand => t("Von Hand weiter"),
            Command::BackToLeitstand => t("Zurück an die Software Factory"),
            Command::Resume => t("Auftrag fortsetzen"),
            Command::Continue => t("Weiter"),
            Command::Abort => t("Auftrag abbrechen …"),
            Command::Delete => t("Auftrag löschen …"),
        }
    }

    /// Its place in [`Command::ALL`], the tag of its controls.
    pub fn tag(self) -> isize {
        let index = Command::ALL.iter().position(|c| *c == self).unwrap_or(0);
        isize::try_from(index).unwrap_or(0)
    }

    pub fn of_tag(tag: isize) -> Option<Command> {
        Command::ALL.get(usize::try_from(tag).ok()?).copied()
    }
}

/// What G2 waits for at class high before it can be given (R70).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AcceptBlock {
    /// The evidence is missing or no longer valid.
    NoValidEvidence,
    /// The diff was not opened yet.
    OpenDiffFirst,
}

/// Whether the folder can publish to GitHub or GitLab, as the app last found it (E177).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForgeAccess {
    /// Not looked at yet.
    #[default]
    Unknown,
    /// No remote on a service the app knows.
    NoRemote,
    /// The service is known, but no token for its host.
    NoToken { host: String },
    /// A remote on a known service with a token for its host.
    Ready,
}

impl ForgeAccess {
    /// Why publishing cannot start; `None` when it can.
    pub fn reason(&self) -> Option<String> {
        match self {
            ForgeAccess::Ready => None,
            ForgeAccess::Unknown => Some(t("Das Remote des Ordners wird noch geprüft …").into()),
            ForgeAccess::NoRemote => {
                Some(t("Der Ordner hat kein Remote bei GitHub, GitLab, Forgejo oder Gitea.").into())
            }
            ForgeAccess::NoToken { host } => Some(tf(
                "Für {} ist kein Token da. Im CI-Panel anmelden; GitLab braucht den Bereich „api“.",
                &[host],
            )),
        }
    }
}

/// An order as its tab shows it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Detail {
    plan: split::Plan,
    now: now::Now,
    id: OrderId,
    title: String,
    goal: String,
    criteria: Vec<String>,
    criteria_text: String,
    station: Station,
    tone: Tone,
    condition: String,
    risk: String,
    timeline: Vec<Stage>,
    /// The request that waits for the user and what it asks (E221).
    #[serde(default, with = "As::<Maybe<Question>>")]
    question: Option<(RequestId, Asked)>,
    report: Report,
    fingerprint: Option<String>,
    sections: Vec<Section>,
    enabled: BTreeSet<Command>,
    accept_block: Option<AcceptBlock>,
    /// The specification while it waits for G1.
    spec: Option<String>,
    /// The branch the order's work is on once it is done: the kept branch, or the base it was taken over into.
    merge_branch: Option<String>,
    /// The builder's objection to the criteria while the order waits on it (E178).
    objection: Option<String>,
    /// The lines of the difference between the issue as the order froze it and as it reads now (E176).
    /// With whether the issue's change can be taken over now.
    #[serde(default, with = "As::<Maybe<IssueChange>>")]
    issue_change: Option<(Vec<String>, bool)>,
    /// What goes to GitHub or GitLab when the user publishes (E177).
    outgoing: ide_factory::publish::Outgoing,
    /// How far publishing got, a line each.
    publication: Vec<String>,
    /// The merge request publishing opened or found.
    change_url: Option<String>,
    /// The commands of publishing that fit where the order stands, whether the folder can publish or not.
    publish_fits: Vec<Command>,
    forge: ForgeAccess,
    worktree: Option<String>,
    /// The Markdown files of the path scope, relative to the worktree.
    reports: Vec<String>,
    /// Why G2 is asked again, while it is.
    reacceptance: Option<String>,
}

impl Detail {
    /// Moves every age on by `ms`, the time since the model was read.
    pub fn age(&mut self, ms: u64) {
        for stage in &mut self.timeline {
            stage.read_at.age(ms);
        }
        self.now.age(ms);
    }

    /// The tab's model of `order` at `now` (wall clock) with the sections of its diff.
    pub fn new(order: &Order, now: u64, sections: Vec<Section>) -> Detail {
        let evidence = order.review().evidence();
        let (enabled, accept_block) = commands(order);
        Detail {
            id: order.id().clone(),
            title: order.title().to_string(),
            goal: order.goal().to_string(),
            criteria: order
                .criteria()
                .iter()
                .map(|c| format!("{} {}", c.id(), c.text()))
                .collect(),
            criteria_text: order
                .criteria()
                .iter()
                .map(|c| c.text().to_string())
                .collect::<Vec<_>>()
                .join("\n"),
            station: order.station(),
            tone: Tone::of(order.station(), order.condition()),
            condition: words::condition(order.station(), order.condition()),
            risk: risk_words(order.expected_risk(), order.risk()),
            timeline: timeline(order, now),
            question: match order.condition() {
                Condition::Waiting(WaitReason::Question { request, asked }) => Some((request.clone(), asked.clone())),
                _ => None,
            },
            report: Report::new(order),
            plan: split::Plan::of(order),
            now: now::Now::of(order, now),
            fingerprint: evidence.map(|e| e.fingerprint().to_string()),
            sections,
            enabled,
            accept_block,
            spec: order
                .review()
                .spec()
                .filter(|_| *order.condition() == Condition::Waiting(WaitReason::SpecApproval))
                .map(str::to_string),
            merge_branch: merge_branch(order),
            objection: match order.condition() {
                Condition::Waiting(WaitReason::CriteriaObjection { text }) => Some(text.clone()),
                _ => None,
            },
            issue_change: issue_change(order).map(|lines| {
                let takeable = !order.finished() && order.station() != Station::TakeOver;
                (lines, takeable)
            }),
            outgoing: super::change::outgoing(order),
            publication: super::change::lines(order),
            change_url: order
                .work()
                .publication()
                .and_then(|p| p.change())
                .map(|c| c.url().to_string()),
            publish_fits: publish_fits(order, accept_block),
            forge: ForgeAccess::Unknown,
            worktree: order.work().worktree().map(str::to_string),
            reports: ide_factory::reports::named(&order.options().scope),
            reacceptance: order
                .acceptance()
                .reacceptance()
                .filter(|_| *order.condition() == Condition::Waiting(WaitReason::Acceptance))
                .map(|why| words::reacceptance(why, &order.base().branch)),
        }
    }

    /// The model with what the app found of the folder's service and the branch its remote's HEAD points at:
    /// publishing is offered only with a remote there and a token for its host (E177), "Merge Request anlegen" only
    /// with a remote and for a branch other than that one.
    pub fn with_forge(mut self, forge: ForgeAccess, default_branch: Option<&str>) -> Detail {
        for command in &self.publish_fits {
            if forge == ForgeAccess::Ready {
                self.enabled.insert(*command);
            } else {
                self.enabled.remove(command);
            }
        }
        if !merge_request_leads_somewhere(self.merge_branch.as_deref(), default_branch, &forge) {
            self.enabled.remove(&Command::MergeRequest);
        }
        self.forge = forge;
        self
    }

    /// Why "Als Merge Request" cannot start although the order would let it.
    pub fn publish_block(&self) -> Option<String> {
        self.publish_fits.first().and_then(|_| self.forge.reason())
    }

    /// How far publishing got, a line each; empty before the user asked.
    pub fn publication(&self) -> &[String] {
        &self.publication
    }

    /// The page of the merge request publishing opened or found.
    pub fn change_url(&self) -> Option<&str> {
        self.change_url.as_deref()
    }

    /// The builder's objection to the criteria, while the order waits on it (E178).
    pub fn objection(&self) -> Option<&str> {
        self.objection.as_deref()
    }

    /// How the order's issue changed since the order came in, a line each with "- " for removed and "+ " for added
    /// text, while the change waits for the user (E176).
    pub fn issue_change(&self) -> Option<&[String]> {
        self.issue_change.as_ref().map(|(lines, _)| lines.as_slice())
    }

    /// The input that takes the issue's change over, while it can be.
    pub fn take_issue_change(&self) -> Option<InputKind> {
        self.issue_change
            .as_ref()
            .is_some_and(|(_, takeable)| *takeable)
            .then(|| InputKind::TakeIssueChange(self.id.clone()))
    }

    /// The specification while it waits for G1 (E178), which the tab shows with its comments.
    pub fn spec(&self) -> Option<&str> {
        self.spec.as_deref()
    }

    /// The order's worktree, while it has one.
    pub fn worktree(&self) -> Option<&str> {
        self.worktree.as_deref()
    }

    /// The Markdown files the specification's path scope names, relative to the worktree.
    pub fn reports(&self) -> &[String] {
        &self.reports
    }

    /// Why G2 is asked again after the take-over found another state than the one the user accepted, while it waits.
    pub fn reacceptance(&self) -> Option<&str> {
        self.reacceptance.as_deref()
    }

    pub fn id(&self) -> &OrderId {
        &self.id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn goal(&self) -> &str {
        &self.goal
    }

    /// Its criteria with their ids, one per line.
    pub fn criteria(&self) -> &[String] {
        &self.criteria
    }

    /// The criteria's texts, one per line, as "Kriterien ändern" starts with them.
    pub fn criteria_text(&self) -> &str {
        &self.criteria_text
    }

    pub fn station(&self) -> Station {
        self.station
    }

    /// Its condition's shape and word.
    pub fn tone(&self) -> Tone {
        self.tone
    }

    /// Its condition with the reason.
    pub fn condition(&self) -> &str {
        &self.condition
    }

    /// The expected and measured risk class.
    pub fn risk(&self) -> &str {
        &self.risk
    }

    /// Every station from the intake to done.
    pub fn timeline(&self) -> &[Stage] {
        &self.timeline
    }

    /// The request a session waits on, which the tab answers without the AI tab (F72).
    pub fn request(&self) -> Option<&RequestId> {
        self.question.as_ref().map(|(request, _)| request)
    }

    /// What the request asks, while one waits; its text is empty in logs from before the factory kept it (E221).
    pub fn asked(&self) -> Option<&Asked> {
        self.question.as_ref().map(|(_, asked)| asked)
    }

    /// The same model with the last steps of the session that works and the turns a station allows (E223).
    pub fn with_now(mut self, steps: Vec<NowStep>, turn_limit: u32) -> Detail {
        self.now.with_steps(steps, turn_limit);
        self
    }

    /// The last steps of the session that works, oldest first.
    pub fn now(&self) -> &[NowStep] {
        self.now.steps()
    }

    /// The head line while a role works, such as "Der Builder arbeitet · Zug 3 von 20 · 12 min".
    pub fn headline(&self) -> Option<String> {
        self.now.headline()
    }

    /// The test report (E225).
    pub fn report(&self) -> &Report {
        &self.report
    }

    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// Whether `command` fits where the order stands; the others show greyed out (E101).
    pub fn can(&self, command: Command) -> bool {
        self.enabled.contains(&command)
    }

    /// The model with the condition saying why the order, which runs, is held back for now (E174, R68).
    pub fn with_hold(mut self, held: Option<&ide_factory::panel::Hold>) -> Detail {
        if held.is_some() {
            self.condition = words::status(self.station, &Condition::Running, held);
        }
        self
    }

    /// The model with a parent's sub-orders and a sub-order's parent, from `factory` (E222).
    pub fn with_family(mut self, factory: &ide_factory::Factory, order: &Order) -> Detail {
        self.plan = std::mem::take(&mut self.plan).with_family(factory, order);
        self
    }

    /// The planner's questions while they wait for answers (E221).
    pub fn questions(&self) -> &[String] {
        self.plan.questions()
    }

    /// The proposed sub-orders while the split waits for G1 (E222).
    pub fn proposal(&self) -> &[PartView] {
        self.plan.proposal()
    }

    /// A parent's sub-orders.
    pub fn children(&self) -> &[Child] {
        self.plan.children()
    }

    /// What a parent and its sub-orders spent together.
    pub fn family_spend(&self) -> &str {
        self.plan.family_spend()
    }

    /// The parent's sub-order that waits for acceptance first (O9).
    pub fn next_acceptance(&self) -> Option<&OrderId> {
        self.plan.next()
    }

    /// For a sub-order, which order it is part of: "Teilauftrag 2 von „Export“".
    pub fn part_of(&self) -> Option<&str> {
        self.plan.part_of()
    }

    /// The input that answers the open questions with `answers`, one per question.
    pub fn answer_questions(&self, answers: Vec<String>) -> Option<InputKind> {
        self.plan.answers(&self.id, answers)
    }

    /// The input that approves the proposed split with `choices`, one per part.
    pub fn approve_split(&self, choices: &[PartChoice]) -> Option<InputKind> {
        self.plan.approve(&self.id, choices)
    }

    /// The branch "Merge Request anlegen" opens a merge request for, once the order is done.
    pub fn merge_branch(&self) -> Option<&str> {
        self.merge_branch.as_deref()
    }

    /// Why "Abnehmen" waits, while it does.
    pub fn accept_block(&self) -> Option<AcceptBlock> {
        self.accept_block
    }

    /// The command the tab offers as the next step, if one fits where the order stands.
    pub fn primary(&self) -> Option<Command> {
        primary(&|c| self.can(c), self.accept_block)
    }

    /// The commands the tab shows beside the next step; every command stays in its menu.
    pub fn companions(&self) -> Vec<Command> {
        companions(&|c| self.can(c), self.accept_block, self.objection.is_some())
    }

    /// The input of G2 with the sections in `rejected` turned down; `None` without evidence.
    pub fn accept(&self, rejected: &BTreeSet<HunkId>) -> Option<InputKind> {
        Some(InputKind::Accept {
            order: self.id.clone(),
            fingerprint: self.fingerprint.clone()?,
            rejected: self
                .sections
                .iter()
                .filter(|s| rejected.contains(&s.id))
                .map(|s| s.id.clone())
                .collect(),
        })
    }

    /// The input of `command` that needs nothing more from the user, G2 without the sections in `rejected`; `None` for
    /// those that ask first.
    pub fn input(&self, command: Command, rejected: &BTreeSet<HunkId>) -> Option<InputKind> {
        let id = self.id.clone();
        let turned_down = || -> Vec<HunkId> {
            self.sections
                .iter()
                .filter(|s| rejected.contains(&s.id))
                .map(|s| s.id.clone())
                .collect()
        };
        match command {
            Command::Approve => Some(InputKind::Approve(id)),
            Command::KeepBranch => Some(InputKind::KeepBranch {
                order: id,
                fingerprint: self.fingerprint.clone()?,
                rejected: turned_down(),
            }),
            Command::AcceptAsChange => Some(InputKind::Publish {
                order: id,
                fingerprint: Some(self.fingerprint.clone()?),
                rejected: turned_down(),
                texts: self.outgoing.clone(),
            }),
            Command::Publish => Some(InputKind::Publish {
                order: id,
                fingerprint: None,
                rejected: Vec::new(),
                texts: self.outgoing.clone(),
            }),
            Command::ByHand => Some(InputKind::ByHand(id)),
            Command::BackToLeitstand => Some(InputKind::BackToLeitstand(id)),
            Command::Resume => Some(InputKind::Resume(Some(id))),
            Command::Continue => Some(InputKind::Continue(id)),
            Command::Accept
            | Command::OpenDiff
            | Command::OpenSession
            | Command::OpenReport
            | Command::OpenTerminal
            | Command::ShowChange
            | Command::MergeRequest
            | Command::BackToBuilder
            | Command::ChangeCriteria
            | Command::Abort
            | Command::Delete => None,
        }
    }
}

fn risk_words(expected: RiskClass, measured: RiskClass) -> String {
    if expected == measured {
        tf("Risikoklasse {}", &[words::risk(expected)])
    } else {
        tf(
            "Risikoklasse {}, gemessen {}",
            &[words::risk(expected), words::risk(measured)],
        )
    }
}

/// Which commands fit `order` now, as `ide_factory`'s factory takes them, and what keeps G2 back.
fn commands(order: &Order) -> (BTreeSet<Command>, Option<AcceptBlock>) {
    let condition = order.condition();
    let open = !order.finished();
    let waiting = |reason: &dyn Fn(&WaitReason) -> bool| matches!(condition, Condition::Waiting(r) if reason(r));
    let valid = order.review().evidence().is_some_and(|e| e.invalid().is_none());
    let accept_block = if !waiting(&|r| *r == WaitReason::Acceptance) {
        None
    } else if !valid {
        Some(AcceptBlock::NoValidEvidence)
    } else if order.risk() == RiskClass::High && !order.review().diff_opened() {
        Some(AcceptBlock::OpenDiffFirst)
    } else {
        None
    };
    let fits = [
        (
            Command::Approve,
            waiting(&|r| {
                matches!(
                    r,
                    WaitReason::SpecApproval | WaitReason::LateSpecApproval | WaitReason::SplitApproval
                )
            }),
        ),
        (
            Command::Accept,
            waiting(&|r| *r == WaitReason::Acceptance) && accept_block.is_none(),
        ),
        (
            Command::KeepBranch,
            waiting(&|r| *r == WaitReason::Acceptance) && accept_block.is_none(),
        ),
        (Command::MergeRequest, merge_branch(order).is_some()),
        (
            Command::ShowChange,
            order.work().publication().is_some_and(|p| p.change().is_some()),
        ),
        (Command::OpenDiff, order.work().head().is_some()),
        (Command::OpenSession, order.current().is_some()),
        (
            Command::OpenReport,
            (order.work().worktree().is_some() || order.station() == Station::Done)
                && !ide_factory::reports::named(&order.options().scope).is_empty(),
        ),
        (Command::OpenTerminal, order.work().worktree().is_some()),
        (
            Command::BackToBuilder,
            open && order.reached() >= Station::Build && order.station() != Station::TakeOver,
        ),
        (Command::ChangeCriteria, open && order.station() != Station::TakeOver),
        (
            Command::ByHand,
            open && matches!(order.station(), Station::Build | Station::Review)
                && !waiting(&|r| *r == WaitReason::ByHand),
        ),
        (Command::BackToLeitstand, waiting(&|r| *r == WaitReason::ByHand)),
        (Command::Resume, matches!(condition, Condition::Paused(_))),
        (
            Command::Continue,
            matches!(condition, Condition::Failed(_)) || waiting(&passes),
        ),
        (Command::Abort, open),
        (
            Command::Delete,
            order.finished() && *order.phase() == ide_factory::event::Phase::Idle && order.work().worktree().is_none(),
        ),
    ];
    let enabled = fits
        .into_iter()
        .filter(|(_, fits)| *fits)
        .map(|(command, _)| command)
        .collect();
    (enabled, accept_block)
}

/// The commands of publishing that fit `order` as the factory takes them: G2 with publishing while G2 can be given,
/// publishing a done order whose branch was kept until everything is out, or again after it stopped (E177).
fn publish_fits(order: &Order, accept_block: Option<AcceptBlock>) -> Vec<Command> {
    let acceptable = *order.condition() == Condition::Waiting(WaitReason::Acceptance)
        && accept_block.is_none()
        && order.review().evidence().is_some_and(|e| e.invalid().is_none());
    [
        (Command::AcceptAsChange, acceptable),
        (Command::Publish, order.can_publish()),
    ]
    .into_iter()
    .filter(|(_, fits)| *fits)
    .map(|(command, _)| command)
    .collect()
}

/// Whether a merge request page for `branch` has something to compare: a page of the remote's service exists and the
/// branch is not the one the service merges into by default, which a take-over into it already holds.
fn merge_request_leads_somewhere(branch: Option<&str>, default_branch: Option<&str>, forge: &ForgeAccess) -> bool {
    branch.is_some() && *forge != ForgeAccess::NoRemote && branch != default_branch
}

/// The branch a merge request of the done `order` brings in: the kept branch, or the base it was taken over into.
fn merge_branch(order: &Order) -> Option<String> {
    if order.station() != Station::Done {
        None
    } else if order.work().branch_kept() {
        Some(order.id().branch())
    } else if order.work().taken_over() {
        Some(order.base().branch.clone())
    } else {
        None
    }
}

/// The next step among the commands `can` lets through: the diff while G2 at class high waits for it (R70), else the
/// first that moves the order on.
fn primary(can: &dyn Fn(Command) -> bool, accept_block: Option<AcceptBlock>) -> Option<Command> {
    if accept_block == Some(AcceptBlock::OpenDiffFirst) && can(Command::OpenDiff) {
        return Some(Command::OpenDiff);
    }
    [
        Command::Approve,
        Command::Accept,
        Command::BackToLeitstand,
        Command::Resume,
        Command::Continue,
        Command::Publish,
        Command::ShowChange,
        Command::MergeRequest,
    ]
    .into_iter()
    .find(|c| can(*c))
}

/// The commands beside the next step: G2 with a merge request, the diff and the session, "Kriterien ändern …" while
/// the builder objects to the criteria (E178), the report while G2 waits and once the order is done, and a terminal in
/// the worktree while G2 waits.
fn companions(can: &dyn Fn(Command) -> bool, accept_block: Option<AcceptBlock>, objection: bool) -> Vec<Command> {
    let first = primary(can, accept_block);
    let accepting = can(Command::Accept) || accept_block.is_some();
    [
        (Command::ChangeCriteria, objection),
        (Command::OpenReport, accepting || can(Command::Delete)),
        (Command::OpenTerminal, accepting),
        (Command::AcceptAsChange, true),
        (Command::OpenDiff, true),
        (Command::OpenSession, true),
    ]
    .into_iter()
    .filter(|(command, fits)| *fits && can(*command) && Some(*command) != first)
    .map(|(command, _)| command)
    .collect()
}

/// Whether "Weiter" lets the wait for `reason` pass, as the factory's `Continue` does.
fn passes(reason: &WaitReason) -> bool {
    matches!(
        reason,
        WaitReason::AgentConfigChanged { .. }
            | WaitReason::CriteriaObjection { .. }
            | WaitReason::LateSpecApproval
            | WaitReason::RefsChanged { .. }
            | WaitReason::Unclear
            | WaitReason::GateCommandsChanged
            | WaitReason::ReviewRoundsSpent
            | WaitReason::CancelledTurn
            | WaitReason::NoAgent
            | WaitReason::NoReviewer
            | WaitReason::TakeOverBlocked { .. }
            | WaitReason::Clarification { .. }
            | WaitReason::PredecessorStopped { .. }
    )
}

/// The difference of the issue's text since the order came in, while the change waits for the user.
fn issue_change(order: &Order) -> Option<Vec<String>> {
    let now = order.issue_update()?;
    let before = &order.options().issue.as_ref()?.body;
    let lines = line_diff(before, now)
        .into_iter()
        .map(|line| match line {
            DiffLine::Kept(text) => format!("  {text}"),
            DiffLine::Removed(text) => format!("- {text}"),
            DiffLine::Added(text) => format!("+ {text}"),
        })
        .collect();
    Some(lines)
}

fn timeline(order: &Order, now: u64) -> Vec<Stage> {
    let costs = order.costs();
    let visits: Vec<Station> = order.visits().iter().map(|v| v.station).collect();
    Station::ALL
        .into_iter()
        .map(|station| {
            let passage = passage(station, order.station(), &visits, order.review().g1_skipped());
            let mut parts = vec![words::station(station).to_string()];
            match passage {
                Passage::Current => parts.push(words::condition(order.station(), order.condition())),
                Passage::Skipped => parts.push(t("übersprungen").into()),
                Passage::Passed | Passage::Ahead => {}
            }
            if let Some(cost) = costs.iter().find(|c| c.station == Some(station)) {
                parts.push(words::duration(cost.runtime_ms));
                if !cost.spend.is_zero() {
                    parts.push(words::spend(&cost.spend));
                }
            }
            let entered = order.visits().iter().rev().find(|v| v.station == station);
            let worker = role_of(station)
                .and_then(|role| order.crew().session(role))
                .map(|slot| agent(Some(&slot.entry().agent.to_string()), slot.entry().model.as_deref()));
            Stage {
                station,
                passage,
                head: parts.join(" · "),
                entered: entered.map(|visit| visit.at.wall),
                agent: worker,
                read_at: ReadAt(now),
            }
        })
        .collect()
}

/// Where `station` stands for an order at `current` that entered the stations `visits`: passed once the order is
/// beyond a station it entered, though it went back before it since and kept what it decided there, as an acceptance
/// that stands while the reviewer checks a new base; a station after the current one is ahead again.
fn passage(station: Station, current: Station, visits: &[Station], spec_skipped: bool) -> Passage {
    if station == current {
        return Passage::Current;
    }
    if station == Station::Spec && spec_skipped {
        return Passage::Skipped;
    }
    if station < current && visits.contains(&station) {
        Passage::Passed
    } else {
        Passage::Ahead
    }
}

fn role_of(station: Station) -> Option<Role> {
    match station {
        Station::Spec => Some(Role::Planner),
        Station::Build => Some(Role::Builder),
        Station::Review => Some(Role::Reviewer),
        _ => None,
    }
}

mod now;
mod report;
mod split;
#[cfg(test)]
mod tests;
