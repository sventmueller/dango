//! The entries of a source that wait for a run (docs/phase-42.md, E614): what is new is kept on the disk before anything
//! starts, and leaves only once a run has dealt with it, so an end of the server at any point loses none.

use std::collections::HashSet;
use std::path::PathBuf;

use ide_core::atomic_write;
use serde::{Deserialize, Serialize};

use crate::StepPrint;

/// The most entries one run gets.
pub const BATCH: usize = 20;
/// How often an entry is handed out before it waits for the user.
const TRIES: u32 = 3;
/// How many entries that a source no longer lists are remembered.
const REMEMBERED: usize = 5000;
/// The most entries that wait; a source is not asked for more until some are done.
const WAITING: usize = 500;

/// An entry as a source lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// What the source knows it by, unique within its `era`.
    pub id: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Waiting {
    entry: Entry,
    /// How often a run got it.
    #[serde(default)]
    tries: u32,
    /// The steps that were carried out with it, or may have been.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    steps: Vec<Stepped>,
}

/// A step that was carried out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
enum Stepped {
    /// Its place among the steps, as inboxes held it before.
    Place(usize),
    Print(StepPrint),
}

impl Stepped {
    /// The prints it stands for among the steps `now`: where its place is gone, any of them may be the one.
    fn prints(self, now: &[StepPrint]) -> Vec<StepPrint> {
        match self {
            Stepped::Print(print) => vec![print],
            Stepped::Place(place) => now.get(place).map_or_else(|| now.to_vec(), |print| vec![print.clone()]),
        }
    }
}

impl Waiting {
    fn new(entry: Entry) -> Waiting {
        Waiting {
            entry,
            tries: 0,
            steps: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    /// Which source this is, so that another one starts anew.
    #[serde(default)]
    place: String,
    /// What the source calls its numbering, such as a mailbox's UIDVALIDITY; none before it was asked first.
    era: Option<String>,
    /// The last number taken in, for a source that numbers its entries in their order.
    #[serde(default)]
    mark: u64,
    /// The ids already taken in, the latest last.
    known: Vec<String>,
    waiting: Vec<Waiting>,
}

/// What a run gets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Batch {
    pub entries: Vec<Entry>,
    /// The steps an earlier run already carried out with these entries, or may have, which are not repeated.
    pub steps: Vec<StepPrint>,
}

/// The entries of one automation's source.
#[derive(Debug)]
pub struct Inbox {
    file: PathBuf,
    kept: Kept,
}

impl Inbox {
    /// The one `file` keeps; one that cannot be read is an error, as starting anew would lose what waits.
    pub fn open(file: PathBuf) -> std::io::Result<Inbox> {
        let kept = atomic_write::read_json(&file)?.unwrap_or_default();
        Ok(Inbox { file, kept })
    }

    /// Belongs to the source `place` from now on; what another one brought is forgotten.
    pub fn at(&mut self, place: &str) -> std::io::Result<()> {
        if self.kept.place == place {
            return Ok(());
        }
        self.keep(Kept {
            place: place.to_owned(),
            ..Kept::default()
        })
    }

    /// Whether it belongs to the source `place`.
    pub fn is_at(&self, place: &str) -> bool {
        self.kept.place == place
    }

    /// Counts what the source has at the next look as known, as after a pause; what waits goes on waiting.
    pub fn start_over(&mut self) -> std::io::Result<()> {
        let mut next = self.kept.clone();
        next.era = None;
        self.keep(next)
    }

    /// The numbering of the source and how far it was read; none before it was asked first.
    pub fn since(&self) -> Option<(&str, u64)> {
        self.kept.era.as_deref().map(|era| (era, self.kept.mark))
    }

    /// How many more entries can wait.
    pub fn room(&self) -> usize {
        WAITING.saturating_sub(self.kept.waiting.len())
    }

    /// Takes in the `entries` a source brought that was asked for all after `since`, and the `mark` after them. Nothing
    /// happens where another look was faster, whose entries are the same.
    pub fn take_after(
        &mut self,
        since: Option<(&str, u64)>,
        (era, mark): (&str, u64),
        entries: Vec<Entry>,
    ) -> std::io::Result<()> {
        if self.since() != since {
            return Ok(());
        }
        let mut next = self.kept.clone();
        let goes_on = next.era.as_deref() == Some(era);
        next.era = Some(era.to_owned());
        next.mark = mark;
        next.known.clear();
        if goes_on {
            next.waiting.extend(entries.into_iter().map(Waiting::new));
        }
        if next == self.kept { Ok(()) } else { self.keep(next) }
    }

    /// Takes in what is new among all that the source lists now. What it lists when it is asked first, or after it
    /// numbered its entries anew, counts as known. Nothing changes where it cannot be kept.
    pub fn take_in(&mut self, era: &str, listed: Vec<Entry>) -> std::io::Result<()> {
        let mut next = self.kept.clone();
        let is_first = next.era.as_deref() != Some(era);
        if is_first {
            next.era = Some(era.to_owned());
            next.known.clear();
        }
        let mut known: HashSet<String> = next.known.iter().cloned().collect();
        let mut listed_now = HashSet::new();
        for entry in listed {
            listed_now.insert(entry.id.clone());
            if known.contains(&entry.id) {
                continue;
            }
            if !is_first {
                // One that finds no room stays unknown and comes with a later listing.
                if next.waiting.len() >= WAITING {
                    continue;
                }
                next.waiting.push(Waiting::new(entry.clone()));
            }
            known.insert(entry.id.clone());
            next.known.push(entry.id);
        }
        let mut gone = next.known.len().saturating_sub(REMEMBERED);
        next.known.retain(|id| {
            // Forgetting one that is still listed would bring it in again.
            let forget = gone > 0 && !listed_now.contains(id);
            gone -= usize::from(forget);
            !forget
        });
        if next == self.kept { Ok(()) } else { self.keep(next) }
    }

    /// The entries for a run with the steps `now` that begins now: those of a run that did not end come again by
    /// themselves, before new ones.
    pub fn hand_out(&mut self, now: &[StepPrint]) -> std::io::Result<Option<Batch>> {
        let mut next = self.kept.clone();
        for one in &mut next.waiting {
            let mut prints: Vec<StepPrint> = Vec::new();
            for print in std::mem::take(&mut one.steps)
                .into_iter()
                .flat_map(|step| step.prints(now))
            {
                if !prints.contains(&print) {
                    prints.push(print);
                }
            }
            one.steps = prints.into_iter().map(Stepped::Print).collect();
        }
        let open = |one: &Waiting| one.tries < TRIES;
        let again = next.waiting.iter().find(|one| open(one) && one.tries > 0).cloned();
        // Only those that went the same way, so no step is left out for one that never had it.
        let (tries, steps) = again.map_or((0, Vec::new()), |one| (one.tries, one.steps));
        let same = |one: &&mut Waiting| open(one) && one.tries == tries && one.steps == steps;
        let mut batch = Batch {
            entries: Vec::new(),
            steps: steps.iter().cloned().flat_map(|step| step.prints(now)).collect(),
        };
        for one in next.waiting.iter_mut().filter(same).take(BATCH) {
            one.tries += 1;
            batch.entries.push(one.entry.clone());
        }
        if batch.entries.is_empty() {
            return Ok(None);
        }
        self.keep(next)?;
        Ok(Some(batch))
    }

    /// Keeps that `step` is about to be carried out with `batch`; only then may it be.
    pub fn stepping(&mut self, batch: &Batch, step: &StepPrint) -> std::io::Result<()> {
        let mut next = self.kept.clone();
        for one in next.waiting.iter_mut().filter(|one| batch.entries.contains(&one.entry)) {
            let step = Stepped::Print(step.clone());
            if !one.steps.contains(&step) {
                one.steps.push(step);
            }
        }
        self.keep(next)
    }

    /// Keeps that `step` surely was not carried out with `batch`, so a later run may do it.
    pub fn not_stepped(&mut self, batch: &Batch, step: &StepPrint) -> std::io::Result<()> {
        let mut next = self.kept.clone();
        for one in next.waiting.iter_mut().filter(|one| batch.entries.contains(&one.entry)) {
            one.steps
                .retain(|done| !matches!(done, Stepped::Print(print) if print == step));
        }
        self.keep(next)
    }

    /// Whether a run would get anything.
    pub fn has_work(&self) -> bool {
        self.kept.waiting.iter().any(|one| one.tries < TRIES)
    }

    /// Takes `batch` off the list, as its run came to its end.
    pub fn done(&mut self, batch: &Batch) -> std::io::Result<()> {
        let mut next = self.kept.clone();
        next.waiting.retain(|one| !batch.entries.contains(&one.entry));
        self.keep(next)
    }

    /// How many entries no run could deal with, which wait for the user.
    pub fn stuck(&self) -> usize {
        self.kept.waiting.iter().filter(|one| one.tries >= TRIES).count()
    }

    /// Has the entries no run could deal with handed out once more, as the user asked.
    pub fn again(&mut self) -> std::io::Result<()> {
        let mut next = self.kept.clone();
        for one in next.waiting.iter_mut().filter(|one| one.tries >= TRIES) {
            one.tries = 1;
        }
        self.keep(next)
    }

    fn keep(&mut self, next: Kept) -> std::io::Result<()> {
        // It holds what others wrote to the user.
        let text = serde_json::to_vec(&next)?;
        atomic_write::write_private(&self.file, &text)?;
        self.kept = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(ids: &[&str]) -> Vec<Entry> {
        let entry = |id: &&str| Entry {
            id: (*id).into(),
            text: format!("text {id}"),
        };
        ids.iter().map(entry).collect()
    }

    fn ids(batch: Option<Batch>) -> Vec<String> {
        batch
            .into_iter()
            .flat_map(|batch| batch.entries)
            .map(|entry| entry.id)
            .collect()
    }

    /// The prints of steps that post to `channels`.
    fn prints(channels: &[&str]) -> Vec<StepPrint> {
        let step = |channel: &&str| serde_json::json!({"connection": "c", "action": "post", "arguments": {"channel": channel}, "text": "text"});
        let steps: Vec<_> = channels.iter().map(step).collect();
        let work = serde_json::json!({"text": "x", "model": "m", "steps": steps});
        serde_json::from_value::<crate::Connected>(work).unwrap().prints()
    }

    fn opened(dir: &ide_core::testing::Scratch) -> Inbox {
        Inbox::open(dir.join("inbox.json")).unwrap()
    }

    #[test]
    fn only_what_came_after_the_start_is_new_and_a_new_numbering_starts_over() {
        let dir = ide_core::testing::scratch("inbox-new");
        let mut inbox = opened(&dir);
        inbox.take_in("1", entries(&["a", "b"])).unwrap();
        assert_eq!(inbox.hand_out(&[]).unwrap(), None);
        inbox.take_in("1", entries(&["a", "b", "c"])).unwrap();
        inbox.take_in("1", entries(&["c", "d"])).unwrap();
        let batch = inbox.hand_out(&[]).unwrap();
        assert_eq!(ids(batch.clone()), ["c", "d"]);
        inbox.done(&batch.unwrap()).unwrap();
        inbox.take_in("2", entries(&["a", "x"])).unwrap();
        assert_eq!(inbox.hand_out(&[]).unwrap(), None);
    }

    #[test]
    fn a_source_with_numbers_goes_on_from_its_mark_and_two_looks_take_an_entry_once() {
        let dir = ide_core::testing::scratch("inbox-mark");
        let mut inbox = opened(&dir);
        inbox.at("mail").unwrap();
        inbox.take_after(None, ("7", 40), Vec::new()).unwrap();
        assert_eq!(inbox.since(), Some(("7", 40)));
        for _ in 0..2 {
            inbox
                .take_after(Some(("7", 40)), ("7", 42), entries(&["41", "42"]))
                .unwrap();
        }
        assert_eq!((inbox.room(), inbox.since()), (WAITING - 2, Some(("7", 42))));
        inbox.take_after(Some(("7", 42)), ("8", 3), entries(&["1"])).unwrap();
        assert_eq!(inbox.room(), WAITING - 2, "a new numbering brings nothing");
        inbox.start_over().unwrap();
        assert!(inbox.since().is_none() && inbox.has_work());
        inbox.at("another").unwrap();
        assert!(!inbox.has_work());
    }

    #[test]
    fn an_end_of_the_server_loses_nothing_and_repeats_no_step() {
        let dir = ide_core::testing::scratch("inbox-crash");
        let mut inbox = opened(&dir);
        inbox.take_in("1", Vec::new()).unwrap();
        inbox.take_in("1", entries(&["a"])).unwrap();
        let batch = opened(&dir).hand_out(&[]).unwrap().unwrap();
        assert!(batch.steps.is_empty());
        let step = prints(&["ops"]).remove(0);
        opened(&dir).stepping(&batch, &step).unwrap();
        opened(&dir).take_in("1", entries(&["a", "b"])).unwrap();
        let again = opened(&dir).hand_out(&[]).unwrap().unwrap();
        assert_eq!(
            (ids(Some(again.clone())), again.steps),
            (vec!["a".to_owned()], vec![step.clone()])
        );
        assert_eq!(
            ids(opened(&dir).hand_out(&[]).unwrap()),
            ["a"],
            "the third and last time"
        );
        let mut inbox = opened(&dir);
        assert_eq!(
            (inbox.stuck(), ids(inbox.hand_out(&[]).unwrap())),
            (1, vec!["b".to_owned()])
        );
        inbox.again().unwrap();
        assert_eq!(inbox.stuck(), 0);
        inbox.not_stepped(&batch, &step).unwrap();
        assert!(inbox.hand_out(&[]).unwrap().unwrap().steps.is_empty());
    }

    #[test]
    fn a_step_stays_done_wherever_it_stands_and_an_alike_one_is_another() {
        let dir = ide_core::testing::scratch("inbox-steps");
        let mut inbox = opened(&dir);
        inbox.take_in("1", Vec::new()).unwrap();
        inbox.take_in("1", entries(&["a"])).unwrap();
        let before = prints(&["ops", "team", "team"]);
        let batch = inbox.hand_out(&before).unwrap().unwrap();
        inbox.stepping(&batch, &before[1]).unwrap();
        let now = prints(&["team", "ops", "team"]);
        let done = opened(&dir).hand_out(&now).unwrap().unwrap().steps;
        let is_done: Vec<bool> = now.iter().map(|print| done.contains(print)).collect();
        assert_eq!(is_done, [true, false, false]);
    }

    #[test]
    fn a_place_kept_before_stands_for_the_step_there_and_for_any_where_it_is_gone() {
        let dir = ide_core::testing::scratch("inbox-places");
        let kept = serde_json::json!({"place": "", "era": "1", "known": ["a"], "waiting": [
            {"entry": {"id": "a", "text": "x"}, "tries": 1, "steps": [1]}
        ]});
        let done = |now: &[StepPrint]| {
            std::fs::write(dir.join("inbox.json"), kept.to_string()).unwrap();
            opened(&dir).hand_out(now).unwrap().unwrap().steps
        };
        let now = prints(&["ops", "team"]);
        assert_eq!(done(&now), [now[1].clone()]);
        assert_eq!(done(&now[..1]), [now[0].clone()], "it may be the one that was sent");
    }

    #[test]
    fn a_full_disk_moves_nothing_on() {
        let dir = ide_core::testing::scratch("inbox-full");
        let mut inbox = opened(&dir);
        inbox.take_in("1", Vec::new()).unwrap();
        // A folder in its place refuses the writing as a full disk does.
        std::fs::remove_file(dir.join("inbox.json")).unwrap();
        std::fs::create_dir_all(dir.join("inbox.json/x")).unwrap();
        assert!(inbox.take_in("1", entries(&["a"])).is_err());
        assert_eq!(inbox.hand_out(&[]).unwrap(), None, "not taken in, so it is found again");
    }

    #[test]
    fn a_run_gets_a_limited_number_and_a_long_list_stays_known() {
        let dir = ide_core::testing::scratch("inbox-many");
        let mut inbox = opened(&dir);
        inbox.take_in("1", Vec::new()).unwrap();
        let many: Vec<String> = (0..REMEMBERED + 10).map(|n| n.to_string()).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        inbox.take_in("1", entries(&many)).unwrap();
        assert_eq!(inbox.kept.waiting.len(), WAITING);
        let batch = inbox.hand_out(&[]).unwrap().unwrap();
        assert_eq!(batch.entries.len(), BATCH);
        inbox.done(&batch).unwrap();
        inbox.take_in("1", entries(&many)).unwrap();
        assert_eq!(
            inbox.kept.waiting.len(),
            WAITING,
            "what found no room before comes in now"
        );
        assert!(!inbox.kept.waiting.iter().any(|one| one.entry.id == "0"));
    }
}
