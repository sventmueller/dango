//! The work this server gave to others, each under an id written down before it is sent. What was sent without an answer
//! is unclear until the other server says what became of the id; it is never sent again on a guess.

use std::io;
use std::path::PathBuf;

use ide_core::atomic_write;
use serde::{Deserialize, Serialize};

use crate::wire::{Errand, Stage, Standing};

/// How many are remembered; the oldest that are over leave first.
const MOST: usize = 1000;

/// How far work for another server came.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// It never reached the other server, and never will by itself.
    NotSent,
    /// It went out, and nobody knows whether it arrived.
    Unclear,
    /// The other server has it and says how it stands there.
    Taken(Stage),
}

impl State {
    pub fn is_over(self) -> bool {
        match self {
            State::NotSent => true,
            State::Unclear => false,
            State::Taken(stage) => stage.is_over(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub server: String,
    pub id: String,
    /// In seconds since 1970.
    pub at: u64,
    /// The thread or the automation it is for, by its id.
    pub by: String,
    pub errand: Errand,
    pub state: State,
}

pub struct Sent {
    file: PathBuf,
    kept: Vec<Entry>,
}

impl Sent {
    pub fn open(file: PathBuf) -> io::Result<Sent> {
        let kept = atomic_write::read_json(&file)?.unwrap_or_default();
        Ok(Sent { file, kept })
    }

    fn change(&mut self, change: impl FnOnce(&mut Vec<Entry>)) -> io::Result<()> {
        let mut next = self.kept.clone();
        change(&mut next);
        while next.len() > MOST {
            let oldest = next.iter().position(|entry| entry.state.is_over()).unwrap_or(0);
            next.remove(oldest);
        }
        atomic_write::write_json(&self.file, &next)?;
        self.kept = next;
        Ok(())
    }

    /// Notes `entry` as unclear before it goes out, so that an end of this server on the way leaves it so.
    pub fn begin(&mut self, entry: Entry) -> io::Result<()> {
        self.change(|kept| {
            kept.push(Entry {
                state: State::Unclear,
                ..entry
            });
        })
    }

    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.kept.iter().find(|entry| entry.id == id)
    }

    /// Notes how the work `id` stands now, unless it is over already.
    pub fn became(&mut self, id: &str, state: State) -> io::Result<()> {
        let differs = |entry: &Entry| entry.id == id && !entry.state.is_over() && entry.state != state;
        if !self.kept.iter().any(differs) {
            return Ok(());
        }
        self.change(|kept| {
            if let Some(entry) = kept.iter_mut().find(|entry| differs(entry)) {
                entry.state = state;
            }
        })
    }

    /// Takes in what `server` says of the work `id` it was asked about; whether it said it of that and has it. One that
    /// it never saw was not sent.
    pub fn told(&mut self, (server, id): (&str, &str), standing: &Standing) -> io::Result<bool> {
        if standing.id != id || self.get(id).is_none_or(|entry| entry.server != server) {
            return Ok(false);
        }
        let state = match standing.stage {
            Stage::Missing => State::NotSent,
            stage => State::Taken(stage),
        };
        self.became(id, state)?;
        Ok(true)
    }

    /// The ids of the work at `server` of which more may come.
    pub fn open_at(&self, server: &str) -> Vec<String> {
        let open = |entry: &&Entry| entry.server == server && !entry.state.is_over();
        self.kept.iter().filter(open).map(|entry| entry.id.clone()).collect()
    }

    /// The last work for the thread or automation `by`.
    pub fn last_of(&self, by: &str) -> Option<&Entry> {
        self.kept.iter().rev().find(|entry| entry.by == by)
    }

    /// Lets go of what is open at `server`, which this one is not connected with any more: nobody hears of it again,
    /// also where that could not be written down.
    pub fn part(&mut self, server: &str) -> io::Result<()> {
        if self.open_at(server).is_empty() {
            return Ok(());
        }
        for entry in &mut self.kept {
            if entry.server == server && !entry.state.is_over() {
                entry.state = State::Taken(Stage::Lapsed);
            }
        }
        atomic_write::write_json(&self.file, &self.kept)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str) -> Entry {
        Entry {
            server: "evo".into(),
            id: id.into(),
            at: 1,
            by: "nightly".into(),
            errand: Errand::Order {
                project: "p".into(),
                title: "t".into(),
                text: "x".into(),
            },
            state: State::NotSent,
        }
    }

    fn standing(id: &str, stage: Stage) -> Standing {
        Standing { id: id.into(), stage }
    }

    #[test]
    fn work_is_unclear_from_before_it_goes_out_until_the_other_server_says_what_became_of_it() {
        let folder = ide_core::testing::scratch("sent");
        let file = folder.path().join("sent.json");
        let mut sent = Sent::open(file.clone()).unwrap();
        sent.begin(entry("1")).unwrap();
        sent.begin(entry("2")).unwrap();
        // This server ended before it heard an answer.
        let mut sent = Sent::open(file.clone()).unwrap();
        assert_eq!(sent.last_of("nightly").unwrap().state, State::Unclear);
        assert_eq!(sent.open_at("evo"), ["1", "2"]);
        assert!(sent.told(("evo", "1"), &standing("1", Stage::Running)).unwrap());
        assert!(sent.told(("evo", "2"), &standing("2", Stage::Missing)).unwrap());
        assert_eq!(sent.get("1").unwrap().state, State::Taken(Stage::Running));
        assert_eq!(sent.get("2").unwrap().state, State::NotSent);
        assert_eq!(sent.open_at("evo"), ["1"]);
        sent.told(("evo", "1"), &standing("1", Stage::Done)).unwrap();
        sent.told(("evo", "1"), &standing("1", Stage::Running)).unwrap();
        let sent = Sent::open(file).unwrap();
        assert_eq!(sent.get("1").unwrap().state, State::Taken(Stage::Done), "it stays over");
    }

    #[test]
    fn a_server_tells_only_of_the_work_it_was_given_and_asked_about() {
        let folder = ide_core::testing::scratch("sent-bound");
        let mut sent = Sent::open(folder.path().join("sent.json")).unwrap();
        let other = Entry {
            server: "nas".into(),
            ..entry("theirs")
        };
        for entry in [entry("1"), entry("2"), other] {
            sent.begin(entry).unwrap();
        }
        for (asked, told) in [
            (("evo", "1"), "theirs"),
            (("evo", "1"), "2"),
            (("evo", "theirs"), "theirs"),
            (("evo", "unknown"), "unknown"),
        ] {
            assert!(!sent.told(asked, &standing(told, Stage::Done)).unwrap(), "{asked:?}");
        }
        for id in ["1", "2", "theirs"] {
            assert_eq!(sent.get(id).unwrap().state, State::Unclear, "{id}");
        }
    }

    #[test]
    fn nothing_waits_for_a_server_that_is_no_longer_connected() {
        let folder = ide_core::testing::scratch("sent-parted");
        let mut sent = Sent::open(folder.path().join("sent.json")).unwrap();
        sent.begin(entry("1")).unwrap();
        std::fs::remove_file(folder.path().join("sent.json")).unwrap();
        std::fs::create_dir(folder.path().join("sent.json")).unwrap();
        assert!(sent.part("evo").is_err(), "it says that it could not write it");
        assert!(sent.open_at("evo").is_empty());
        assert_eq!(sent.get("1").unwrap().state, State::Taken(Stage::Lapsed));
    }
}
