//! A thread and the one way to change it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use ide_core::unknown::{readable, readable_value};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub use self::growth::Held;
pub use self::mirror::ThreadPatch;
use self::outputs::{append_output, append_tail, merge_tail, patch_tail};
use self::requests::{answered_by, ask, is_preview, keep_asked, request_id};
use crate::model::{
    Activity, BackgroundItem, Decision, Entry, EntryId, EntryKind, Lane, RateLimit, RequestState, Rewind, Status,
    Subagent, TaskStatus, Todo, ToolView, Usage,
};
use crate::update::{BackgroundPatch, Change, Field, SubagentPatch, ToolPatch, Update, UsagePatch};

mod growth;
mod mirror;
mod outputs;
mod pictures;
mod requests;
#[cfg(test)]
mod tests;
mod unfinished;

#[cfg(any(test, feature = "fuzzing"))]
#[doc(hidden)]
pub mod fuzzing;

/// The longest title a first message gives; the views cut it further to their width.
const TITLE_LIMIT: usize = 200;

/// How many ended background items a thread keeps for its list, the latest ones.
const KEPT_ENDED: usize = 50;

/// How many of the latest entries of a timeline keep their tools' output as it settled; before them, an ended tool
/// call keeps only the start of its output (`ToolCall::compact`), so a long session's timeline does not grow by
/// every output it ever showed. The entries themselves stay, for rewinding, resuming and the iPhone's view.
const KEPT_WHOLE: usize = 200;

/// Reads a status; one this version does not know is no rest, so nothing takes the agent for idle.
fn busy_unless_known<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Status, D::Error> {
    readable_value(deserializer).map(|status| status.unwrap_or(Status::Running))
}

/// Reads a list without what this version cannot read of it.
fn shared<'de, D: Deserializer<'de>, T: DeserializeOwned>(deserializer: D) -> Result<Arc<Vec<T>>, D::Error> {
    readable(deserializer).map(Arc::new)
}

/// A thread's title from the first message `text`: its first line that is not blank, with an ellipsis when cut at
/// [`TITLE_LIMIT`] characters; empty for a message without text.
pub fn title_from(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or_default().trim();
    let mut title: String = line.chars().take(TITLE_LIMIT).collect();
    if title.len() < line.len() {
        title.truncate(title.trim_end().len());
        title.push('…');
    }
    title
}

/// A conversation with one agent: its head, its timeline, its subagents and its background work.
///
/// Entries, lookup indexes and the lists beside the timelines are shared; copying a thread copies pointers. The UI
/// can keep a snapshot while the connection goes on changing the original. The indexes are not written: whoever reads a
/// thread builds its own.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(remote = "Self")]
pub struct Thread {
    id: crate::model::ThreadId,
    title: String,
    agent: String,
    #[serde(rename = "folder", alias = "cwd")]
    cwd: PathBuf,
    #[serde(rename = "conversation", alias = "session")]
    session: Option<String>,
    #[serde(deserialize_with = "busy_unless_known")]
    status: Status,
    #[serde(default, deserialize_with = "readable_value")]
    activity: Option<Activity>,
    mode: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    #[serde(default)]
    usage: Arc<Usage>,
    #[serde(default, deserialize_with = "shared")]
    rate_limits: Arc<Vec<RateLimit>>,
    #[serde(default, deserialize_with = "shared")]
    todos: Arc<Vec<Todo>>,
    main: Vec<Arc<Entry>>,
    #[serde(default)]
    subagents: Arc<Vec<Subagent>>,
    #[serde(default)]
    lanes: HashMap<String, Vec<Arc<Entry>>>,
    /// The items that run, in the agent's order, then those that ended, in the order they ended.
    #[serde(default)]
    background: Arc<Vec<BackgroundItem>>,
    /// How many items at the start of `background` the agent listed as running last, whatever became of them since.
    #[serde(skip)]
    running: usize,
    #[serde(skip)]
    working_since: Option<SystemTime>,
    /// The number of the next entry. Files of 1.0.48 have it.
    #[serde(default, skip_serializing)]
    next: u64,
    /// The entries by the connection's name for them, which files of 1.0.48 have only here.
    #[serde(default, skip_serializing)]
    keys: Arc<HashMap<String, EntryId>>,
    #[serde(skip)]
    places: Arc<HashMap<EntryId, (Lane, usize)>>,
}

impl Serialize for Thread {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Thread::serialize(self, serializer)
    }
}

impl<'de> Deserialize<'de> for Thread {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Thread, D::Error> {
        let mut thread = Thread::deserialize(deserializer)?;
        thread.name_entries();
        thread.repair();
        Ok(thread)
    }
}

impl Thread {
    /// An empty thread with `agent` in `cwd`.
    pub fn new(id: crate::model::ThreadId, agent: impl Into<String>, cwd: impl Into<PathBuf>) -> Thread {
        Thread {
            id,
            title: String::new(),
            agent: agent.into(),
            cwd: cwd.into(),
            session: None,
            status: Status::Idle,
            activity: None,
            mode: None,
            model: None,
            effort: None,
            usage: Arc::default(),
            rate_limits: Arc::default(),
            todos: Arc::default(),
            main: Vec::new(),
            subagents: Arc::default(),
            lanes: HashMap::new(),
            background: Arc::default(),
            running: 0,
            working_since: None,
            next: 1,
            keys: Arc::default(),
            places: Arc::default(),
        }
    }

    /// The app's id for the thread.
    pub fn id(&self) -> &crate::model::ThreadId {
        &self.id
    }

    /// The title; empty until one is set.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The agent's id in the register, such as `claude`.
    pub fn agent(&self) -> &str {
        &self.agent
    }

    pub fn cwd(&self) -> &Path {
        &self.cwd
    }

    /// The agent's own id for the conversation.
    pub fn session(&self) -> Option<&str> {
        self.session.as_deref()
    }

    /// Whether the agent works, waits or rests.
    pub fn status(&self) -> Status {
        self.status
    }

    /// When the turn that runs began; `None` without one, and in a thread that was read or copied from elsewhere.
    pub fn working_since(&self) -> Option<SystemTime> {
        self.working_since
    }

    /// What the agent is busy with beyond its turn.
    pub fn activity(&self) -> Option<Activity> {
        self.activity
    }

    /// Whether the agent works, which a compaction outside a turn counts as.
    pub fn busy(&self) -> bool {
        self.status != Status::Idle || self.activity == Some(Activity::Compacting)
    }

    pub fn mode(&self) -> Option<&str> {
        self.mode.as_deref()
    }

    pub fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }

    pub fn effort(&self) -> Option<&str> {
        self.effort.as_deref()
    }

    /// Tokens, cost and context.
    pub fn usage(&self) -> &Usage {
        &self.usage
    }

    /// The plan's usage windows as last reported, one per window.
    pub fn rate_limits(&self) -> &[RateLimit] {
        &self.rate_limits
    }

    /// The agent's current to-do list.
    pub fn todos(&self) -> &[Todo] {
        &self.todos
    }

    /// The entries of `lane` in order; empty for a lane that does not exist.
    pub fn entries(&self, lane: &Lane) -> &[Arc<Entry>] {
        match lane {
            Lane::Main => &self.main,
            Lane::Subagent(key) => self.lanes.get(key).map_or(&[], Vec::as_slice),
        }
    }

    /// The entry with `id`, in whichever lane it is.
    pub fn entry(&self, id: EntryId) -> Option<&Entry> {
        let (lane, index) = self.places.get(&id)?;
        self.entries(lane).get(*index).map(Arc::as_ref)
    }

    /// The entry the connection named `key`.
    pub fn entry_by_key(&self, key: &str) -> Option<&Entry> {
        self.entry(*self.keys.get(key)?)
    }

    /// The lane and position of the entry with `id`.
    pub fn place(&self, id: EntryId) -> Option<(&Lane, usize)> {
        self.places.get(&id).map(|(lane, index)| (lane, *index))
    }

    /// The subagents in the order they started.
    pub fn subagents(&self) -> &[Subagent] {
        &self.subagents
    }

    pub fn subagent(&self, key: &str) -> Option<&Subagent> {
        self.subagents.iter().find(|s| s.key == key)
    }

    /// The work the agent keeps running in the background, then the latest of what ended.
    pub fn background(&self) -> &[BackgroundItem] {
        &self.background
    }

    /// The agent's id for the frame that resuming up to and including the entry `id` names: its own, else that of
    /// the nearest earlier entry of the main timeline that has one; none in a subagent's lane.
    pub fn resume_point(&self, id: EntryId) -> Option<&str> {
        let (Lane::Main, index) = self.places.get(&id)? else {
            return None;
        };
        self.main[..=*index].iter().rev().find_map(|e| e.uuid.as_deref())
    }

    /// How to rewind the conversation to just before the prompt `id`; none for other entries, for subagent lanes and
    /// for the first prompt, before which a new session starts instead.
    pub fn rewind_before(&self, id: EntryId) -> Option<Rewind> {
        let (Lane::Main, _) = self.places.get(&id)? else {
            return None;
        };
        let entry = self.entry(id)?;
        let EntryKind::UserMessage(_) = entry.kind else {
            return None;
        };
        Some(Rewind {
            fork_at: entry.follows.clone()?,
            drops_turn: entry.uuid.clone()?,
        })
    }

    /// Permission requests, questions and plan approvals that wait for the user, in all lanes; a question or plan
    /// the agent has not asked with its own id yet is shown but waits for nothing (E282). Oldest first.
    pub fn pending_requests(&self) -> Vec<&Entry> {
        let mut waiting: Vec<&Entry> = self.requests().filter(|e| e.kind.waits_for_answer()).collect();
        waiting.sort_by_key(|e| e.id);
        waiting
    }

    fn requests(&self) -> impl Iterator<Item = &Entry> {
        std::iter::once(&self.main)
            .chain(self.lanes.values())
            .flatten()
            .map(Arc::as_ref)
    }

    /// Applies every update in turn and returns all that changed.
    pub fn apply_all(&mut self, updates: impl IntoIterator<Item = Update>) -> Vec<Change> {
        updates.into_iter().flat_map(|update| self.apply(update)).collect()
    }

    /// Rebuilds the lookup indexes from the timelines, for a thread that a panic left halfway through a change.
    pub fn repair(&mut self) {
        let mut places = HashMap::new();
        let mut keys = HashMap::new();
        let lanes = (self.lanes.iter()).map(|(owner, timeline)| (Lane::Subagent(owner.clone()), timeline));
        for (lane, timeline) in std::iter::once((Lane::Main, &self.main)).chain(lanes) {
            for (index, entry) in timeline.iter().enumerate() {
                places.insert(entry.id, (lane.clone(), index));
                keys.extend(entry.key.clone().map(|key| (key, entry.id)));
            }
        }
        // A turn may have begun with an entry that is gone, whose number stays its own.
        let turns = self.usage.turns.iter().filter_map(|turn| turn.message.as_ref());
        let after = |id: &EntryId| id.0.saturating_add(1);
        self.next = places.keys().chain(turns).map(after).fold(self.next.max(1), u64::max);
        self.places = Arc::new(places);
        self.keys = Arc::new(keys);
        self.running = running(&self.background);
    }

    /// Gives each entry the key only `keys` has for it.
    fn name_entries(&mut self) {
        if self.keys.is_empty() {
            return;
        }
        let names: HashMap<EntryId, &String> = self.keys.iter().map(|(key, id)| (*id, key)).collect();
        for entry in self.main.iter_mut().chain(self.lanes.values_mut().flatten()) {
            if let (None, Some(key)) = (&entry.key, names.get(&entry.id)) {
                Arc::make_mut(entry).key = Some((*key).clone());
            }
        }
    }

    /// Applies `update` and returns what changed; an update that names an unknown entry changes nothing.
    ///
    /// ```
    /// use std::time::SystemTime;
    ///
    /// use ide_thread::{AgentMessage, Change, EntryKind, Lane, Thread, ThreadId, Update};
    ///
    /// let mut thread = Thread::new(ThreadId::from("t1"), "claude", "/work");
    /// let message = EntryKind::AgentMessage(AgentMessage { markdown: "Hel".into(), streaming: true });
    /// let put = Update::Put { lane: Lane::Main, key: Some("m1".into()), at: SystemTime::now(), entry: message };
    /// let [Change::Inserted { id, index: 0, .. }] = thread.apply(put)[..] else { panic!("not inserted") };
    /// let appended = thread.apply(Update::Append { key: "m1".into(), text: "lo".into() });
    /// assert_eq!(appended, [Change::Updated { lane: Lane::Main, id }]);
    /// assert!(matches!(&thread.entry(id).unwrap().kind, EntryKind::AgentMessage(m) if m.markdown == "Hello"));
    /// assert!(thread.apply(Update::Append { key: "unknown".into(), text: "!".into() }).is_empty());
    /// ```
    pub fn apply(&mut self, update: Update) -> Vec<Change> {
        let mut changes = Vec::new();
        let pictures = pictures::brings(&update);
        match update {
            Update::Session(session) => set(&mut self.session, Some(session), Field::Session, &mut changes),
            Update::Title(title) => set(&mut self.title, title, Field::Title, &mut changes),
            Update::Status(status) => {
                if status == Status::Idle {
                    self.working_since = None;
                } else if self.status == Status::Idle {
                    self.working_since = Some(SystemTime::now());
                }
                set(&mut self.status, status, Field::Status, &mut changes);
            }
            Update::Activity(activity) => set(&mut self.activity, activity, Field::Activity, &mut changes),
            Update::Mode(mode) => set(&mut self.mode, Some(mode), Field::Mode, &mut changes),
            Update::Model(model) => set(&mut self.model, Some(model), Field::Model, &mut changes),
            Update::Effort(effort) => set(&mut self.effort, effort, Field::Effort, &mut changes),
            Update::Usage(mut patch) => {
                if let Some(turn) = patch.turn.as_mut().filter(|t| t.message.is_none()) {
                    turn.message = self.last_user_message();
                }
                if patch_usage(Arc::make_mut(&mut self.usage), patch) {
                    changes.push(Change::Usage);
                }
            }
            Update::RateLimit(limit) => self.rate_limit(limit, &mut changes),
            Update::Todos(todos) => {
                if *self.todos != todos {
                    self.todos = Arc::new(todos);
                    changes.push(Change::Todos);
                }
            }
            Update::Put { lane, key, at, entry } => self.put(lane, key, at, entry, &mut changes),
            Update::Append { key, text } => self.append(&key, &text, &mut changes),
            Update::Finish { key, text, at } => self.finish(&key, text, at, &mut changes),
            Update::Tool { key, patch } => self.tool(&key, patch, &mut changes),
            Update::Resolve { key, state } => self.edit(&key, &mut changes, |kind| match kind {
                EntryKind::PermissionRequest(r) => {
                    // A denied request keeps its input, by which the live order tests tell what a rule refused.
                    if matches!(
                        state,
                        RequestState::Decided(Decision::Allowed { .. }) | RequestState::Withdrawn
                    ) {
                        r.input = serde_json::Value::Null;
                    }
                    replace(&mut r.state, state)
                }
                EntryKind::Question(q) => replace(&mut q.state, state),
                EntryKind::PlanApproval(p) => replace(&mut p.state, state),
                _ => false,
            }),
            Update::AnsweredBy { request, actor } => {
                let asked = (self.requests().filter(|e| request_id(&e.kind) == Some(&request))).map(|e| e.id);
                if let Some(id) = asked.max() {
                    self.edit_id(id, &mut changes, |kind| answered_by(kind, actor));
                }
            }
            Update::Ask { key, request_id } => self.edit(&key, &mut changes, |kind| match kind {
                EntryKind::Question(q) => ask(&mut q.request_id, &mut q.state, request_id),
                EntryKind::PlanApproval(p) => ask(&mut p.request_id, &mut p.state, request_id),
                _ => false,
            }),
            Update::WithdrawPreviews { lane } => self.withdraw_previews(lane.as_ref(), &mut changes),
            Update::Chain { key, uuid, follows } => {
                if let Some(id) = self.keys.get(&key).copied() {
                    self.edit_entry(id, &mut changes, |entry| {
                        let mut changed = replace(&mut entry.uuid, Some(uuid));
                        if entry.follows.is_none() && follows.is_some() {
                            entry.follows = follows;
                            changed = true;
                        }
                        changed
                    });
                }
            }
            Update::Remove { key } => self.remove(&key, &mut changes),
            Update::Subagent(patch) => self.subagent_patch(patch, &mut changes),
            Update::Background(items) => self.replace_background(items, &mut changes),
            Update::BackgroundItem(patch) => self.background_patch(patch, &mut changes),
            Update::Clear => self.clear(&mut changes),
        }
        if pictures {
            self.bound_pictures(pictures::THREAD_PICTURES, &mut changes);
        }
        changes
    }

    fn withdraw_previews(&mut self, lane: Option<&Lane>, changes: &mut Vec<Change>) {
        let previews: Vec<EntryId> = self
            .requests()
            .filter(|e| is_preview(&e.kind))
            .filter(|e| lane.is_none_or(|lane| self.places.get(&e.id).is_some_and(|(at, _)| at == lane)))
            .map(|e| e.id)
            .collect();
        for id in previews {
            self.edit_id(id, changes, |kind| match kind {
                EntryKind::Question(q) => replace(&mut q.state, RequestState::Withdrawn),
                EntryKind::PlanApproval(p) => replace(&mut p.state, RequestState::Withdrawn),
                _ => false,
            });
        }
    }

    /// The user message of the main timeline that came last.
    fn last_user_message(&self) -> Option<EntryId> {
        self.main
            .iter()
            .rev()
            .find(|e| matches!(e.kind, EntryKind::UserMessage(_)))
            .map(|e| e.id)
    }

    fn rate_limit(&mut self, limit: RateLimit, changes: &mut Vec<Change>) {
        match self.rate_limits.iter().position(|l| l.window == limit.window) {
            Some(index) if self.rate_limits[index] == limit => return,
            Some(index) => Arc::make_mut(&mut self.rate_limits)[index] = limit,
            None => Arc::make_mut(&mut self.rate_limits).push(limit),
        }
        changes.push(Change::Usage);
    }

    fn put(
        &mut self,
        lane: Lane,
        key: Option<String>,
        at: SystemTime,
        mut entry: EntryKind,
        changes: &mut Vec<Change>,
    ) {
        if let EntryKind::ToolCall(call) = &mut entry {
            call.settle();
        }
        if let Some(id) = key.as_ref().and_then(|k| self.keys.get(k)).copied() {
            self.edit_id(id, changes, |kind| {
                keep_asked(kind, &mut entry);
                replace(kind, entry)
            });
            return;
        }
        if let Lane::Subagent(owner) = &lane
            && !self.subagents.iter().any(|s| &s.key == owner)
        {
            self.subagent_patch(SubagentPatch::new(owner.clone(), at), changes);
        }
        let id = EntryId(self.next);
        self.next += 1;
        let timeline = match &lane {
            Lane::Main => &mut self.main,
            Lane::Subagent(owner) => self.lanes.entry(owner.clone()).or_default(),
        };
        let index = timeline.len();
        timeline.push(Arc::new(Entry {
            id,
            at,
            kind: entry,
            uuid: None,
            follows: None,
            key: key.clone(),
        }));
        let aged = index
            .checked_sub(KEPT_WHOLE)
            .and_then(|aged| compact(&mut timeline[aged]));
        Arc::make_mut(&mut self.places).insert(id, (lane.clone(), index));
        if let Some(key) = key {
            Arc::make_mut(&mut self.keys).insert(key, id);
        }
        changes.push(Change::Inserted {
            lane: lane.clone(),
            id,
            index,
        });
        if let Some(aged) = aged {
            changes.push(Change::Updated { lane, id: aged });
        }
    }

    fn append(&mut self, key: &str, text: &str, changes: &mut Vec<Change>) {
        if text.is_empty() {
            return;
        }
        self.edit(key, changes, |kind| match kind {
            EntryKind::AgentMessage(m) => {
                m.markdown.push(text);
                m.streaming = true;
                true
            }
            EntryKind::Thought(t) => {
                t.text.push(text);
                t.streaming = true;
                true
            }
            _ => false,
        });
    }

    fn finish(&mut self, key: &str, text: Option<String>, at: SystemTime, changes: &mut Vec<Change>) {
        let Some(id) = self.keys.get(key).copied() else { return };
        let began = self.entry(id).map(|e| e.at);
        self.edit_id(id, changes, |kind| match kind {
            EntryKind::AgentMessage(m) => {
                let mut changed = replace(&mut m.streaming, false);
                if let Some(text) = text {
                    changed |= replace(&mut m.markdown, text.into());
                }
                changed
            }
            EntryKind::Thought(t) => {
                let mut changed = replace(&mut t.streaming, false);
                if let Some(text) = text.filter(|text| !text.is_empty() || t.text.is_empty()) {
                    changed |= replace(&mut t.text, text.into());
                }
                if t.duration.is_none() {
                    t.duration = began.and_then(|began| at.duration_since(began).ok());
                    changed = true;
                }
                changed
            }
            _ => false,
        });
    }

    fn tool(&mut self, key: &str, patch: ToolPatch, changes: &mut Vec<Change>) {
        self.edit(key, changes, |kind| {
            let EntryKind::ToolCall(call) = kind else { return false };
            let mut changed = false;
            if let Some(input) = patch.input {
                changed |= replace(&mut call.input, input);
            }
            if let Some(title) = patch.title {
                changed |= replace(&mut call.title, title);
            }
            if let Some(view) = patch.view {
                let results = match &call.view {
                    ToolView::Search { results, .. } => *results,
                    _ => None,
                };
                changed |= replace(&mut call.view, view);
                if let (ToolView::Search { results: slot, .. }, Some(known)) = (&mut call.view, results) {
                    slot.get_or_insert(known);
                }
            }
            if let Some(status) = patch.status {
                changed |= replace(&mut call.status, status);
            }
            if let Some(output) = patch.output {
                changed |= replace(&mut call.output, Some(output));
                call.left_out = 0;
                call.changes_left_out = (0, 0);
            }
            if let Some(pictures) = patch.pictures {
                changed |= replace(&mut call.pictures, crate::model::kept_pictures(pictures));
            }
            if let Some(appended) = patch.appended {
                changed |= append_output(&mut call.output, &appended);
            }
            if call.started.is_none() && patch.started.is_some() {
                call.started = patch.started;
                changed = true;
            }
            if let Some(ended) = patch.ended {
                changed |= replace(&mut call.ended, Some(ended));
                if patch.elapsed.is_none()
                    && let Some(elapsed) = call.started.and_then(|s| ended.duration_since(s).ok())
                {
                    changed |= replace(&mut call.elapsed, Some(elapsed));
                }
            }
            if let Some(elapsed) = patch.elapsed {
                changed |= replace(&mut call.elapsed, Some(elapsed));
            }
            if let (Some(n), ToolView::Search { results, .. }) = (patch.results, &mut call.view) {
                changed |= replace(results, Some(n));
            }
            if let Some(summary) = patch.summary {
                changed |= replace(&mut call.summary, Some(summary));
            }
            if let Some(task) = patch.background_task {
                changed |= replace(&mut call.background_task, Some(task));
            }
            call.settle();
            changed
        });
    }

    fn remove(&mut self, key: &str, changes: &mut Vec<Change>) {
        let Some(id) = Arc::make_mut(&mut self.keys).remove(key) else {
            return;
        };
        Arc::make_mut(&mut self.keys).retain(|_, other| *other != id);
        let Some((lane, index)) = Arc::make_mut(&mut self.places).remove(&id) else {
            return;
        };
        let timeline = match &lane {
            Lane::Main => &mut self.main,
            Lane::Subagent(owner) => match self.lanes.get_mut(owner) {
                Some(timeline) => timeline,
                None => return,
            },
        };
        if index < timeline.len() {
            timeline.remove(index);
            for (offset, entry) in timeline.iter().enumerate().skip(index) {
                Arc::make_mut(&mut self.places).insert(entry.id, (lane.clone(), offset));
            }
        }
        changes.push(Change::Removed { lane, id });
    }

    fn subagent_patch(&mut self, patch: SubagentPatch, changes: &mut Vec<Change>) {
        let (index, created) = match self.subagents.iter().position(|s| s.key == patch.key) {
            Some(index) => (index, false),
            None => {
                Arc::make_mut(&mut self.subagents).push(Subagent {
                    key: patch.key.clone(),
                    task_id: None,
                    agent_type: None,
                    description: String::new(),
                    status: TaskStatus::Running,
                    started: patch.at,
                    ended: None,
                    elapsed: std::time::Duration::ZERO,
                    tokens: 0,
                    tool_uses: 0,
                    last_tool: None,
                    summary: None,
                    cancellable: false,
                    backgrounded: false,
                    parent: None,
                });
                self.lanes.entry(patch.key.clone()).or_default();
                (self.subagents.len() - 1, true)
            }
        };
        let before = self.subagents[index].clone();
        let agent = &mut Arc::make_mut(&mut self.subagents)[index];
        let SubagentPatch {
            key,
            at: _,
            task_id,
            agent_type,
            description,
            status,
            ended,
            elapsed,
            tokens,
            tool_uses,
            last_tool,
            summary,
            cancellable,
            backgrounded,
            parent,
        } = patch;
        merge(&mut agent.task_id, task_id);
        merge(&mut agent.agent_type, agent_type);
        if let Some(description) = description {
            agent.description = description;
        }
        if let Some(status) = status {
            agent.status = status;
        }
        merge(&mut agent.ended, ended);
        if let Some(elapsed) = elapsed {
            agent.elapsed = elapsed;
        }
        if let Some(tokens) = tokens {
            agent.tokens = tokens;
        }
        if let Some(tool_uses) = tool_uses {
            agent.tool_uses = tool_uses;
        }
        merge(&mut agent.last_tool, last_tool);
        merge(&mut agent.summary, summary);
        if let Some(cancellable) = cancellable {
            agent.cancellable = cancellable;
        }
        if let Some(backgrounded) = backgrounded {
            agent.backgrounded = backgrounded;
        }
        merge(&mut agent.parent, parent);
        if created || *agent != before {
            changes.push(Change::Subagent(key));
        }
    }

    fn replace_background(&mut self, items: Vec<BackgroundItem>, changes: &mut Vec<Change>) {
        let mut merged: Vec<BackgroundItem> = items
            .into_iter()
            .map(|mut item| {
                if let Some(known) = self.background.iter().find(|b| b.id == item.id) {
                    merge(&mut item.started, known.started);
                    merge(&mut item.tool_call, known.tool_call.clone());
                    merge(&mut item.parent, known.parent.clone());
                    merge_tail(&mut item.output, &known.output);
                }
                item
            })
            .collect();
        let (running, ended) = self.background.split_at(self.running.min(self.background.len()));
        let just_ended = running.iter().cloned().map(|mut item| {
            if !item.status.is_final() {
                item.status = TaskStatus::Completed;
            }
            item
        });
        let ended: Vec<BackgroundItem> = ended
            .iter()
            .cloned()
            .chain(just_ended)
            .filter(|item| !merged.iter().any(|other| other.id == item.id))
            .collect();
        self.running = merged.len();
        let excess = ended.len().saturating_sub(KEPT_ENDED);
        merged.extend(ended.into_iter().skip(excess));
        if merged != *self.background {
            self.background = Arc::new(merged);
            changes.push(Change::Background);
        }
    }

    /// Changes one background item; a change of its output alone is told apart, as nothing but the output shows it.
    fn background_patch(&mut self, patch: BackgroundPatch, changes: &mut Vec<Change>) {
        let Some(index) = self.background.iter().position(|b| b.id == patch.id) else {
            return;
        };
        let item = &mut Arc::make_mut(&mut self.background)[index];
        let mut moved = false;
        if let Some(status) = patch.status.filter(|status| *status != item.status) {
            item.status = status;
            moved = true;
        }
        if item.ended.is_none() && patch.ended.is_some() {
            item.ended = patch.ended;
            moved = true;
        }
        if let Some(backgrounded) = patch.is_backgrounded.filter(|on| *on != item.is_backgrounded) {
            item.is_backgrounded = backgrounded;
            moved = true;
        }
        let mut output = patch.output.is_some_and(|next| patch_tail(&mut item.output, next));
        if let Some(appended) = patch.appended.filter(|text| !text.is_empty()) {
            append_tail(&mut item.output, &appended);
            output = true;
        }
        if moved {
            changes.push(Change::Background);
        } else if output {
            changes.push(Change::BackgroundOutput);
        }
    }

    fn clear(&mut self, changes: &mut Vec<Change>) {
        self.main.clear();
        self.subagents = Arc::default();
        self.lanes.clear();
        self.background = Arc::default();
        self.running = 0;
        self.todos = Arc::default();
        // Whether the session runs on a subscription is the session's, not the conversation's, and the CLI says it
        // only once, when it starts.
        self.usage = Arc::new(Usage {
            subscription: self.usage.subscription,
            ..Usage::default()
        });
        self.keys = Arc::default();
        self.places = Arc::default();
        changes.push(Change::Cleared);
    }

    fn edit(&mut self, key: &str, changes: &mut Vec<Change>, f: impl FnOnce(&mut EntryKind) -> bool) {
        if let Some(id) = self.keys.get(key).copied() {
            self.edit_id(id, changes, f);
        }
    }

    fn edit_id(&mut self, id: EntryId, changes: &mut Vec<Change>, f: impl FnOnce(&mut EntryKind) -> bool) {
        self.edit_entry(id, changes, |entry| f(&mut entry.kind));
    }

    fn edit_entry(&mut self, id: EntryId, changes: &mut Vec<Change>, f: impl FnOnce(&mut Entry) -> bool) {
        let Some((lane, index)) = self.places.get(&id).cloned() else {
            return;
        };
        let timeline = match &lane {
            Lane::Main => &mut self.main,
            Lane::Subagent(owner) => match self.lanes.get_mut(owner) {
                Some(timeline) => timeline,
                None => return,
            },
        };
        let aged = index + KEPT_WHOLE < timeline.len();
        let Some(slot) = timeline.get_mut(index) else { return };
        if f(Arc::make_mut(slot)) {
            if aged {
                compact(slot);
            }
            changes.push(Change::Updated { lane, id });
        }
    }
}

/// Cuts the output of `entry` when it is an ended tool call, without copying an entry that stays as it is; the id
/// of an entry that changed.
fn compact(entry: &mut Arc<Entry>) -> Option<EntryId> {
    if !matches!(&entry.kind, EntryKind::ToolCall(call) if call.would_compact()) {
        return None;
    }
    let entry = Arc::make_mut(entry);
    let EntryKind::ToolCall(call) = &mut entry.kind else {
        return None;
    };
    call.compact().then_some(entry.id)
}

fn set<T: PartialEq>(slot: &mut T, value: T, field: Field, changes: &mut Vec<Change>) {
    if replace(slot, value) {
        changes.push(Change::Header(field));
    }
}

/// Puts `value` into `slot` and tells whether that changed it.
fn replace<T: PartialEq>(slot: &mut T, value: T) -> bool {
    if *slot == value {
        false
    } else {
        *slot = value;
        true
    }
}

fn merge<T>(slot: &mut Option<T>, value: Option<T>) {
    if value.is_some() {
        *slot = value;
    }
}

/// How many items at the start of `background` run, as far as their own status tells.
fn running(background: &[BackgroundItem]) -> usize {
    (background.iter())
        .rposition(|item| !item.status.is_final())
        .map_or(0, |last| last + 1)
}

fn patch_usage(usage: &mut Usage, patch: UsagePatch) -> bool {
    let before = usage.clone();
    let UsagePatch {
        input_tokens,
        output_tokens,
        cache_read_tokens,
        cache_write_tokens,
        cost_usd,
        reported_cost,
        reported_tokens,
        context_used,
        context_size,
        turn,
        models,
        breakdown,
        subscription,
    } = patch;
    usage.turns.extend(turn);
    if let Some(subscription) = subscription {
        usage.subscription = subscription;
    }
    if let Some(models) = models {
        usage.models = models;
    }
    if breakdown.is_some() {
        usage.breakdown = breakdown;
    }
    if let Some(n) = input_tokens {
        usage.input_tokens = n;
    }
    if let Some(n) = output_tokens {
        usage.output_tokens = n;
    }
    if let Some(n) = cache_read_tokens {
        usage.cache_read_tokens = n;
    }
    if let Some(n) = cache_write_tokens {
        usage.cache_write_tokens = n;
    }
    merge(&mut usage.cost_usd, cost_usd);
    if let Some(cost) = reported_cost {
        if cost.currency != "USD" {
            usage.cost_usd = None;
        }
        usage.reported_cost = Some(cost);
    }
    if reported_tokens.is_some() {
        usage.reported_tokens = reported_tokens;
    }
    merge(&mut usage.context_used, context_used);
    merge(&mut usage.context_size, context_size);
    *usage != before
}
