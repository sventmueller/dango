//! The signed list of blocked recipes (docs/phase-42.md, E605). It can only block. A server that has had no fresh one
//! for a while pauses its connections step by step, until the user releases each by itself. Without an address nothing
//! of this is in force.

mod list;

use std::collections::BTreeMap;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use ide_core::{LockRepairing, atomic_write};
use ide_net::{Net, Request};
use serde::{Deserialize, Serialize};
use splat_i18n::{t, tf};

use crate::book::Connection;
use crate::wire::{Held, Hold, Kind, Listed};
pub use list::{BlockList, Blocked, NoList, PURPOSE, SIGNATURE_ENDING, read};

const FILE: &str = "blocked.json";

const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;
/// How many days without a fresh list pause what writes.
const WRITING_DAYS: u64 = 14;
/// How many days without one pause every connection that follows a recipe and every program.
const ALL_DAYS: u64 = 30;

const LONGEST_SIGNATURE: u64 = 1024;

/// Where the list is and who signs it.
pub(crate) struct Source {
    address: String,
    key: String,
}

impl Source {
    /// None without an `address`.
    pub(crate) fn new(address: &str, key: &str) -> Option<Source> {
        (!address.is_empty()).then(|| Source {
            address: address.to_owned(),
            key: key.to_owned(),
        })
    }
}

#[derive(Debug)]
pub(crate) enum NotReleased {
    /// For the reason the list gives.
    Blocked(String),
    Unkept(io::Error),
}

impl NotReleased {
    pub(crate) fn words(&self) -> String {
        match self {
            NotReleased::Blocked(why) => tf(
                "Dieser Konnektor ist gesperrt und lässt sich nicht freigeben: {}",
                &[why],
            ),
            NotReleased::Unkept(error) => error.to_string(),
        }
    }
}

/// In seconds since 1970.
pub(crate) type Clock = Box<dyn Fn() -> u64 + Send + Sync>;

/// How far a missing list, or the user's release, reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Stage {
    Writing,
    All,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Kept {
    /// When a fresh list came last, or a server first looked for one.
    fresh: u64,
    /// The list as it was signed; empty before the first.
    #[serde(default)]
    text: String,
    #[serde(default)]
    signature: String,
    /// The connections the user released, by id; until the next fresh list.
    #[serde(default)]
    released: BTreeMap<String, Stage>,
}

#[derive(Default)]
struct State {
    kept: Kept,
    list: Option<BlockList>,
    /// When it was last asked for.
    tried: Option<u64>,
}

pub(crate) struct Blocks {
    source: Option<Source>,
    clock: Clock,
    file: PathBuf,
    state: Mutex<State>,
}

impl Blocks {
    /// Those of this build, kept in `folder`.
    pub(crate) fn of_app(folder: &Path) -> Blocks {
        let source = Source::new(ide_product::BLOCKED_CONNECTORS, ide_product::UPDATE_PUBLIC_KEY);
        Blocks::open(folder, source, Box::new(|| ide_core::clock::now_ms() / 1000))
    }

    pub(crate) fn open(folder: &Path, source: Option<Source>, clock: Clock) -> Blocks {
        let file = folder.join(FILE);
        let mut state = State::default();
        if let Some(source) = &source {
            let kept = atomic_write::read_json::<Kept>(&file).map_err(NoList::Unreadable);
            match kept.and_then(|kept| opened(kept, source, clock())) {
                Ok(opened) => state = opened,
                // It then counts as never fresh, so everything pauses until a list comes.
                Err(why) => ide_core::diag::report("reading the kept block list", why),
            }
            // The days count from here on, also over a restart.
            write(&file, &state.kept);
        }
        Blocks {
            source,
            clock,
            file,
            state: Mutex::new(state),
        }
    }

    pub(crate) fn is_in_force(&self) -> bool {
        self.source.is_some()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock_repairing("the block list", |_| {})
    }

    pub(crate) fn hold(&self, connection: &Connection) -> Option<Hold> {
        self.hold_in(&self.state(), connection)
    }

    fn hold_in(&self, state: &State, connection: &Connection) -> Option<Hold> {
        self.source.as_ref()?;
        if let Some(why) = state.list.as_ref().and_then(|list| list.blocks(connection)) {
            return Some(Hold {
                kind: Held::Blocked,
                why: why.to_owned(),
                since: None,
            });
        }
        let stage = stage(state.kept.fresh, (self.clock)(), connection)?;
        let is_released = (state.kept.released.get(&connection.id)).is_some_and(|released| *released >= stage);
        let kind = match stage {
            _ if is_released => Held::Released,
            Stage::Writing => Held::Writing,
            Stage::All => Held::All,
        };
        Some(Hold {
            kind,
            why: String::new(),
            since: Some(state.kept.fresh),
        })
    }

    /// Whether `connection` may be used, for something that `writes` or for reading alone.
    pub(crate) fn check(&self, connection: &Connection, writes: bool) -> Result<(), Hold> {
        match self.hold(connection) {
            Some(hold) if hold.stops(writes) => Err(hold),
            _ => Ok(()),
        }
    }

    /// Refuses to connect what is blocked. What merely pauses may be connected, as the user has to release it after.
    pub(crate) fn may_connect(&self, connection: &Connection) -> Result<(), Hold> {
        let blocked = self.hold(connection).filter(|hold| hold.kind == Held::Blocked);
        blocked.map_or(Ok(()), Err)
    }

    pub(crate) fn listed(&self, connection: &Connection) -> Listed {
        Listed {
            hold: self.hold(connection),
            ..connection.listed()
        }
    }

    /// Lets `connection` go on without a fresh list, as far as it pauses now.
    pub(crate) fn release(&self, connection: &Connection) -> Result<(), NotReleased> {
        let mut state = self.state();
        let stage = match self.hold_in(&state, connection) {
            Some(hold) if hold.kind == Held::Blocked => {
                return Err(NotReleased::Blocked(hold.why));
            }
            Some(hold) if hold.kind == Held::Writing => Stage::Writing,
            Some(hold) if hold.kind == Held::All => Stage::All,
            _ => return Ok(()),
        };
        let mut kept = state.kept.clone();
        kept.released.insert(connection.id.clone(), stage);
        atomic_write::write_json(&self.file, &kept).map_err(NotReleased::Unkept)?;
        state.kept = kept;
        Ok(())
    }

    /// Asks for the list where that is due; whether a fresh one came.
    pub(crate) fn load(&self, dial: impl FnOnce() -> Arc<dyn Net>) -> Result<bool, NoList> {
        let Some(source) = &self.source else { return Ok(false) };
        let now = (self.clock)();
        {
            let mut state = self.state();
            if !is_due(&state, now) {
                return Ok(false);
            }
            state.tried = Some(now);
            // A clock that ran ahead would keep an old list fresh for as long.
            state.kept.fresh = state.kept.fresh.min(now);
        }
        let net = dial();
        let text = fetch(&*net, &source.address, ide_product::LONGEST_BLOCK_LIST)?;
        let signature = fetch(
            &*net,
            &format!("{}{SIGNATURE_ENDING}", source.address),
            LONGEST_SIGNATURE,
        )?;
        self.take(source, text, &signature, now).map(|()| true)
    }

    fn take(&self, source: &Source, text: Vec<u8>, signature: &[u8], now: u64) -> Result<(), NoList> {
        let signature = std::str::from_utf8(signature).map_err(|_| NoList::Signature)?;
        let list = read(&text, signature, &source.key)?;
        let text = String::from_utf8(text)
            .map_err(|error| NoList::Unreadable(io::Error::new(io::ErrorKind::InvalidData, error)))?;
        let mut state = self.state();
        if let Some(kept) = &state.list {
            if list.number < kept.number {
                return Err(NoList::Older {
                    number: list.number,
                    than: kept.number,
                });
            }
            if list.number == kept.number && text != state.kept.text {
                return Err(NoList::Twice(list.number));
            }
        }
        state.kept = Kept {
            fresh: now,
            text,
            signature: signature.to_owned(),
            released: BTreeMap::new(),
        };
        state.list = Some(list);
        // It is in force even where the disk refuses it.
        write(&self.file, &state.kept);
        Ok(())
    }
}

/// What was `kept`, whose list is checked again, as other programs can write the file.
fn opened(kept: Option<Kept>, source: &Source, now: u64) -> Result<State, NoList> {
    let kept = kept.unwrap_or_else(|| Kept {
        fresh: now,
        ..Kept::default()
    });
    let list = if kept.text.is_empty() {
        None
    } else {
        Some(read(kept.text.as_bytes(), &kept.signature, &source.key)?)
    };
    Ok(State {
        kept,
        list,
        tried: None,
    })
}

fn write(file: &Path, kept: &Kept) {
    if let Err(error) = atomic_write::write_json(file, kept) {
        ide_core::diag::report("keeping the block list", error);
    }
}

fn stage(fresh: u64, now: u64, connection: &Connection) -> Option<Stage> {
    let missing = now.saturating_sub(fresh);
    let pauses_wholly = connection.recipe.is_some() || connection.kind == Kind::Program;
    if missing >= ALL_DAYS * DAY && pauses_wholly {
        Some(Stage::All)
    } else if missing >= WRITING_DAYS * DAY {
        Some(Stage::Writing)
    } else {
        None
    }
}

/// Daily, and after a failure every hour. A clock that was turned back makes it due.
fn is_due(state: &State, now: u64) -> bool {
    let passed = |since: u64, span: u64| now.checked_sub(since).is_none_or(|passed| passed >= span);
    let is_old = state.list.is_none() || passed(state.kept.fresh, DAY);
    is_old && state.tried.is_none_or(|tried| passed(tried, HOUR))
}

fn fetch(net: &dyn Net, url: &str, limit: u64) -> Result<Vec<u8>, NoList> {
    let request = Request {
        method: "GET",
        url,
        headers: &[],
        body: &[],
    };
    let reply = net.once(&request).map_err(NoList::Unreachable)?;
    if reply.status != 200 {
        return Err(NoList::Status(reply.status));
    }
    let mut body = Vec::new();
    let read = reply.body.take(limit + 1).read_to_end(&mut body);
    read.map_err(NoList::Unreachable)?;
    if body.len() as u64 > limit {
        return Err(NoList::TooLong(limit));
    }
    Ok(body)
}

impl Hold {
    fn stops(&self, writes: bool) -> bool {
        match self.kind {
            Held::Released => false,
            Held::Writing => writes,
            Held::Blocked | Held::All | Held::Unknown => true,
        }
    }

    /// What the user reads at the connection.
    pub fn words(&self) -> String {
        match self.kind {
            Held::Blocked => tf("Dieser Konnektor ist gesperrt: {}", &[&self.why]),
            Held::Writing => tf(
                "Die Sperrliste war seit mindestens {} Tagen nicht abrufbar. Schreibende Aktionen pausieren, bis sie wieder geladen ist oder du diese Verbindung freigibst.",
                &[&WRITING_DAYS.to_string()],
            ),
            Held::All => tf(
                "Die Sperrliste war seit mindestens {} Tagen nicht abrufbar. Diese Verbindung pausiert, bis sie wieder geladen ist oder du die Verbindung freigibst.",
                &[&ALL_DAYS.to_string()],
            ),
            Held::Released => tf(
                "Die Sperrliste war seit mindestens {} Tagen nicht abrufbar. Du hast diese Verbindung trotzdem freigegeben.",
                &[&WRITING_DAYS.to_string()],
            ),
            Held::Unknown => t("Diese Verbindung pausiert.").to_owned(),
        }
    }

    /// Why nothing came of a use, in English as the agent reads it.
    pub(crate) fn told(&self) -> String {
        let released = "until the list is there again or the user releases this connection in the settings under \
                        Connectors";
        match self.kind {
            Held::Blocked => format!(
                "This connector is blocked, so nothing was sent: {}. The user cannot lift this; do not try it again.",
                self.why.trim_end_matches('.')
            ),
            Held::Writing => format!(
                "The list of blocked connectors could not be loaded for at least {WRITING_DAYS} days, so nothing was \
                 sent: actions that write pause {released}. Reading still works."
            ),
            Held::All => format!(
                "The list of blocked connectors could not be loaded for at least {ALL_DAYS} days, so nothing was \
                 sent: this connection pauses {released}."
            ),
            Held::Released | Held::Unknown => "This connection pauses, so nothing was sent.".to_owned(),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
