//! The central workspace of a paired Mac as the iPhone holds it (docs/phase-43.md, E632), without UIKit: which server's
//! it shows, what the last look brought and whether that still counts. `kept` is what stays over a relaunch, `rows`
//! what the screen lists, `cards` what a card offers and `place` where an entry leads. `pages` names the pages beside the
//! conversation, whose content `drafts`, `plans` and `settings` hold.

pub(crate) mod cards;
pub(crate) mod demo;
#[cfg_attr(
    not(target_os = "ios"),
    expect(dead_code, reason = "the pages that use it build for iOS only")
)]
pub(crate) mod drafts;
pub(crate) mod kept;
pub(crate) mod pages;
pub(crate) mod place;
#[cfg_attr(
    not(target_os = "ios"),
    expect(dead_code, reason = "the pages that use it build for iOS only")
)]
pub(crate) mod plans;
pub(crate) mod rows;
#[cfg(target_os = "ios")]
pub(crate) mod run;
pub(crate) mod runs;
#[cfg_attr(
    not(target_os = "ios"),
    expect(dead_code, reason = "the pages that use it build for iOS only")
)]
pub(crate) mod settings;
#[cfg_attr(
    not(target_os = "ios"),
    expect(dead_code, reason = "the pages that use it build for iOS only")
)]
pub(crate) mod uploads;

use ide_central::wire::{CentralOverview, Entries, Talk};
use splat_i18n::t;

use self::kept::Held;

/// What a paired server said of its central workspace.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Answer {
    /// It did not answer, for this reason in the user's words.
    Silent(String),
    /// It has none for this iPhone, as one older than that.
    Lacks,
    /// The user switched it off.
    Off,
    /// The user has not chosen yet who answers there.
    Unset,
    On {
        /// None where it was not asked for.
        overview: Option<Box<CentralOverview>>,
        talk: Talk,
    },
}

/// The answer of the server with the ids `prefix`, which the user knows by `name`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Heard {
    pub(crate) prefix: String,
    pub(crate) name: String,
    pub(crate) answer: Answer,
}

/// Whether there is a central workspace to show, and what is missing where there is none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Standing {
    /// No server was asked yet.
    #[default]
    Unknown,
    /// This iPhone reaches no server directly.
    Unpaired,
    Silent(String),
    Lacks,
    Off,
    Unset,
    Ready,
}

impl Standing {
    /// How the settings say it, and below that what the user can do.
    pub(crate) fn words(&self) -> (&'static str, String) {
        let (value, line) = match self {
            Standing::Unknown => (t("Wird geprüft …"), t("Die Zentrale läuft auf deinem Mac.")),
            Standing::Unpaired => (
                t("Nicht gekoppelt"),
                t(
                    "Die Zentrale kommt nur über die direkte Verbindung aufs iPhone, nie über iCloud. Kopple deinen Mac unter „Server direkt“.",
                ),
            ),
            Standing::Silent(why) => return (t("Nicht erreichbar"), why.clone()),
            Standing::Lacks => (
                t("Nicht verfügbar"),
                t("Dieser Server ist zu alt für die Zentrale. Aktualisiere ihn."),
            ),
            Standing::Off => (t("Aus"), t("Schalte die Zentrale am Mac in den Einstellungen ein.")),
            Standing::Unset => (
                t("Nicht eingerichtet"),
                t("Wähle am Mac in den Einstellungen der Zentrale, welcher Agent antwortet."),
            ),
            Standing::Ready => (t("Ein"), t("Die Zentrale ist die Startseite der App.")),
        };
        (value, line.to_owned())
    }

    /// How much `answer` tells the user of several servers, the most first.
    fn of(answer: &Answer) -> (u8, Standing) {
        match answer {
            Answer::On { .. } => (0, Standing::Ready),
            Answer::Unset => (1, Standing::Unset),
            Answer::Off => (2, Standing::Off),
            Answer::Silent(why) => (3, Standing::Silent(why.clone())),
            Answer::Lacks => (4, Standing::Lacks),
        }
    }
}

/// The central workspace the app shows.
#[derive(Debug, Default)]
pub(crate) struct Hub {
    held: Option<Held>,
    /// The servers that have one, by prefix and name.
    servers: Vec<(String, String)>,
    /// The server the user wants to see, until it answered.
    wanted: Option<String>,
    /// Counts the changes of server by the user, so what was asked before one does not count after it.
    turn: u64,
    standing: Standing,
    /// Why the server says nothing now; none once it answered in this run.
    silent: Option<String>,
    /// The server answered the last look, so what shows is what it has.
    current: bool,
}

impl Hub {
    /// The hub as an earlier run `kept` it, until its server answers.
    pub(crate) fn from_kept(kept: Option<Held>) -> Hub {
        let standing = if kept.is_some() {
            Standing::Ready
        } else {
            Standing::Unknown
        };
        Hub {
            held: kept,
            standing,
            ..Hub::default()
        }
    }

    pub(crate) fn held(&self) -> Option<&Held> {
        self.held.as_ref()
    }

    pub(crate) fn standing(&self) -> &Standing {
        &self.standing
    }

    pub(crate) fn servers(&self) -> &[(String, String)] {
        &self.servers
    }

    /// Whether what shows is what the server has, so the user may decide on it.
    pub(crate) fn is_current(&self) -> bool {
        self.current && self.held.is_some()
    }

    /// Whether the hub of the server `prefix` shows.
    pub(crate) fn shows(&self, prefix: &str) -> bool {
        self.held.as_ref().is_some_and(|held| held.prefix == prefix)
    }

    /// What a look notes as it begins, for [`Self::hear`].
    pub(crate) fn turn(&self) -> u64 {
        self.turn
    }

    pub(crate) fn silent(&self) -> Option<&str> {
        self.silent.as_deref()
    }

    /// How many entries wait for the user; none while that may be wrong by now.
    pub(crate) fn waiting(&self) -> Option<usize> {
        let held = self.held.as_ref().filter(|_| self.current)?;
        Some(held.overview.waiting.len()).filter(|waiting| *waiting > 0)
    }

    /// Takes in as [`Self::take`] does what a look that began at `turn` brought, unless the user changed the server since.
    pub(crate) fn hear(&mut self, turn: u64, heard: Vec<Heard>, all: bool, since: Option<u64>, now: f64) {
        if turn == self.turn {
            self.take(heard, all, since, now);
        }
    }

    /// Takes in what the servers said: all the paired ones, or only that of the hub shown. The look asked for what
    /// came past the revision `since`; `now` is in milliseconds since 1970.
    pub(crate) fn take(&mut self, heard: Vec<Heard>, all: bool, since: Option<u64>, now: f64) {
        if all {
            self.note_servers(&heard);
            let gone = |held: &Held| !heard.iter().any(|heard| heard.prefix == held.prefix);
            if self.held.as_ref().is_some_and(gone) {
                self.drop_held();
            }
            let best = heard
                .iter()
                .map(|heard| Standing::of(&heard.answer))
                .min_by_key(|(rank, _)| *rank);
            self.standing = best.map_or(Standing::Unpaired, |(_, standing)| standing);
        }
        let shown = self.held.as_ref().map(|held| held.prefix.clone());
        let mut others = Vec::new();
        for heard in heard {
            if Some(&heard.prefix) == shown.as_ref() {
                self.answered(heard, since, now);
            } else {
                others.push(heard);
            }
        }
        self.adopt(others, all, now);
        if self.held.is_some() {
            self.standing = Standing::Ready;
        }
    }

    /// No server could be asked, for the reason `why`.
    pub(crate) fn silence(&mut self, why: String) {
        self.current = false;
        if self.held.is_some() {
            self.silent = Some(why);
        } else {
            self.standing = Standing::Silent(why);
        }
    }

    fn note_servers(&mut self, heard: &[Heard]) {
        let known = std::mem::take(&mut self.servers);
        let has = |heard: &&Heard| match heard.answer {
            Answer::On { .. } => true,
            Answer::Silent(_) => known.iter().any(|(prefix, _)| *prefix == heard.prefix),
            Answer::Lacks | Answer::Off | Answer::Unset => false,
        };
        let named = heard
            .iter()
            .filter(has)
            .map(|heard| (heard.prefix.clone(), heard.name.clone()));
        self.servers = named.collect();
    }

    /// Takes in what the server of the hub shown said.
    fn answered(&mut self, heard: Heard, since: Option<u64>, now: f64) {
        match heard.answer {
            Answer::Silent(why) => {
                self.silent = Some(why);
                self.current = false;
            }
            Answer::Lacks | Answer::Off | Answer::Unset => {
                self.standing = Standing::of(&heard.answer).1;
                self.drop_held();
            }
            Answer::On { overview, talk } => {
                let Some(held) = &mut self.held else { return };
                held.name = heard.name;
                if let Some(overview) = overview {
                    held.overview = *overview;
                }
                // What the user did meanwhile brought a later state than this look saw.
                let outdated = Some(held.revision) != since && talk.revision < held.revision;
                if !outdated {
                    held.take(talk);
                }
                held.read = now;
                self.silent = None;
                self.current = true;
            }
        }
    }

    /// Shows the hub of the server the user wants once it answered, and any other of `heard` only while none shows;
    /// `all` says that every paired server was asked, so one missing there is no longer paired.
    fn adopt(&mut self, heard: Vec<Heard>, all: bool, now: f64) {
        let wish = (heard.iter())
            .find(|heard| Some(&heard.prefix) == self.wanted.as_ref())
            .map(|heard| &heard.answer);
        let in_vain = match wish {
            Some(Answer::Lacks | Answer::Off | Answer::Unset) => true,
            Some(Answer::Silent(_) | Answer::On { .. }) => false,
            None => all,
        };
        if in_vain {
            self.wanted = None;
        }
        let mut found: Vec<Held> = (heard.into_iter())
            .filter_map(|heard| match heard.answer {
                Answer::On {
                    overview: Some(overview),
                    talk,
                } if talk.whole => Some(Held::new((heard.prefix, heard.name), *overview, talk, now)),
                _ => None,
            })
            .collect();
        let wanted = (found.iter()).position(|held| Some(&held.prefix) == self.wanted.as_ref());
        let at = match wanted {
            Some(at) => {
                self.wanted = None;
                at
            }
            None if self.held.is_none() && !found.is_empty() => 0,
            None => return,
        };
        self.held = Some(found.swap_remove(at));
        self.silent = None;
        self.current = true;
    }

    fn drop_held(&mut self) {
        self.held = None;
        self.silent = None;
        self.current = false;
    }

    /// Takes in the conversation as the server of `prefix` answered a change of it with.
    pub(crate) fn changed(&mut self, prefix: &str, talk: Talk) {
        if let Some(held) = self.held.as_mut().filter(|held| held.prefix == prefix)
            && talk.revision >= held.revision
        {
            held.take(talk);
        }
    }

    /// Puts what the server of `prefix` has from before the entry `before` in front.
    pub(crate) fn earlier(&mut self, prefix: &str, before: u64, found: Entries) {
        if let Some(held) = self.held.as_mut().filter(|held| held.prefix == prefix) {
            held.put_before(before, found);
        }
    }

    /// Shows the hub of the server `prefix` from the next look on.
    pub(crate) fn choose(&mut self, prefix: &str) {
        if self.shows(prefix) {
            return self.stay();
        }
        self.wanted = Some(prefix.to_owned());
        self.turn += 1;
        self.drop_held();
    }

    /// The user turns to the hub shown, so that of a server they wanted before no longer takes its place.
    pub(crate) fn stay(&mut self) {
        if self.held.is_some() {
            self.wanted = None;
        }
    }

    /// This iPhone is no longer paired with the server `prefix`.
    pub(crate) fn forget(&mut self, prefix: &str) {
        self.turn += 1;
        self.servers.retain(|(known, _)| known != prefix);
        if self.wanted.as_deref() == Some(prefix) {
            self.wanted = None;
        }
        if self.shows(prefix) {
            self.drop_held();
            self.standing = Standing::Unknown;
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
