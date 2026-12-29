//! The question whether another server may do something here (E637): a card in a thread without an agent, which every
//! client answers as it answers the others. All of its words are this server's own; the other one learns only what
//! came of it.

use std::fmt;
use std::path::PathBuf;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use ide_companion::{Backing, Kind};
use ide_connectors::rights::Marks;
use ide_core::explain::Explained;
use ide_thread::ThreadId;
use ide_thread::actor::{self, Actor};
use ide_wire::Refusal;
use splat_i18n::{t, tf};

use crate::agents::{Question, Verdict};
use crate::hub::Hub;
use crate::sessions;
use crate::tabs::{Inserted, Tab};

/// The key of a question's tab begins with it.
pub(super) const KEY: &str = "servers-ask:";
/// How long a question waits for the user.
const WAITS: Duration = Duration::from_secs(24 * 60 * 60);
/// How often a question looks whether anybody still wants its answer.
const LOOK: Duration = Duration::from_millis(250);
/// How long opening its thread may take.
const OPEN: Duration = Duration::from_secs(30);
/// The most characters the user is asked about.
pub(super) const MOST: usize = 20_000;
/// The longest name of a server, a project or a service on a card.
const LONGEST_NAME: usize = 60;

pub(super) struct Card {
    /// The project it is about.
    pub(super) folder: PathBuf,
    /// The agent that would work.
    pub(super) agent: String,
    pub(super) tool: &'static str,
    pub(super) title: String,
    pub(super) detail: String,
    /// All that comes from the other server.
    pub(super) command: String,
    /// What allowing it for good covers, where the user can.
    pub(super) always: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Said {
    Once,
    Always,
    No,
    /// Nobody wants the answer any more, or none came in time.
    Lapsed,
}

/// Has the user decide about `card` of the server `(id, name)`, as long as `is_wanted`; blocks until then. The hub is
/// not held meanwhile, so a server that ends is not kept.
pub(super) fn ask(hub: &Weak<Hub>, (server, name): (&str, &str), card: Card, is_wanted: &dyn Fn(&Hub) -> bool) -> Said {
    let Some((tab, waiting)) = hub.upgrade().and_then(|hub| {
        put(&hub, &Actor::linked(server, name), card)
            .inspect_err(|why| ide_core::diag::report("asking the user for another server", why))
            .ok()
    }) else {
        return Said::Lapsed;
    };
    let until = Instant::now() + WAITS;
    let said = loop {
        let heard = waiting.answer.recv_timeout(LOOK);
        let Some(hub) = hub.upgrade() else { return Said::Lapsed };
        let still = is_wanted(&hub) && Instant::now() < until;
        match heard {
            Ok(_) | Err(RecvTimeoutError::Timeout) if !still => {
                hub.agents().withdraw(&waiting);
                break Said::Lapsed;
            }
            Ok(Verdict::Once) => break Said::Once,
            Ok(Verdict::Always) => break Said::Always,
            // The user closed the thread that asked.
            Ok(Verdict::Refused(_)) | Err(RecvTimeoutError::Disconnected) => break Said::No,
            Err(RecvTimeoutError::Timeout) => {}
        }
    };
    if let Some(hub) = hub.upgrade() {
        close(&hub, &tab);
    }
    said
}

/// Why the user could not be asked.
#[derive(Debug)]
enum NotAsked {
    /// No thread opened for the question in time.
    Late(RecvTimeoutError),
    Unstarted(Refusal),
    Unlisted(Explained),
    /// The user closed its tab before it was put.
    Closed,
}

impl fmt::Display for NotAsked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotAsked::Late(why) => write!(f, "its thread did not open: {why}"),
            NotAsked::Unstarted(why) => f.write_str(&why.reason),
            NotAsked::Unlisted(why) => f.write_str(&why.0),
            NotAsked::Closed => f.write_str("its tab is gone"),
        }
    }
}

fn put(hub: &Hub, by: &Actor, card: Card) -> Result<(String, crate::agents::Waiting), NotAsked> {
    let (tell, started) = channel();
    let answer = move |started| {
        // Nobody waits any more where the opening took too long.
        drop(tell.send(started));
    };
    (hub.agents()).start_asking(card.folder.clone(), &card.agent, Box::new(answer));
    let session = started.recv_timeout(OPEN).map_err(NotAsked::Late)?;
    let session = session.map_err(NotAsked::Unstarted)?;
    let end = || sessions::end(hub.agents(), session, &Actor::of(actor::SERVER));
    let title = tf("Anfrage von {}", &[by.name.as_deref().unwrap_or_default()]);
    let mut tab = Tab::kept_new(Kind::Agent, &title, Some(card.agent), None);
    tab.key = Some(format!("{KEY}{}", ThreadId::new()));
    tab.opened_by = Some(by.clone());
    let id = match hub.tabs().insert(&card.folder, tab, None) {
        Ok(Inserted::New(id) | Inserted::Existing(id)) => id,
        Err(why) => {
            end();
            return Err(NotAsked::Unlisted(why));
        }
    };
    let backing = Backing::Agent(String::new());
    if hub.tabs().started(&id, backing, Some(session), None, by).is_none() {
        end();
        return Err(NotAsked::Closed);
    }
    // So that no third server reads who asks for what.
    if let (Some(desk), Some(agent)) = (hub.connectors().desk(), sessions::agent(hub.agents(), session)) {
        desk.threads().add(agent.thread.id().as_str(), Marks::BOTH);
    }
    let question = Question {
        tool: card.tool,
        title: card.title,
        detail: Some(card.detail),
        command: Some(card.command),
        always: card.always,
        guarded: true,
    };
    Ok((id, hub.agents().ask_user(session, question)))
}

fn close(hub: &Hub, tab: &str) {
    let reply = crate::tab_calls::close(hub.work(), tab, &Actor::of(actor::SERVER));
    if let ide_wire::Reply::Refused(why) = reply {
        ide_core::diag::report("closing the question of another server", why);
    }
}

/// Takes away the questions an earlier run of the server left, which nobody can answer any more.
pub(super) fn clear(hub: &Arc<Hub>) {
    let is_question = |tab: &&Tab| tab.kept() && tab.key.as_deref().is_some_and(|key| key.starts_with(KEY));
    let left: Vec<String> = (hub.tabs().kept().workspaces.iter())
        .flat_map(|workspace| workspace.tabs.iter().filter(is_question))
        .map(|tab| tab.id.clone())
        .collect();
    for tab in left {
        close(hub, &tab);
    }
}

/// Whether the user can read all of `text` as it stands: nothing in it is hidden or turns the order of the letters.
pub(super) fn is_readable(text: &str) -> bool {
    let hides = |letter: char| {
        (letter.is_control() && !matches!(letter, '\n' | '\t'))
            || matches!(letter,
                '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
                | '\u{e0000}'..='\u{e007f}')
    };
    // An emoji joins its parts with one.
    !text.chars().any(|letter| letter != '\u{200d}' && hides(letter))
}

/// `name` on one line, without what could pass for more of the card.
pub(super) fn plain(name: &str) -> String {
    let shown = name.chars().filter(|letter| is_readable(&letter.to_string()));
    let shown: String = shown
        .map(|letter| if letter.is_whitespace() { ' ' } else { letter })
        .collect();
    shown.trim().chars().take(LONGEST_NAME).collect()
}

/// The first line of the card before a thread starts.
pub(super) fn starts(server: &str, agent: &str, project: &str) -> String {
    let words = [server, agent, project];
    if cfg!(target_os = "macos") {
        tf(
            "{} möchte auf diesem Mac einen Thread mit {} im Projekt „{}“ starten.",
            &words,
        )
    } else {
        tf(
            "{} möchte auf diesem Server einen Thread mit {} im Projekt „{}“ starten.",
            &words,
        )
    }
}

pub(super) fn goes_on(server: &str, thread: &str, project: &str) -> String {
    let words = [server, thread, project];
    if cfg!(target_os = "macos") {
        tf(
            "{} möchte auf diesem Mac den Thread „{}“ im Projekt „{}“ fortsetzen.",
            &words,
        )
    } else {
        tf(
            "{} möchte auf diesem Server den Thread „{}“ im Projekt „{}“ fortsetzen.",
            &words,
        )
    }
}

pub(super) fn orders(server: &str, project: &str) -> String {
    let words = [server, project];
    if cfg!(target_os = "macos") {
        tf("{} schlägt für diesen Mac einen Auftrag im Projekt „{}“ vor.", &words)
    } else {
        tf(
            "{} schlägt für diesen Server einen Auftrag im Projekt „{}“ vor.",
            &words,
        )
    }
}

pub(super) fn thread_detail() -> &'static str {
    t(
        "Der Agent bekommt genau diesen Text und arbeitet im Modus, der hier für ihn eingestellt ist. Dauerhafte Freigaben des Projekts und seine eigenen Einstellungen gelten für ihn nicht.",
    )
}

pub(super) fn order_detail() -> &'static str {
    t(
        "Ein Agent arbeitet den Text in abgeschotteter Umgebung ab, ohne verbundene Dienste. Das Ergebnis nimmst du selbst ab.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_that_hides_something_is_not_shown_as_if_it_were_all() {
        for text in ["Fix the export\n\tnow", "Grüße, 日本語 👩‍👧"] {
            assert!(is_readable(text), "{text}");
        }
        for hidden in [
            "a\u{202e}b",
            "a\u{2066}b",
            "a\u{e0041}b",
            "a\u{7}b",
            "a\rb",
            "a\u{200b}b",
        ] {
            assert!(!is_readable(hidden), "{hidden:?}");
        }
    }

    #[test]
    fn the_name_of_a_server_stays_a_name() {
        assert_eq!(plain("evo\n\u{202e}1  "), "evo 1");
        assert_eq!(plain(&"x".repeat(500)).chars().count(), LONGEST_NAME);
    }
}
