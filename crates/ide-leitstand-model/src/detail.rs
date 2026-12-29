//! The tab of one order (E175): its timeline from the log, the request that waits for the user as a card, the
//! evidence package with the deviations first, the sections of its diff for a partial acceptance (C55), and which of
//! the order's commands fit where it stands; built from `ide_factory`'s order, the view only shows it.

use std::collections::BTreeSet;

use ide_core::json::{As, Maybe, named_fields};
use ide_factory::ids::{BranchName, Fingerprint, WorktreePath};
use ide_factory::intake::{DiffLine, line_diff};
use ide_factory::order::Order;
use ide_factory::station::{Asked, Condition, RiskClass, Role, Station, WaitReason};
use ide_factory::{HunkId, InputKind, OrderId, RequestId};
use splat_i18n::{t, tf};

use super::words::{self, Tone, agent};
pub use commands::Command;
use commands::{commands, companions, merge_branch, merge_request_leads_somewhere, primary, publish_fits};
pub use now::{NowStep, STEPS};
pub use report::{Criterion, Mark, Report};
pub use split::{Child, PartChoice, PartView};

named_fields! {
    Question { request: RequestId, asked: Asked }
}

named_fields! {
    IssueChange { lines: Vec<String>, can_take: bool }
}

/// A section of the order's diff, which G2 can reject.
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

/// What G2 waits for at class high before it can be given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AcceptBlock {
    /// The evidence is missing or no longer valid.
    NoValidEvidence,
    OpenDiffFirst,
}

/// Whether the folder can publish to GitHub or GitLab, as the app last found it.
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

/// What publishing an order needs and got to.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Publishing {
    /// What goes to GitHub or GitLab when the user publishes.
    outgoing: ide_factory::publish::Outgoing,
    /// How far publishing got, a line each.
    publication: Vec<String>,
    /// The merge request publishing opened or found.
    change_url: Option<String>,
    /// The commands of publishing that fit where the order stands, whether the folder can publish or not.
    publish_fits: Vec<Command>,
    forge: ForgeAccess,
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
    #[serde(default, with = "As::<Maybe<Question>>")]
    question: Option<(RequestId, Asked)>,
    report: Report,
    fingerprint: Option<Fingerprint>,
    sections: Vec<Section>,
    /// Why the order's diff could not be read, which is no empty diff.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unread_diff: Option<String>,
    enabled: BTreeSet<Command>,
    accept_block: Option<AcceptBlock>,
    /// The specification while it waits for G1.
    spec: Option<String>,
    /// The branch the order's work is on once it is done: the kept branch, or the base it was taken over into.
    merge_branch: Option<BranchName>,
    /// The builder's objection to the criteria while the order waits on it.
    objection: Option<String>,
    /// The lines of the difference between the issue as the order froze it and as it reads now. With whether the
    /// issue's change can be taken over now.
    #[serde(default, with = "As::<Maybe<IssueChange>>")]
    issue_change: Option<(Vec<String>, bool)>,
    #[serde(flatten)]
    publishing: Publishing,
    worktree: Option<WorktreePath>,
    /// The Markdown files of the path scope, relative to the worktree.
    reports: Vec<String>,
    /// Why G2 is asked again, while it is.
    reacceptance: Option<String>,
    /// A single agent's order, which no reviewer judges.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    single: bool,
    /// Who released the order's issue and how.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    released: Option<String>,
    /// The connected services of an order that has any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    services: Option<super::services::Services>,
}

impl Detail {
    /// The connected services of an order that has any, with what was read.
    pub fn services(&self) -> Option<&super::services::Services> {
        self.services.as_ref()
    }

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
            condition: words::order_condition(order),
            risk: risk_words(order.expected_risk(), order.risk()),
            timeline: timeline(order, now),
            question: match order.condition() {
                Condition::Waiting(WaitReason::Question { request, asked }) => Some((request.clone(), asked.clone())),
                _ => None,
            },
            report: Report::new(order),
            plan: split::Plan::of(order),
            now: now::Now::of(order, now),
            fingerprint: evidence.map(|e| e.fingerprint().clone()),
            sections,
            unread_diff: None,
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
            publishing: Publishing {
                outgoing: super::change::outgoing(order),
                publication: super::change::lines(order),
                change_url: order
                    .work()
                    .publication()
                    .and_then(|p| p.change())
                    .map(|c| c.url().to_string()),
                publish_fits: publish_fits(order, accept_block),
                forge: ForgeAccess::Unknown,
            },
            worktree: order.work().worktree().cloned(),
            reports: ide_factory::reports::named(&order.options().scope),
            reacceptance: order
                .acceptance()
                .reacceptance()
                .filter(|_| *order.condition() == Condition::Waiting(WaitReason::Acceptance))
                .map(|why| words::reacceptance(why, order.base().branch.as_ref(), order.is_reviewed())),
            single: !order.is_reviewed(),
            released: order.issue_release().map(words::released_by),
            services: super::services::Services::of(order),
        }
    }

    /// The model with what the app found of the folder's service and the branch its remote's HEAD points at:
    /// publishing is offered only with a remote there and a token for its host, "Merge Request anlegen" only with a
    /// remote and for a branch other than that one.
    pub fn with_forge(mut self, forge: ForgeAccess, default_branch: Option<&BranchName>) -> Detail {
        for command in &self.publishing.publish_fits {
            if forge == ForgeAccess::Ready {
                self.enabled.insert(*command);
            } else {
                self.enabled.remove(command);
            }
        }
        if !merge_request_leads_somewhere(self.merge_branch.as_ref(), default_branch, &forge) {
            self.enabled.remove(&Command::MergeRequest);
        }
        self.publishing.forge = forge;
        self
    }

    /// Why "Als Merge Request" cannot start although the order would let it.
    pub fn publish_block(&self) -> Option<String> {
        self.publishing
            .publish_fits
            .first()
            .and_then(|_| self.publishing.forge.reason())
    }

    /// How far publishing got, a line each; empty before the user asked.
    pub fn publication(&self) -> &[String] {
        &self.publishing.publication
    }

    /// The page of the merge request publishing opened or found.
    pub fn change_url(&self) -> Option<&str> {
        self.publishing.change_url.as_deref()
    }

    /// The builder's objection to the criteria, while the order waits on it.
    pub fn objection(&self) -> Option<&str> {
        self.objection.as_deref()
    }

    /// How the order's issue changed since the order came in, a line each with "- " for removed and "+ " for added
    /// text, while the change waits for the user.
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

    /// The specification while it waits for G1, which the tab shows with its comments.
    pub fn spec(&self) -> Option<&str> {
        self.spec.as_deref()
    }

    /// The order's worktree, while it has one.
    pub fn worktree(&self) -> Option<&WorktreePath> {
        self.worktree.as_ref()
    }

    /// The Markdown files the specification's path scope names, relative to the worktree.
    pub fn reports(&self) -> &[String] {
        &self.reports
    }

    /// Why G2 is asked again after the take-over found another state than the one the user accepted, while it waits.
    pub fn reacceptance(&self) -> Option<&str> {
        self.reacceptance.as_deref()
    }

    /// Whether a reviewer judges the order beside its gates.
    pub fn is_reviewed(&self) -> bool {
        !self.single
    }

    /// Who released the order's issue and how, for an order from a released issue.
    pub fn released(&self) -> Option<&str> {
        self.released.as_deref()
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

    /// The request a session waits on, which the tab answers without the AI tab.
    pub fn request(&self) -> Option<&RequestId> {
        self.question.as_ref().map(|(request, _)| request)
    }

    /// What the request asks, while one waits; its text is empty in logs from before the factory kept it.
    pub fn asked(&self) -> Option<&Asked> {
        self.question.as_ref().map(|(_, asked)| asked)
    }

    /// The same model with the last steps of the session that works and the turns a station allows.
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

    pub fn report(&self) -> &Report {
        &self.report
    }

    pub fn with_unread_diff(mut self, why: Option<String>) -> Detail {
        self.unread_diff = why.map(|why| tf("Der Diff ließ sich nicht lesen: {}", &[&why]));
        self
    }

    /// What to show in place of a diff that could not be read.
    pub fn unread_diff(&self) -> Option<&str> {
        self.unread_diff.as_deref()
    }

    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// Whether `command` fits where the order stands; the others show greyed out.
    pub fn can(&self, command: Command) -> bool {
        self.enabled.contains(&command)
    }

    /// The model with the condition saying why the order, which runs, is held back for now.
    pub fn with_hold(mut self, held: Option<&ide_factory::panel::Hold>) -> Detail {
        if held.is_some() {
            self.condition = words::status(self.station, &Condition::Running, held);
        }
        self
    }

    /// The model with a parent's sub-orders and a sub-order's parent, from `factory`.
    pub fn with_family(mut self, factory: &ide_factory::Factory, order: &Order) -> Detail {
        self.plan = std::mem::take(&mut self.plan).with_family(factory, order);
        self
    }

    /// The planner's questions while they wait for answers.
    pub fn questions(&self) -> &[String] {
        self.plan.questions()
    }

    /// The proposed sub-orders while the split waits for G1.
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

    /// The parent's sub-order that waits for acceptance first.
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
    pub fn merge_branch(&self) -> Option<&BranchName> {
        self.merge_branch.as_ref()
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
                texts: self.publishing.outgoing.clone(),
            }),
            Command::Publish => Some(InputKind::Publish {
                order: id,
                fingerprint: None,
                rejected: Vec::new(),
                texts: self.publishing.outgoing.clone(),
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
                Passage::Current => parts.push(words::order_condition(order)),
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

mod commands;
mod now;
mod report;
mod split;
#[cfg(test)]
mod tests;
