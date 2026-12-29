//! An order before it starts (E219): the draft its tab edits, kept in the app's data folder until the user starts or
//! discards it, checked by `ide_factory::options` as the user types; and the course it takes with the chain of agents
//! that will run it (E220). Taken from an issue (E176), it starts with the issue's title and text and offers the
//! issue's open task list as criteria, each of which the user can leave out.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ide_core::json::{As, Bytes, named_field};
use ide_factory::budget::Budget;
use ide_factory::intake::{IssueOrigin, task_list};
use ide_factory::options::{Attachment, Flow, NewOrder, OptionProblem, RiskChoice, SheetCheck, check_new_order};
use ide_factory::release::{IssueRelease, ReleaseHow};
use ide_factory::routing::{Agent, AgentStatus, Capabilities, RankEntry, Readiness, vendors_differ};
use ide_factory::services::OrderServices;
use ide_factory::station::{RiskClass, Role, Stage};
use ide_factory::workflow::rules::Rules;
use serde::{Deserialize, Serialize};
use splat_i18n::{t, tf};

use super::ranks::agent_name;
use super::words;

named_field!(of_path, path);

/// A file a draft keeps a copy of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeptFile {
    /// A file from outside the project.
    File(#[serde(with = "of_path")] PathBuf),
    /// A pasted picture's PNG bytes, under a name.
    Picture {
        name: String,
        #[serde(with = "As::<Bytes>")]
        data: Vec<u8>,
    },
}

/// What a draft checks against, as the app knows it for the folder.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DraftContext {
    stage: Stage,
    rules: Rules,
    dirty: bool,
    agents: BTreeMap<Agent, AgentStatus>,
    /// The project still needs its setup before an order can start.
    setup: bool,
}

impl DraftContext {
    /// The context of a folder whose orders could run in `stage` under `rules`; `dirty` whether the working copy has
    /// uncommitted changes, `agents` what the app knows about each path.
    pub fn new(stage: Stage, rules: Rules, dirty: bool, agents: BTreeMap<Agent, AgentStatus>) -> DraftContext {
        DraftContext {
            stage,
            rules,
            dirty,
            agents,
            setup: false,
        }
    }

    pub fn with_setup(mut self, needed: bool) -> DraftContext {
        self.setup = needed;
        self
    }

    pub fn needs_setup(&self) -> bool {
        self.setup
    }

    /// Whether the course with planning can run: a planner, a builder and a reviewer of another vendor are ready.
    pub fn can_plan(&self) -> bool {
        self.stage >= Stage::Two
    }

    /// Whether the project allows a specification without approval.
    pub fn skip_allowed(&self) -> bool {
        self.rules.skip_spec_approval()
    }

    /// The first ready entry of `role`'s list that may take the role.
    fn ready(&self, role: Role) -> Option<&RankEntry> {
        self.rules.role(role).iter().find(|entry| {
            self.agents
                .get(&entry.agent)
                .is_some_and(|s| s.readiness == Readiness::Ready && s.capabilities.takes(role))
        })
    }

    /// The vendor behind `entry` on its path.
    fn vendor(&self, entry: &RankEntry) -> ide_factory::routing::Vendor {
        self.agents
            .get(&entry.agent)
            .map_or_else(|| entry.vendor(), |status| status.vendor_of(entry))
    }

    /// The reviewer that would judge `builder`'s work: the first ready one of another vendor.
    fn reviewer_for(&self, builder: &RankEntry) -> Option<&RankEntry> {
        let vendor = self.vendor(builder);
        self.rules.role(Role::Reviewer).iter().find(|entry| {
            self.agents.get(&entry.agent).is_some_and(|s| {
                s.readiness == Readiness::Ready
                    && s.capabilities.takes(Role::Reviewer)
                    && vendors_differ(vendor, self.vendor(entry))
            })
        })
    }

    /// The agents that will run an order of `flow`, as "Planer Claude → Builder Claude · sonnet → Prüfer Codex"; `None`
    /// while no builder is ready.
    pub fn chain(&self, flow: Flow) -> Option<String> {
        let (planner, builder, reviewer) = self.course(flow)?;
        let mut links = Vec::new();
        if let Some(planner) = planner {
            links.push(tf("Planer {}", &[&entry_words(planner)]));
        }
        links.push(tf("Builder {}", &[&entry_words(builder)]));
        links.push(match reviewer {
            Some(reviewer) => tf("Prüfer {}", &[&entry_words(reviewer)]),
            None => t("ohne Prüfer").to_string(),
        });
        Some(links.join(" → "))
    }

    /// The planner, builder and reviewer of an order of `flow`; `None` while no builder is ready.
    fn course(&self, flow: Flow) -> Option<(Option<&RankEntry>, &RankEntry, Option<&RankEntry>)> {
        let builder = self.ready(Role::Builder)?;
        let planner = (flow == Flow::Planned && self.can_plan()).then(|| self.ready(Role::Planner).unwrap_or(builder));
        let reviewed = self.stage >= Stage::Two && flow.is_reviewed();
        let reviewer = reviewed.then(|| self.reviewer_for(builder)).flatten();
        Some((planner, builder, reviewer))
    }

    /// The agents of the course of `flow` that cannot read a PDF, by name.
    fn pdf_blind(&self, flow: Flow) -> Vec<String> {
        let Some((planner, builder, reviewer)) = self.course(flow) else {
            return Vec::new();
        };
        let mut names: Vec<String> = [planner, Some(builder), reviewer]
            .into_iter()
            .flatten()
            .filter(|entry| !Capabilities::of(&entry.agent).reads_pdf)
            .map(|entry| agent_name(&entry.agent))
            .collect();
        names.sort();
        names.dedup();
        names
    }

    /// Why the course with planning cannot run, such as "Für den Prüfer fehlt ein zweiter Hersteller: Codex ist nicht
    /// angemeldet."; `None` while it can.
    pub fn why_no_planning(&self) -> Option<String> {
        if self.can_plan() {
            return None;
        }
        let Some(builder) = self.ready(Role::Builder) else {
            return Some(t("Kein Builder ist bereit.").to_string());
        };
        let missing: Vec<String> = self
            .rules
            .role(Role::Reviewer)
            .iter()
            .filter(|entry| vendors_differ(self.vendor(entry), self.vendor(builder)))
            .filter_map(|entry| {
                let status = self.agents.get(&entry.agent)?;
                let name = agent_name(&entry.agent);
                match &status.readiness {
                    Readiness::Ready => None,
                    Readiness::NotInstalled => Some(tf("{} ist nicht installiert", &[&name])),
                    Readiness::SignInFailed(_) => Some(tf("{} ist nicht angemeldet", &[&name])),
                    Readiness::StartFailed(_) => Some(tf("{} startet nicht", &[&name])),
                }
            })
            .collect();
        Some(if missing.is_empty() {
            t("Für den Prüfer fehlt ein zweiter Hersteller.").to_string()
        } else {
            tf(
                "Für den Prüfer fehlt ein zweiter Hersteller: {}.",
                &[&missing.join(", ")],
            )
        })
    }
}

fn entry_words(entry: &RankEntry) -> String {
    match &entry.model {
        Some(model) => format!("{} · {model}", agent_name(&entry.agent)),
        None => agent_name(&entry.agent),
    }
}

/// The risk choices of the options, in the popup's order.
pub const RISKS: [RiskChoice; 4] = [
    RiskChoice::Automatic,
    RiskChoice::Fixed(RiskClass::Low),
    RiskChoice::Fixed(RiskClass::Medium),
    RiskChoice::Fixed(RiskClass::High),
];

pub fn risk_title(choice: RiskChoice) -> &'static str {
    match choice {
        RiskChoice::Automatic => t("Automatisch"),
        RiskChoice::Fixed(class) => words::risk(class),
    }
}

/// What an issue brings into a draft: its title, its text as the description, its open task list as criteria.
#[derive(Debug, Clone, PartialEq)]
pub struct Prefill {
    title: String,
    origin: IssueOrigin,
}

impl Prefill {
    /// The prefill of the issue `title` whose text `origin` froze.
    pub fn new(title: &str, origin: IssueOrigin) -> Prefill {
        Prefill {
            title: title.trim().to_string(),
            origin: origin.titled(title),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum DraftFile {
    /// A file of the project, by its path relative to the project's root; the worktree holds it at the base commit.
    Project {
        /// The path relative to the root.
        path: String,
    },
    /// A file from outside the project or a pasted picture, which the draft's folder keeps a copy of.
    Copy {
        /// The copy in the draft's folder.
        path: PathBuf,
    },
}

impl DraftFile {
    /// The file `path` as a draft keeps it: by its path relative to `root` where it lies inside the project, else as
    /// `copy`, the copy the caller made in the draft's folder.
    pub fn of(path: &Path, root: &Path, copy: impl FnOnce() -> Option<PathBuf>) -> Option<DraftFile> {
        match path.strip_prefix(root) {
            Ok(relative) if !relative.as_os_str().is_empty() => Some(DraftFile::Project {
                path: relative.to_string_lossy().into_owned(),
            }),
            _ => copy().map(|path| DraftFile::Copy { path }),
        }
    }

    fn extension(&self) -> String {
        let path = match self {
            DraftFile::Project { path } => Path::new(path),
            DraftFile::Copy { path } => path.as_path(),
        };
        path.extension()
            .map(|x| x.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    }

    /// Whether it is a PDF, which not every agent reads.
    pub fn is_pdf(&self) -> bool {
        self.extension() == "pdf"
    }

    /// Whether it is a picture or a PDF, which the check for secrets cannot read.
    pub fn unscannable(&self) -> bool {
        self.is_pdf()
            || ["png", "jpg", "jpeg", "gif", "webp", "heic", "tiff", "bmp"].contains(&self.extension().as_str())
    }

    /// The name its chip shows.
    pub fn name(&self) -> String {
        match self {
            DraftFile::Project { path } => path.clone(),
            DraftFile::Copy { path } => path
                .file_name()
                .map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned()),
        }
    }

    pub fn on_disk(&self, root: &Path) -> PathBuf {
        match self {
            DraftFile::Project { path } => root.join(path),
            DraftFile::Copy { path } => path.clone(),
        }
    }
}

/// An order before it starts, as its tab edits it and the data folder keeps it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    id: String,
    /// When it was made, in milliseconds since the epoch; drafts list oldest first.
    created: u64,
    title: String,
    description: String,
    criteria: Vec<String>,
    #[serde(default)]
    flow: Option<Flow>,
    /// A single agent's order; `flow` says direct then, so an older client still reads the list of drafts.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    single: bool,
    risk: RiskChoice,
    scope: String,
    budget: String,
    skip: bool,
    #[serde(default)]
    issue: Option<IssueOrigin>,
    #[serde(default)]
    files: Vec<DraftFile>,
    /// The connected services a single agent's order reads; kept while the user looks at another course.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    services: Option<OrderServices>,
}

impl Draft {
    pub fn new(id: &str, created: u64) -> Draft {
        Draft {
            id: id.to_string(),
            created,
            ..Draft::default()
        }
    }

    /// A new draft `id` an issue fills in: its title and text, and every open task as a criterion.
    pub fn prefilled(id: &str, created: u64, prefill: &Prefill) -> Draft {
        Draft {
            title: prefill.title.clone(),
            description: prefill.origin.body.trim().to_string(),
            criteria: task_list(&prefill.origin.body),
            issue: Some(prefill.origin.clone()),
            ..Draft::new(id, created)
        }
    }

    /// Its id, which names its folder and its tab.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// When it was made.
    pub fn created(&self) -> u64 {
        self.created
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    /// The title its tab and lists show: the title, else "Neuer Auftrag".
    pub fn label(&self) -> String {
        let title = self.title.trim();
        if title.is_empty() {
            t("Neuer Auftrag").to_string()
        } else {
            title.to_string()
        }
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    pub fn criteria(&self) -> &[String] {
        &self.criteria
    }

    pub fn files(&self) -> &[DraftFile] {
        &self.files
    }

    /// The issue's number, for a draft from one.
    pub fn issue(&self) -> Option<u64> {
        self.issue.as_ref().map(|i| i.number)
    }

    /// Whether the user chose a single agent for it.
    pub fn is_single(&self) -> bool {
        self.single
    }

    /// Whether starting it under `cx` releases its issue for work, which only a single agent's order does.
    pub fn releases(&self, cx: &DraftContext) -> bool {
        self.issue.is_some() && self.flow(cx) == Flow::Single
    }

    /// The draft with its issue released by the user's account `by`, at wall-clock `at`.
    #[must_use]
    pub fn released(mut self, by: Option<&str>, at: u64) -> Draft {
        self.issue = self.issue.map(|origin| {
            let release = IssueRelease::new(by, at, ReleaseHow::Click, &origin.title, &origin.body);
            origin.released(release)
        });
        self
    }

    /// The risk choice's index in [`RISKS`].
    pub fn risk_index(&self) -> usize {
        RISKS.iter().position(|r| *r == self.risk).unwrap_or(0)
    }

    /// The path scope as typed.
    pub fn scope(&self) -> &str {
        &self.scope
    }

    /// The budget as typed.
    pub fn budget(&self) -> &str {
        &self.budget
    }

    /// Whether G1 is skipped.
    pub fn skip(&self) -> bool {
        self.skip
    }

    pub fn set_texts(&mut self, title: &str, description: &str) {
        title.clone_into(&mut self.title);
        description.clone_into(&mut self.description);
    }

    /// Takes the criteria as they read now; empty ones fall away when the order starts.
    pub fn set_criteria(&mut self, criteria: Vec<String>) {
        self.criteria = criteria;
    }

    pub fn set_files(&mut self, files: Vec<DraftFile>) {
        self.files = files;
    }

    /// Takes the options: the risk choice at `risk` of [`RISKS`], the path scope (one pattern per line or separated by
    /// commas), the budget in dollars (empty for the default), and whether G1 is skipped.
    pub fn set_options(&mut self, risk: usize, scope: &str, budget: &str, skip: bool) {
        self.risk = RISKS.get(risk).copied().unwrap_or_default();
        scope.clone_into(&mut self.scope);
        budget.clone_into(&mut self.budget);
        self.skip = skip;
    }

    /// The connected services chosen for it, on whatever course.
    pub fn services(&self) -> Option<&OrderServices> {
        self.services.as_ref()
    }

    /// Takes the connected services as chosen now, which the user has not agreed to yet; none without any action.
    pub fn set_services(&mut self, services: Option<OrderServices>) {
        self.services = super::services::chosen(services);
    }

    /// The draft with the server's mark of what the user agreed to, or with none.
    #[must_use]
    pub fn agreed(mut self, mark: &str) -> Draft {
        if let Some(services) = &mut self.services {
            mark.clone_into(&mut services.agreed);
        }
        self
    }

    /// The services an order of it under `cx` names: only a single agent's.
    pub fn services_for(&self, cx: &DraftContext) -> Option<&OrderServices> {
        self.services.as_ref().filter(|_| self.flow(cx) == Flow::Single)
    }

    /// The agents that will run it under `cx`, as [`DraftContext::chain`] names them.
    pub fn chain(&self, cx: &DraftContext) -> Option<String> {
        let Some(services) = self.services_for(cx) else {
            return cx.chain(self.flow(cx));
        };
        let builder = tf("Builder {}", &[&super::services::agent_title(&services.agent)]);
        Some(format!("{builder} → {}", t("ohne Prüfer")))
    }

    /// The draft with the issue `kept`, the same draft as the folder keeps it, came from: a client that leaves it out
    /// makes no text the user's own.
    #[must_use]
    pub fn with_origin_of(mut self, kept: Option<&Draft>) -> Draft {
        if self.issue.is_none() {
            self.issue = kept.and_then(|kept| kept.issue.clone());
        }
        self
    }

    pub fn set_flow(&mut self, flow: Flow) {
        self.single = flow == Flow::Single;
        self.flow = Some(if self.single { Flow::Direct } else { flow });
    }

    /// The course it takes under `cx`: the user's choice, else with planning where it can run; never with planning
    /// where it cannot.
    pub fn flow(&self, cx: &DraftContext) -> Flow {
        match self.flow {
            _ if self.single => Flow::Single,
            Some(Flow::Direct) => Flow::Direct,
            _ if cx.can_plan() => Flow::Planned,
            _ => Flow::Direct,
        }
    }

    /// The order it asks for under `cx`, with `attachments` the frozen files.
    pub fn order(&self, cx: &DraftContext, attachments: Vec<Attachment>) -> NewOrder {
        let criteria: Vec<String> = self
            .criteria
            .iter()
            .map(|c| c.trim())
            .filter(|c| !c.is_empty())
            .map(|c| format!("- {c}\n"))
            .collect();
        NewOrder {
            title: self.title.trim().to_string(),
            goal: self.description.trim().to_string(),
            criteria: criteria.concat(),
            risk: self.risk,
            scope: self
                .scope
                .split(['\n', ','])
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(str::to_string)
                .collect(),
            budget: self.budget_value(),
            casting: BTreeMap::new(),
            skip_spec_approval: self.skip && self.issue.is_none(),
            issue: self.issue.clone().map(Box::new),
            rule_proposal: false,
            flow: self.flow(cx),
            attachments,
            automation: None,
            services: self.services_for(cx).cloned().map(Box::new),
            elsewhere: None,
        }
    }

    fn budget_value(&self) -> Option<Budget> {
        let text = self.budget.trim().replace(',', ".");
        let dollars: f64 = text.parse().ok().filter(|d: &f64| d.is_finite() && *d > 0.0)?;
        Some(Budget::new(Some(dollars), None, None))
    }

    /// Whether the budget field holds something that is no amount.
    pub fn budget_unreadable(&self) -> bool {
        !self.budget.trim().is_empty() && self.budget_value().is_none()
    }

    pub fn check(&self, cx: &DraftContext) -> SheetCheck {
        check_new_order(&self.order(cx, Vec::new()), &cx.rules, cx.stage, cx.dirty, &cx.agents)
    }

    /// The lines the tab shows under the start button: what keeps the order back first, then its notes.
    pub fn messages(&self, cx: &DraftContext) -> Vec<String> {
        let check = self.check(cx);
        let mut lines: Vec<String> = check.problems.iter().map(words::problem).collect();
        if cx.setup {
            lines.push(t("Erst die Einrichtung abschließen.").into());
        }
        if self.budget_unreadable() {
            lines.push(t("Das Budget ist kein Betrag in Dollar.").into());
        }
        lines.extend(self.pdf_problem(cx));
        lines.extend(check.notes.iter().map(|note| words::note(note).to_string()));
        lines.extend(
            self.files
                .iter()
                .filter(|f| f.unscannable())
                .map(|f| tf("„{}“ lässt sich nicht auf Geheimnisse prüfen.", &[&f.name()])),
        );
        lines
    }

    /// Whether "Starten" can start the order.
    pub fn can_start(&self, cx: &DraftContext) -> bool {
        self.check(cx).ok() && !self.budget_unreadable() && !cx.setup && self.pdf_problem(cx).is_none()
    }

    /// What keeps its PDFs from going along: an agent of its course that cannot read them.
    fn pdf_problem(&self, cx: &DraftContext) -> Option<String> {
        let pdfs: Vec<String> = self.files.iter().filter(|f| f.is_pdf()).map(DraftFile::name).collect();
        if pdfs.is_empty() {
            return None;
        }
        let blind = match self.services_for(cx) {
            Some(services) if services.agent == "claude" => Vec::new(),
            Some(services) => vec![super::services::agent_title(&services.agent)],
            None => cx.pdf_blind(self.flow(cx)),
        };
        (!blind.is_empty()).then(|| {
            tf(
                "„{}“ geht so nicht mit: {} kann keine PDFs lesen.",
                &[&pdfs.join(", "), &blind.join(", ")],
            )
        })
    }
}

/// The words of what kept a draft from starting when the app froze its files.
pub fn start_problems(problems: &[OptionProblem]) -> Vec<String> {
    problems.iter().map(words::problem).collect()
}

#[cfg(test)]
mod tests;
