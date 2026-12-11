//! What the thread screen shows: the thread as the Mac last wrote it, and what the user sent that the Mac has not
//! taken over yet.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use ide_companion::{COMMAND_LIFETIME_MS, Line, Request, Role, Setting, Status, Step, ThreadView, without_images};

/// How far a prompt the Mac has not taken over yet got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sending {
    /// On its way, or stored and waiting for the Mac.
    Pending,
    /// CloudKit did not store it.
    Failed,
    /// Stored, but the Mac did not take it over while the command counted.
    Unanswered,
    /// Taken by the Mac, which sends it once the request that waits is answered.
    Queued,
}

/// A row of the thread's history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Row {
    Line(Line),
    /// Two or more tool calls in a row, under the id of the first; `unfinished` of them have not ended yet.
    Tools {
        id: u64,
        count: usize,
        unfinished: usize,
    },
    /// What the user sent, with the files of the images attached.
    Prompt {
        text: String,
        images: Vec<PathBuf>,
        state: Sending,
    },
    /// The agent compacts its context now, the last row while it does (E286).
    Compacting,
}

#[derive(Debug)]
struct Prompt {
    key: u64,
    text: String,
    images: Vec<PathBuf>,
    /// The user lines the thread had when it was sent, so an earlier message with the same text does not count.
    known: HashSet<u64>,
    sent: f64,
    failed: bool,
}

/// The models and efforts a thread offers and those it runs with, as the chip in the bar shows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Chip {
    pub(crate) model: Option<Setting>,
    pub(crate) effort: Option<Setting>,
    pub(crate) models: Vec<Setting>,
    pub(crate) efforts: Vec<Setting>,
}

/// A model or effort chosen here that the Mac has not shown yet: its id and when it was sent.
type Chosen = Option<(String, f64)>;

#[derive(Debug, Default)]
pub(crate) struct Feed {
    view: Option<ThreadView>,
    loaded: bool,
    prompts: Vec<Prompt>,
    next: u64,
    /// The choice sent for each request the Mac still shows open.
    answers: HashMap<u64, String>,
    stopping: bool,
    expanded: HashSet<u64>,
    model: Chosen,
    effort: Chosen,
}

impl Feed {
    /// Takes the thread as read from the Mac; `None` keeps what was read before. Gives the image files of the prompts
    /// the Mac took over, which nothing shows any more.
    pub(crate) fn show(&mut self, view: Option<ThreadView>) -> Vec<PathBuf> {
        self.loaded = true;
        let Some(view) = view else {
            return Vec::new();
        };
        let mut taken = HashSet::new();
        let mut done = Vec::new();
        self.prompts.retain_mut(|prompt| {
            let arrived = view.lines.iter().find(|l| {
                l.role == Role::User
                    && !prompt.known.contains(&l.id)
                    && !taken.contains(&l.id)
                    && without_images(&l.text).trim() == prompt.text.trim()
            });
            let Some(line) = arrived else { return true };
            taken.insert(line.id);
            done.append(&mut prompt.images);
            false
        });
        self.answers
            .retain(|entry, _| view.requests.iter().any(|r| r.entry == *entry));
        if !matches!(view.status, Status::Running | Status::Waiting) {
            self.stopping = false;
        }
        for (chosen, now) in [(&mut self.model, &view.model), (&mut self.effort, &view.effort)] {
            if chosen.as_ref().map(|(id, _)| id) == now.as_ref().map(|s| &s.id) {
                *chosen = None;
            }
        }
        self.view = Some(view);
        done
    }

    pub(crate) fn loaded(&self) -> bool {
        self.loaded
    }

    pub(crate) fn view(&self) -> Option<&ThreadView> {
        self.view.as_ref()
    }

    /// A turn runs or the agent compacts its context, so Stop has something to stop.
    pub(crate) fn working(&self) -> bool {
        self.view
            .as_ref()
            .is_some_and(|v| v.compacting || matches!(v.status, Status::Running | Status::Waiting))
    }

    /// The history at `now`: the Mac's lines without the requests still open, then the prompts it has not taken over.
    /// Tool calls in a row fold into one [`Row::Tools`], followed by those that failed, or by all once it is expanded.
    pub(crate) fn rows(&self, now: f64) -> Vec<Row> {
        let open = self.requests();
        let lines: Vec<&Line> = self
            .view
            .iter()
            .flat_map(|v| &v.lines)
            .filter(|l| !(l.role == Role::Request && open.iter().any(|r| r.entry == l.id)) && !l.text.trim().is_empty())
            .collect();
        let mut rows = Vec::with_capacity(lines.len());
        let mut at = 0;
        while let Some(first) = lines.get(at) {
            let run = lines[at..].iter().take_while(|l| l.role == Role::Tool).count();
            if run < 2 {
                rows.push(Row::Line((*first).clone()));
                at += 1;
                continue;
            }
            let tools = &lines[at..at + run];
            let expanded = self.expanded(first.id);
            rows.push(Row::Tools {
                id: first.id,
                count: run,
                unfinished: tools
                    .iter()
                    .filter(|l| matches!(l.tool, Some(Step::Running | Step::Pending)))
                    .count(),
            });
            rows.extend(
                tools
                    .iter()
                    .filter(|l| expanded || l.tool == Some(Step::Failed))
                    .map(|l| Row::Line((*l).clone())),
            );
            at += run;
        }
        let prompts = self.prompts.iter().map(|p| Row::Prompt {
            text: p.text.clone(),
            images: p.images.clone(),
            state: if p.failed {
                Sending::Failed
            } else if !open.is_empty() {
                Sending::Queued
            } else if now - p.sent > COMMAND_LIFETIME_MS {
                Sending::Unanswered
            } else {
                Sending::Pending
            },
        });
        rows.extend(prompts);
        if self.compacting() {
            rows.push(Row::Compacting);
        }
        rows
    }

    /// The requests that wait for the user's answer.
    pub(crate) fn requests(&self) -> Vec<Request> {
        self.view.as_ref().map(|v| v.requests.clone()).unwrap_or_default()
    }

    /// The request a typed message answers rather than waits behind: the only one open, when the Mac names it by its
    /// token, takes typed answers for it and none was sent yet; with several open, or from a Mac that names none, the
    /// message goes as a message, as the view may be stale and answer another request than meant (E283).
    pub(crate) fn typed_answer(&self) -> Option<&Request> {
        let [only] = self.view.as_ref()?.requests.as_slice() else {
            return None;
        };
        (only.takes_text && !only.token.is_empty() && !self.answers.contains_key(&only.entry)).then_some(only)
    }

    /// The token of open request `entry`, which its answer names; `None` once it is no longer open.
    pub(crate) fn token(&self, entry: u64) -> Option<String> {
        (self.view.as_ref()?.requests.iter())
            .find(|request| request.entry == entry)
            .map(|request| request.token.clone())
    }

    /// Whether the agent compacts its context now.
    pub(crate) fn compacting(&self) -> bool {
        self.view.as_ref().is_some_and(|view| view.compacting)
    }

    /// Notes prompt `text` with the files of `images` sent at `now`; the key names it in [`Feed::failed`].
    pub(crate) fn prompt(&mut self, text: &str, images: Vec<PathBuf>, now: f64) -> u64 {
        self.next += 1;
        let known = self
            .view
            .iter()
            .flat_map(|v| &v.lines)
            .filter(|l| l.role == Role::User)
            .map(|l| l.id)
            .collect();
        self.prompts.push(Prompt {
            key: self.next,
            text: text.to_owned(),
            images,
            known,
            sent: now,
            failed: false,
        });
        self.next
    }

    /// Marks prompt `key` as not stored.
    pub(crate) fn failed(&mut self, key: u64) {
        if let Some(prompt) = self.prompts.iter_mut().find(|p| p.key == key) {
            prompt.failed = true;
        }
    }

    /// Drops the prompt of `text` and `images`, so it can be sent again.
    pub(crate) fn forget(&mut self, text: &str, images: &[PathBuf]) {
        if let Some(at) = self.prompts.iter().position(|p| p.text == text && p.images == images) {
            self.prompts.remove(at);
        }
    }

    pub(crate) fn answer(&mut self, entry: u64, choice: &str) {
        self.answers.insert(entry, choice.to_owned());
    }

    pub(crate) fn unanswer(&mut self, entry: u64) {
        self.answers.remove(&entry);
    }

    /// The choice sent for request `entry`, while the Mac still shows it open.
    pub(crate) fn answered(&self, entry: u64) -> Option<&str> {
        self.answers.get(&entry).map(String::as_str)
    }

    pub(crate) fn set_stopping(&mut self, stopping: bool) {
        self.stopping = stopping;
    }

    pub(crate) fn stopping(&self) -> bool {
        self.stopping
    }

    /// Something was sent that the Mac has not shown yet, so the thread is worth reading again soon.
    pub(crate) fn waits_for_mac(&self) -> bool {
        self.prompts.iter().any(|p| !p.failed) || !self.answers.is_empty() || self.stopping
    }

    /// The thread may change any moment: the Mac has not shown what was sent, or its agent works, whose text would
    /// otherwise arrive only with iCloud's pushes, which iOS holds back.
    pub(crate) fn follows_mac(&self) -> bool {
        self.waits_for_mac()
            || self
                .view
                .as_ref()
                .is_some_and(|view| view.status == Status::Running || view.compacting)
    }

    /// What the chip shows at `now`: the Mac's choices with those made here that it has not shown yet; `None` when the
    /// thread offers none.
    pub(crate) fn chip(&self, now: f64) -> Option<Chip> {
        let view = self.view.as_ref()?;
        if view.models.is_empty() && view.efforts.is_empty() {
            return None;
        }
        let pick = |chosen: &Chosen, offered: &[Setting], current: &Option<Setting>| {
            chosen
                .as_ref()
                .filter(|(_, sent)| now - sent <= COMMAND_LIFETIME_MS)
                .and_then(|(id, _)| offered.iter().find(|s| s.id == *id).cloned())
                .or_else(|| current.clone())
        };
        Some(Chip {
            model: pick(&self.model, &view.models, &view.model),
            effort: pick(&self.effort, &view.efforts, &view.effort),
            models: view.models.clone(),
            efforts: view.efforts.clone(),
        })
    }

    /// Notes `model` and `effort` as chosen at `now`, shown until the Mac shows them; `None` leaves one as it is.
    pub(crate) fn configure(&mut self, model: Option<&str>, effort: Option<&str>, now: f64) {
        if let Some(model) = model {
            self.model = Some((model.to_owned(), now));
        }
        if let Some(effort) = effort {
            self.effort = Some((effort.to_owned(), now));
        }
    }

    /// Forgets what was chosen here, as it did not reach the Mac.
    pub(crate) fn unconfigure(&mut self) {
        self.model = None;
        self.effort = None;
    }

    pub(crate) fn toggle(&mut self, id: u64) {
        if !self.expanded.remove(&id) {
            self.expanded.insert(id);
        }
    }

    pub(crate) fn expanded(&self, id: u64) -> bool {
        self.expanded.contains(&id)
    }
}

/// Beyond this many changed rows the whole table is loaded again, as after older lines came in above.
const MOST_RELOADS: usize = 8;

/// The indexes at which `new` differs from `old` where both have a row; `None` when so many differ, or nothing was
/// shown, that loading the whole table is cheaper.
pub(crate) fn differing(old: &[Row], new: &[Row]) -> Option<Vec<usize>> {
    let changed: Vec<usize> = (0..old.len().min(new.len())).filter(|&n| old[n] != new[n]).collect();
    (!old.is_empty() && changed.len() <= MOST_RELOADS).then_some(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_rows_that_changed_are_built_again() {
        let row = |id, text| Row::Line(line(id, Role::Agent, text));
        let old = [row(1, "a"), row(2, "b")];
        assert_eq!(
            differing(&old, &[row(1, "a"), row(2, "bc"), row(3, "d")]),
            Some(vec![1])
        );
        assert_eq!(differing(&old, &[row(1, "a")]), Some(vec![]));
        assert_eq!(differing(&[], &old), None);
        let shifted: Vec<Row> = (0..20).map(|n| row(n, "x")).collect();
        let older: Vec<Row> = (100..120).map(|n| row(n, "x")).collect();
        assert_eq!(differing(&shifted, &older), None);
    }
    use ide_companion::{Choice, RequestKind};

    fn line(id: u64, role: Role, text: &str) -> Line {
        Line {
            id,
            role,
            text: text.into(),
            tool: None,
            streaming: false,
        }
    }

    fn tool(id: u64, step: Step) -> Line {
        Line {
            tool: Some(step),
            ..line(id, Role::Tool, "cargo test")
        }
    }

    fn view(lines: Vec<Line>, requests: Vec<Request>, status: Status) -> ThreadView {
        ThreadView {
            session: "s".into(),
            lines,
            requests,
            status,
            ..ThreadView::default()
        }
    }

    #[test]
    fn a_prompt_shows_as_sending_until_the_mac_has_it() {
        let mut feed = Feed::default();
        feed.show(Some(view(vec![line(1, Role::User, "go")], vec![], Status::Idle)));
        feed.prompt("go", vec![], 0.0);
        let sending = |feed: &Feed, now| {
            feed.rows(now)
                .iter()
                .filter_map(|r| match r {
                    Row::Prompt { state, .. } => Some(*state),
                    Row::Line(_) | Row::Tools { .. } | Row::Compacting => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(sending(&feed, 1.0), [Sending::Pending]);
        assert!(feed.waits_for_mac());
        assert_eq!(sending(&feed, COMMAND_LIFETIME_MS + 1.0), [Sending::Unanswered]);
        let lines = vec![line(1, Role::User, "go"), line(2, Role::User, "go ")];
        feed.show(Some(view(lines, vec![], Status::Running)));
        assert!(sending(&feed, 1.0).is_empty());
        assert!(feed.working());
        let key = feed.prompt("again", vec![], 0.0);
        feed.failed(key);
        assert_eq!(sending(&feed, 1.0), [Sending::Failed]);
        assert!(!feed.waits_for_mac());
        feed.forget("again", &[]);
        assert!(sending(&feed, 1.0).is_empty());
    }

    #[test]
    fn a_thread_is_followed_while_its_agent_works_and_not_once_it_is_done() {
        let mut feed = Feed::default();
        feed.show(Some(view(vec![], vec![], Status::Running)));
        assert!(feed.follows_mac() && !feed.waits_for_mac());
        feed.show(Some(view(vec![line(1, Role::Agent, "done")], vec![], Status::Idle)));
        assert!(!feed.follows_mac());
        feed.show(Some(view(vec![], vec![], Status::Waiting)));
        assert!(!feed.follows_mac());
    }

    #[test]
    fn a_prompt_of_images_alone_hands_its_files_back_once_the_mac_has_it() {
        let mut feed = Feed::default();
        feed.show(Some(view(vec![], vec![], Status::Idle)));
        let images = vec![PathBuf::from("/tmp/a.jpg"), PathBuf::from("/tmp/b.jpg")];
        feed.prompt("", images.clone(), 0.0);
        assert!(matches!(&feed.rows(1.0)[..], [Row::Prompt { images: shown, .. }] if *shown == images));
        assert!(feed.show(None).is_empty());
        let lines = vec![line(1, Role::User, &ide_companion::with_images("", "2 images"))];
        let arrived = feed.show(Some(view(lines, vec![], Status::Running)));
        assert_eq!(arrived, images);
        assert!(matches!(&feed.rows(1.0)[..], [Row::Line(l)] if l.id == 1));
        feed.prompt("look", vec![PathBuf::from("/tmp/c.jpg")], 0.0);
        let lines = vec![
            line(1, Role::User, "📷 2 images"),
            line(2, Role::User, &ide_companion::with_images("look", "1 image")),
        ];
        assert_eq!(feed.show(Some(view(lines, vec![], Status::Running))).len(), 1);
    }

    #[test]
    fn a_choice_of_model_shows_until_the_mac_has_it() {
        let setting = |id: &str| Setting {
            id: id.into(),
            label: id.to_uppercase(),
        };
        let mut feed = Feed::default();
        feed.show(Some(view(vec![], vec![], Status::Idle)));
        assert_eq!(feed.chip(0.0), None);
        let offering = |model: &str| ThreadView {
            model: Some(setting(model)),
            effort: Some(setting("low")),
            models: vec![setting("opus"), setting("sonnet")],
            efforts: vec![setting("low"), setting("high")],
            ..view(vec![], vec![], Status::Idle)
        };
        feed.show(Some(offering("opus")));
        feed.configure(Some("sonnet"), Some("high"), 0.0);
        let chip = feed.chip(1.0).expect("a chip");
        assert_eq!(
            (chip.model, chip.effort),
            (Some(setting("sonnet")), Some(setting("high")))
        );
        feed.show(Some(offering("sonnet")));
        let chip = feed.chip(1.0).expect("a chip");
        assert_eq!(chip.effort, Some(setting("high")));
        assert_eq!(
            feed.chip(COMMAND_LIFETIME_MS + 1.0).and_then(|c| c.effort),
            Some(setting("low"))
        );
        feed.unconfigure();
        assert_eq!(feed.chip(1.0).and_then(|c| c.model), Some(setting("sonnet")));
        feed.configure(Some("gone"), None, 0.0);
        assert_eq!(feed.chip(1.0).and_then(|c| c.model), Some(setting("sonnet")));
    }

    #[test]
    fn open_requests_leave_the_history_and_answers_wait_for_the_mac() {
        let request = Request {
            entry: 2,
            kind: RequestKind::Permission,
            title: "Edit".into(),
            detail: String::new(),
            choices: vec![Choice {
                id: "allow".into(),
                label: "Allow".into(),
                allows: true,
                always: false,
            }],
            takes_text: true,
            questions: Vec::new(),
            token: "t2".into(),
            declinable: false,
        };
        let lines = vec![line(1, Role::Agent, "hi"), line(2, Role::Request, "Edit")];
        let mut feed = Feed::default();
        feed.show(Some(view(lines.clone(), vec![request.clone()], Status::Waiting)));
        assert_eq!(feed.rows(0.0).len(), 1);
        assert_eq!(feed.typed_answer().map(|r| r.entry), Some(2));
        feed.prompt("later", vec![], 0.0);
        let queued = |feed: &Feed| {
            matches!(
                feed.rows(COMMAND_LIFETIME_MS + 1.0).last(),
                Some(Row::Prompt {
                    state: Sending::Queued,
                    ..
                })
            )
        };
        assert!(queued(&feed));
        feed.forget("later", &[]);
        feed.answer(2, "allow");
        assert_eq!(feed.typed_answer(), None);
        assert_eq!(feed.answered(2), Some("allow"));
        feed.show(None);
        assert_eq!(feed.answered(2), Some("allow"));
        feed.show(Some(view(lines.clone(), vec![], Status::Running)));
        assert_eq!(feed.answered(2), None);
        assert_eq!(feed.rows(0.0).len(), 2);
        feed.toggle(1);
        assert!(feed.expanded(1));
        let older = Request {
            takes_text: false,
            ..request
        };
        feed.show(Some(view(lines, vec![older], Status::Waiting)));
        assert_eq!(feed.typed_answer(), None);
    }

    #[test]
    fn a_typed_message_answers_only_the_one_request_that_waits_and_names_its_token() {
        let request = |entry: u64, token: &str| Request {
            entry,
            kind: RequestKind::Question,
            title: "Which?".into(),
            detail: String::new(),
            choices: Vec::new(),
            takes_text: true,
            questions: Vec::new(),
            token: token.into(),
            declinable: true,
        };
        let mut feed = Feed::default();
        feed.show(Some(view(vec![], vec![request(1, "a")], Status::Waiting)));
        assert_eq!(feed.typed_answer().map(|r| r.entry), Some(1));
        assert_eq!(feed.token(1).as_deref(), Some("a"));
        assert_eq!(feed.token(2), None);
        feed.show(Some(view(
            vec![],
            vec![request(1, "a"), request(2, "b")],
            Status::Waiting,
        )));
        assert_eq!(feed.typed_answer(), None, "with two open the message is a message");
        feed.show(Some(view(vec![], vec![request(1, "")], Status::Waiting)));
        assert_eq!(feed.typed_answer(), None, "an older Mac names no request");
    }

    #[test]
    fn a_compacting_agent_works() {
        let mut feed = Feed::default();
        feed.show(Some(ThreadView {
            compacting: true,
            ..view(vec![], vec![], Status::Idle)
        }));
        assert!(feed.working() && feed.compacting() && feed.follows_mac());
        assert_eq!(feed.rows(0.0).last(), Some(&Row::Compacting));
    }

    #[test]
    fn tool_calls_in_a_row_fold_into_one_row_that_keeps_failures_in_view() {
        let lines = vec![
            tool(1, Step::Done),
            tool(2, Step::Failed),
            tool(3, Step::Running),
            line(4, Role::Agent, "done"),
            tool(5, Step::Done),
        ];
        let mut feed = Feed::default();
        feed.show(Some(view(lines, vec![], Status::Running)));
        let ids = |feed: &Feed| {
            feed.rows(0.0)
                .iter()
                .map(|r| match r {
                    Row::Line(l) => l.id,
                    Row::Tools { id, .. } => id + 100,
                    Row::Prompt { .. } | Row::Compacting => 0,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            feed.rows(0.0)[0],
            Row::Tools {
                id: 1,
                count: 3,
                unfinished: 1
            }
        );
        assert_eq!(ids(&feed), [101, 2, 4, 5]);
        feed.toggle(1);
        assert_eq!(ids(&feed), [101, 1, 2, 3, 4, 5]);
        feed.toggle(1);
        assert_eq!(ids(&feed), [101, 2, 4, 5]);
    }
}
