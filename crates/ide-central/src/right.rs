//! Which server may run the central workspace (docs/phase-44.md, E639). Each server keeps for itself whether the right is
//! here, whether it is on its way to another server or from one, and which connected servers claim one as well. The old
//! server gives the right up on its disk before the new one takes it, so wherever a move breaks off at most one has it.

use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;

use ide_core::atomic_write;
use serde::{Deserialize, Serialize};

/// The folder of the sealed files of a central workspace that began on this server.
pub const FIRST_FOLDER: &str = "server-central";
/// How long the old copy stays where the user does not delete it, in seconds.
pub const OLD: u64 = 30 * 24 * 60 * 60;
/// How long this server waits for a move nobody began, in seconds.
const AWAITED: u64 = 24 * 60 * 60;

/// On its way to another server; nothing works here meanwhile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leaving {
    /// The id the new server gave the move.
    pub id: String,
    pub to: String,
}

/// On its way here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arriving {
    pub id: String,
    pub from: String,
    /// When the user had this server wait for it, in seconds since 1970.
    pub since: u64,
    /// The projects of this server the user lets it see.
    pub projects: Vec<String>,
    pub stage: Arrival,
    /// What the old server said it brings; none before it came.
    #[serde(default)]
    pub load: Option<Load>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Arrival {
    Awaited,
    Comes,
    /// All of it is here and checked; the old server alone says whether it gave its right up.
    Whole,
}

/// The content of a central workspace as it is announced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Load {
    /// The id of the workspace, which it keeps.
    pub central: String,
    /// Its number at the new server.
    pub number: u64,
    pub files: u64,
    pub bytes: u64,
    pub digest: String,
}

/// Where the right went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Went {
    /// The id of the move; empty where the user gave the right up as another server had one too.
    pub id: String,
    pub to: String,
    pub digest: String,
    pub at: u64,
    /// Whether the new server said that it began.
    pub told: bool,
}

/// The last move that ended here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Began {
    pub id: String,
    pub from: String,
    pub central: String,
    pub projects: Vec<String>,
}

/// A copy that no longer counts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Old {
    pub folder: String,
    pub since: u64,
}

/// A central workspace another server claims, by its id and number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claimed {
    pub id: String,
    pub number: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    here: bool,
    /// That of the central workspace here, or of the last one that was.
    number: u64,
    folder: String,
    #[serde(default)]
    leaving: Option<Leaving>,
    #[serde(default)]
    arriving: Option<Arriving>,
    /// By the id of the connected server.
    #[serde(default)]
    others: BTreeMap<String, Claimed>,
    #[serde(default)]
    went: Option<Went>,
    #[serde(default)]
    began: Option<Began>,
    #[serde(default)]
    old: Vec<Old>,
}

/// Why the right stays as it is.
#[derive(Debug)]
pub enum Barred {
    /// There is no central workspace here.
    NotHere,
    /// There is one here already.
    Here,
    /// Another connected server claims one as well.
    Claimed,
    /// No connected server claims another one, so giving this one up would leave none.
    Only,
    /// There is no such move, or not any more.
    NoMove,
    /// The old server gave its right up already, so there is no way back.
    HandedOver,
    /// All of it is here, so only the old server can say whether it still counts.
    Whole,
    Kept(io::Error),
}

impl From<io::Error> for Barred {
    fn from(error: io::Error) -> Barred {
        Barred::Kept(error)
    }
}

/// How the new server hears where a move stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stage {
    UnderWay,
    HandedOver {
        digest: String,
    },
    /// The user went back, or there never was one of this id.
    Ended,
}

/// Every change is on the disk before it counts.
pub struct Right {
    file: PathBuf,
    kept: Kept,
}

fn folder_of(id: &str) -> String {
    format!("{FIRST_FOLDER}-{id}")
}

impl Right {
    /// What `file` keeps. Without one the right is here where `is_born` says that this server has a central workspace of
    /// its own from the start; an error where the file cannot be read, as a right given up must not come back.
    pub fn open(file: PathBuf, is_born: bool) -> io::Result<Right> {
        let kept = atomic_write::read_json(&file)?.unwrap_or_else(|| Kept {
            here: is_born,
            number: u64::from(is_born),
            folder: FIRST_FOLDER.to_owned(),
            ..Kept::default()
        });
        Ok(Right { file, kept })
    }

    fn change<T>(&mut self, change: impl FnOnce(&mut Kept) -> Result<T, Barred>) -> Result<T, Barred> {
        let mut next = self.kept.clone();
        let done = change(&mut next)?;
        if next != self.kept {
            atomic_write::write_json(&self.file, &next)?;
            self.kept = next;
        }
        Ok(done)
    }

    pub fn is_here(&self) -> bool {
        self.kept.here
    }

    /// Whether the one here may work.
    pub fn is_active(&self) -> bool {
        self.kept.here && self.kept.leaving.is_none() && self.kept.others.is_empty()
    }

    pub fn number(&self) -> u64 {
        self.kept.number
    }

    /// The name of the folder with the sealed files of the one here.
    pub fn folder(&self) -> Option<&str> {
        self.kept.here.then_some(self.kept.folder.as_str())
    }

    pub fn leaving(&self) -> Option<&Leaving> {
        self.kept.leaving.as_ref()
    }

    pub fn arriving(&self) -> Option<&Arriving> {
        self.kept.arriving.as_ref()
    }

    pub fn went(&self) -> Option<&Went> {
        self.kept.went.as_ref()
    }

    pub fn began(&self) -> Option<&Began> {
        self.kept.began.as_ref()
    }

    pub fn old(&self) -> &[Old] {
        &self.kept.old
    }

    /// The connected servers that claim one as well.
    pub fn others(&self) -> impl Iterator<Item = &String> {
        self.kept.others.keys()
    }

    /// The names of the folders this server still has a use for.
    pub fn folders(&self) -> Vec<String> {
        let here = self.folder().map(str::to_owned);
        let arriving = self.kept.arriving.as_ref().map(|arriving| folder_of(&arriving.id));
        let old = self.kept.old.iter().map(|old| old.folder.clone());
        here.into_iter().chain(arriving).chain(old).collect()
    }

    /// Notes what `server` claims now; whether that is new.
    pub fn hear(&mut self, server: &str, claimed: Option<Claimed>) -> Result<bool, Barred> {
        let before = self.kept.others.get(server).cloned();
        self.change(|kept| {
            match &claimed {
                Some(claimed) => kept.others.insert(server.to_owned(), claimed.clone()),
                None => kept.others.remove(server),
            };
            Ok(())
        })?;
        Ok(before != claimed)
    }

    /// Has the one here stop for the move `id` to the server `to`.
    pub fn leave(&mut self, to: &str, id: &str) -> Result<(), Barred> {
        self.change(|kept| {
            if !kept.here {
                return Err(Barred::NotHere);
            }
            if !kept.others.is_empty() {
                return Err(Barred::Claimed);
            }
            kept.leaving = Some(Leaving {
                id: id.to_owned(),
                to: to.to_owned(),
            });
            Ok(())
        })
    }

    /// Goes back: the one here works again, and the move counts for nothing.
    pub fn stay(&mut self) -> Result<(), Barred> {
        self.change(|kept| {
            if kept.leaving.take().is_some() {
                return Ok(());
            }
            Err(if kept.went.as_ref().is_some_and(|went| !went.told) {
                Barred::HandedOver
            } else {
                Barred::NoMove
            })
        })
    }

    /// Gives the right up for good to the server the move `id` goes to, which has all of `digest`.
    pub fn hand_over(&mut self, id: &str, digest: &str, now: u64) -> Result<(), Barred> {
        self.change(|kept| {
            let leaving = kept.leaving.take().filter(|leaving| leaving.id == id);
            let to = leaving.ok_or(Barred::NoMove)?.to;
            kept.lose(to, (id, digest), now);
            Ok(())
        })
    }

    /// Gives the right up for good as another connected server claims one too and the user keeps that.
    pub fn give_up(&mut self, now: u64) -> Result<(), Barred> {
        self.change(|kept| {
            if !kept.here {
                return Err(Barred::NotHere);
            }
            let to = kept.others.keys().next().cloned().ok_or(Barred::Only)?;
            kept.leaving = None;
            kept.lose(to, ("", ""), now);
            Ok(())
        })
    }

    /// The new server said that it began.
    pub fn told(&mut self, id: &str) -> Result<(), Barred> {
        self.change(|kept| {
            let went = kept.went.as_mut().filter(|went| went.id == id);
            went.ok_or(Barred::NoMove)?.told = true;
            Ok(())
        })
    }

    /// Where the move `id` to the server `to` stands.
    pub fn stage(&self, to: &str, id: &str) -> Stage {
        let kept = &self.kept;
        let handed = kept.went.as_ref().filter(|went| went.id == id && went.to == to);
        if let Some(went) = handed {
            return Stage::HandedOver {
                digest: went.digest.clone(),
            };
        }
        let is_under_way = |leaving: &Leaving| leaving.id == id && leaving.to == to;
        if kept.leaving.as_ref().is_some_and(is_under_way) {
            Stage::UnderWay
        } else {
            Stage::Ended
        }
    }

    /// Waits for a move from the server `from`, which shows it `projects`. One that is known under `id` goes on; any
    /// other one is under the id `new` and has to bring everything. `is_used` says that the one here holds something.
    pub fn expect(
        &mut self,
        (from, projects): (&str, Vec<String>),
        (id, new): (Option<&str>, String),
        is_used: bool,
        now: u64,
    ) -> Result<(), Barred> {
        self.change(|kept| {
            if kept.leaving.is_some() || (kept.here && is_used) {
                return Err(Barred::Here);
            }
            // That one may have given its right up already.
            let whole = kept.arriving.as_ref().filter(|known| known.stage == Arrival::Whole);
            if whole.is_some_and(|known| Some(known.id.as_str()) != id) {
                return Err(Barred::Whole);
            }
            let known = kept.arriving.take();
            let known = known.filter(|known| Some(known.id.as_str()) == id && known.from == from);
            kept.arriving = Some(match known {
                Some(known) => Arriving {
                    projects,
                    since: now,
                    ..known
                },
                None => Arriving {
                    id: new,
                    from: from.to_owned(),
                    since: now,
                    projects,
                    stage: Arrival::Awaited,
                    load: None,
                },
            });
            Ok(())
        })
    }

    /// Takes what the server `from` announces for the move `id`, and the folder for it; whether another content than this
    /// came before, which is of no use then.
    pub fn arrives(&mut self, from: &str, id: &str, load: Load) -> Result<(String, bool), Barred> {
        self.change(|kept| {
            let arriving = kept.arriving.as_mut();
            let arriving = arriving.filter(|arriving| arriving.id == id && arriving.from == from);
            let arriving = arriving.ok_or(Barred::NoMove)?;
            let is_same = arriving.load.as_ref().is_some_and(|known| known.digest == load.digest);
            if !is_same || arriving.stage == Arrival::Awaited {
                arriving.stage = Arrival::Comes;
            }
            arriving.load = Some(load);
            Ok((folder_of(id), !is_same))
        })
    }

    /// The folder of what the server `from` brings by the move `id`, and what it announced.
    pub fn brings(&self, from: &str, id: &str) -> Option<(String, Load)> {
        let arriving = self.kept.arriving.as_ref()?;
        let load = arriving.load.clone()?;
        (arriving.id == id && arriving.from == from).then(|| (folder_of(id), load))
    }

    /// All that was announced for the move `id` is here and checked.
    pub fn is_whole(&mut self, id: &str) -> Result<(), Barred> {
        self.change(|kept| {
            let arriving = kept.arriving.as_mut().filter(|arriving| arriving.id == id);
            arriving.ok_or(Barred::NoMove)?.stage = Arrival::Whole;
            Ok(())
        })
    }

    /// Takes the right that the server `from` gave up by the move `id`, if just what it says is here; whether that is
    /// new, as it may say so more than once.
    pub fn begin(&mut self, from: &str, id: &str, digest: &str) -> Result<bool, Barred> {
        let is_known = |began: &Began| began.id == id && began.from == from;
        if self.kept.began.as_ref().is_some_and(is_known) {
            return Ok(false);
        }
        self.change(|kept| {
            let arriving = kept.arriving.take();
            let arriving = arriving.filter(|arriving| {
                let is_it = arriving.id == id && arriving.from == from && arriving.stage == Arrival::Whole;
                is_it && arriving.load.as_ref().is_some_and(|load| load.digest == digest)
            });
            let arriving = arriving.ok_or(Barred::NoMove)?;
            let load = arriving.load.ok_or(Barred::NoMove)?;
            kept.here = true;
            kept.number = load.number.max(kept.number + 1);
            kept.folder = folder_of(id);
            kept.others.remove(from);
            kept.went = None;
            kept.began = Some(Began {
                id: id.to_owned(),
                from: from.to_owned(),
                central: load.central,
                projects: arriving.projects,
            });
            Ok(())
        })?;
        Ok(true)
    }

    /// Drops what comes here by the move `id`; one that is whole only where `is_sure` that its old server still has its
    /// right.
    pub fn drop_arrival(&mut self, id: &str, is_sure: bool) -> Result<(), Barred> {
        self.change(|kept| {
            let arriving = kept.arriving.take().filter(|arriving| arriving.id == id);
            match arriving.ok_or(Barred::NoMove)?.stage {
                Arrival::Whole if !is_sure => Err(Barred::Whole),
                _ => Ok(()),
            }
        })
    }

    /// Begins a new, empty one under the id `id`, where neither this server nor a connected one has any.
    pub fn begin_anew(&mut self, id: &str) -> Result<(), Barred> {
        self.change(|kept| {
            if kept.here {
                return Err(Barred::Here);
            }
            if !kept.others.is_empty() {
                return Err(Barred::Claimed);
            }
            if kept.arriving.is_some() {
                return Err(Barred::Whole);
            }
            kept.here = true;
            kept.number += 1;
            kept.folder = folder_of(id);
            kept.went = None;
            kept.began = None;
            Ok(())
        })
    }

    /// The servers were disconnected, so what `server` claims counts no more and what it had not brought whole is
    /// dropped.
    pub fn part(&mut self, server: &str) -> Result<(), Barred> {
        self.change(|kept| {
            kept.others.remove(server);
            let is_part = |arriving: &Arriving| arriving.from == server && arriving.stage != Arrival::Whole;
            if kept.arriving.as_ref().is_some_and(is_part) {
                kept.arriving = None;
            }
            Ok(())
        })
    }

    /// Forgets the old copies: all of them, or those whose time is over at `now`, and a move nobody began.
    pub fn prune(&mut self, all: bool, now: u64) -> Result<(), Barred> {
        self.change(|kept| {
            kept.old.retain(|old| !all && old.since.saturating_add(OLD) > now);
            let is_late = |arriving: &Arriving| {
                arriving.stage == Arrival::Awaited && arriving.since.saturating_add(AWAITED) <= now
            };
            if kept.arriving.as_ref().is_some_and(is_late) {
                kept.arriving = None;
            }
            Ok(())
        })
    }
}

impl Kept {
    /// The right goes to the server `to` by the move `id` with the content `digest`.
    fn lose(&mut self, to: String, (id, digest): (&str, &str), now: u64) {
        self.here = false;
        self.began = None;
        self.old.push(Old {
            folder: self.folder.clone(),
            since: now,
        });
        self.went = Some(Went {
            id: id.to_owned(),
            to,
            digest: digest.to_owned(),
            at: now,
            told: id.is_empty(),
        });
    }
}

#[cfg(test)]
mod tests;
