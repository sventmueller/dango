//! What the thread screen shows: the thread as the Mac last wrote it, and what the user sent that the Mac has not
//! taken over yet.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use ide_companion::prompts::{Arrived, Prompts, Sent};
use ide_companion::{
    COMMAND_LIFETIME_MS, Line, ModeChoice, Pictured, Request, Role, Setting, Status, Step, ThreadView, without_images,
};

pub(crate) use ide_companion::prompts::Sending;

/// How long a mode chosen here shows while the thread still runs in another: as long as the Mac has to take a
/// command, after which a refusal of the agent would otherwise show the wrong mode (R150).
const MODE_PATIENCE_MS: f64 = 30_000.0;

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
    /// The pictures the tool calls above it returned, or, `sent`, those of the user's message below it, each by its
    /// entry and its place there.
    Pictures {
        all: Vec<(u64, usize)>,
        sent: bool,
    },
    /// What the user sent as command `id`, with the files of the images attached.
    Prompt {
        id: String,
        text: String,
        images: Vec<PathBuf>,
        state: Sending,
    },
    /// The agent compacts its context now, the last row while it does (E286).
    Compacting,
    /// Older lines were left out, the first row while they are (E406).
    Trimmed,
}

/// The models, efforts and permission modes a thread offers and those it runs with, as the chips in the bar show them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Chip {
    pub(crate) model: Option<Setting>,
    pub(crate) effort: Option<Setting>,
    pub(crate) models: Vec<Setting>,
    pub(crate) efforts: Vec<Setting>,
    pub(crate) modes: Vec<ModeChoice>,
}

impl Chip {
    /// Whether the model chip shows: the thread names its model or effort, or offers some to choose (E407).
    pub(crate) fn settings(&self) -> bool {
        self.model.is_some() || self.effort.is_some() || self.offers()
    }

    /// Whether the model chip has a menu: the thread offers models or efforts to choose.
    pub(crate) fn offers(&self) -> bool {
        !self.models.is_empty() || !self.efforts.is_empty()
    }
}

/// A permission mode chosen here: its id, when it was sent, and the ids the thread ran in then.
#[derive(Debug)]
struct ChosenMode {
    id: String,
    sent: f64,
    before: Vec<String>,
}

/// A model or effort chosen here that the Mac has not shown yet: its id and when it was sent.
type Chosen = Option<(String, f64)>;

#[derive(Debug, Default)]
pub(crate) struct Feed {
    view: Option<ThreadView>,
    loaded: bool,
    prompts: Prompts,
    /// The choice sent for each request the Mac still shows open.
    answers: HashMap<u64, String>,
    stopping: bool,
    expanded: HashSet<u64>,
    model: Chosen,
    effort: Chosen,
    mode: Option<ChosenMode>,
}

impl Feed {
    /// Takes the thread as read from the Mac at `now`; `None` keeps what was read before. Gives what arrived of the
    /// prompts sent from here.
    pub(crate) fn show(&mut self, view: Option<ThreadView>, now: f64) -> Arrived {
        self.loaded = true;
        let Some(view) = view else {
            return Arrived::default();
        };
        let done = self.prompts.arrive(&view, now);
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
        if self.mode.as_ref().is_some_and(|m| checked(&view.modes) != m.before) {
            self.mode = None;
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

    /// Older lines were left out of the thread, which the Mac still has (E406).
    pub(crate) fn trimmed(&self) -> bool {
        self.view.as_ref().is_some_and(|view| view.trimmed)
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
        let mut rows = Vec::with_capacity(lines.len() + 1);
        if self.trimmed() {
            rows.push(Row::Trimmed);
        }
        let mut at = 0;
        while let Some(first) = lines.get(at) {
            let run = lines[at..].iter().take_while(|l| l.role == Role::Tool).count();
            if first.role == Role::User && first.pictures > 0 {
                rows.extend(pictures(&lines[at..=at]));
                let text = without_images(&first.text).to_owned();
                if !text.is_empty() {
                    rows.push(Row::Line(Line {
                        text,
                        ..(*first).clone()
                    }));
                }
                at += 1;
                continue;
            }
            if run < 2 {
                rows.push(Row::Line((*first).clone()));
                rows.extend(pictures(&lines[at..=at]));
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
            rows.extend(pictures(tools));
            at += run;
        }
        let prompts = self
            .prompts
            .shown(!open.is_empty(), now)
            .into_iter()
            .map(|p| Row::Prompt {
                id: p.id,
                text: p.text,
                images: p.images,
                state: p.state,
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

    /// Notes prompt `text` with the files of `images`, sent as command `id` at `sent`, against the user lines shown
    /// now; one noted already stays.
    pub(crate) fn prompt(&mut self, id: &str, text: &str, images: Vec<PathBuf>, sent: f64) {
        let known = Prompts::known_in(self.view.as_ref());
        self.prompts.note(id, (text, images, sent), known, None);
    }

    /// Notes prompt `id` as kept in the outbox: its text, images and time, the user lines `known` when it was sent and
    /// how far it got; one noted already stays.
    pub(crate) fn restore(
        &mut self,
        id: &str,
        shown: (&str, Vec<PathBuf>, f64),
        known: Option<HashSet<u64>>,
        failure: Option<Sending>,
    ) {
        self.prompts.note(id, shown, known, failure);
    }

    /// The user lines prompt `id` was sent against, sorted for the outbox; `None` where they were not known (E415).
    pub(crate) fn known(&self, id: &str) -> Option<Vec<u64>> {
        self.prompts.known(id)
    }

    /// Notes that prompt `id` did not get through, as [`Sending::Failed`] or [`Sending::Refused`].
    pub(crate) fn failed(&mut self, id: &str, failure: Sending) {
        self.prompts.failed(id, failure);
    }

    /// Prompt `id` as sent, for sending it again.
    pub(crate) fn sent(&self, id: &str) -> Option<Sent> {
        self.prompts.sent(id)
    }

    /// Drops prompt `id`, which goes again as another command.
    pub(crate) fn forget(&mut self, id: &str) {
        self.prompts.forget(id);
    }

    /// Prompt `id` goes again under its id, and waits as if just sent.
    pub(crate) fn resending(&mut self, id: &str) {
        self.prompts.resending(id);
    }

    /// Notes on prompt `id` what the deliverer heard of it; whether this thread shows it.
    pub(crate) fn hear(&mut self, id: &str, delivery: &ide_companion::deliver::Delivery) -> bool {
        self.prompts.hear(id, delivery)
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
        self.prompts.waiting() || !self.answers.is_empty() || self.stopping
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
    /// thread neither names its model or effort nor offers anything to choose.
    pub(crate) fn chip(&self, now: f64) -> Option<Chip> {
        let view = self.view.as_ref()?;
        let named = view.model.is_some() || view.effort.is_some();
        if !named && view.models.is_empty() && view.efforts.is_empty() && view.modes.is_empty() {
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
            modes: self.modes(view, now),
        })
    }

    /// The thread's modes with the one chosen here checked in its section, while the thread has not moved on since.
    fn modes(&self, view: &ThreadView, now: f64) -> Vec<ModeChoice> {
        let mut modes = view.modes.clone();
        let chosen = self
            .mode
            .as_ref()
            .filter(|m| now - m.sent <= MODE_PATIENCE_MS)
            .and_then(|m| modes.iter().find(|c| c.id == m.id && c.enabled))
            .map(|c| (c.id.clone(), c.section));
        if let Some((id, section)) = chosen {
            for mode in modes.iter_mut().filter(|m| m.section == section) {
                mode.checked = mode.id == id;
            }
        }
        modes
    }

    /// Notes permission mode `id` as chosen at `now`, shown until the thread runs in another mode than now.
    pub(crate) fn set_mode(&mut self, id: &str, now: f64) {
        let before = self.view.as_ref().map(|v| checked(&v.modes)).unwrap_or_default();
        self.mode = Some(ChosenMode {
            id: id.to_owned(),
            sent: now,
            before,
        });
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
        self.mode = None;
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

/// The row of the pictures of `lines`, tool calls with their subagents' or one message of the user; it stays in view
/// while the calls' group is closed.
fn pictures(lines: &[&Line]) -> Option<Row> {
    let own = |line: &Line| Pictured {
        entry: line.id,
        pictures: line.pictures,
    };
    let all: Vec<(u64, usize)> = (lines.iter())
        .flat_map(|line| std::iter::once(own(line)).chain(line.below.iter().copied()))
        .flat_map(|from| (0..from.pictures).map(move |index| (from.entry, index)))
        .collect();
    let sent = lines.first().is_some_and(|line| line.role == Role::User);
    (!all.is_empty()).then_some(Row::Pictures { all, sent })
}

fn checked(modes: &[ModeChoice]) -> Vec<String> {
    modes.iter().filter(|m| m.checked).map(|m| m.id.clone()).collect()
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
mod tests;
