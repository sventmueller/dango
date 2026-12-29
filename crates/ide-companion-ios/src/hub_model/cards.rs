//! A card of the conversation as the iPhone shows it: all the agent would get or send, and the buttons that decide on
//! exactly that. The server refuses a decision on a card that reads differently by then.

use ide_central::wire::{Call, Card, CardAsk, CardState, ProjectRef, Way};
use splat_i18n::{t, tf};

/// What the user can do with a card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Act {
    /// Nothing any more.
    Decided,
    /// Nothing here, as this version cannot show what the card would do.
    Elsewhere,
    /// To say which of these projects it is for, after which it reads anew.
    Choose(Vec<ProjectRef>),
    /// To have it done by a button of this name, or to drop it.
    Decide(&'static str),
}

/// The card of entry `id` at `revision`, which alone the server with the ids `server` knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CardView {
    pub(crate) server: String,
    pub(crate) id: u64,
    pub(crate) revision: u64,
    /// The name of an SF Symbol.
    pub(crate) symbol: &'static str,
    pub(crate) title: String,
    /// Where it goes and how, a line each.
    pub(crate) facts: Vec<String>,
    /// All that goes out, never shortened.
    pub(crate) text: String,
    /// Whose content goes along with it.
    pub(crate) marks: Vec<&'static str>,
    pub(crate) note: String,
    /// What became of it; none while it is open.
    pub(crate) state: Option<&'static str>,
    pub(crate) failed: bool,
    pub(crate) act: Act,
    /// The project, once it is known, and the agent of work that is still open, which the card is changed with.
    work: Option<(Option<String>, String)>,
}

impl CardView {
    pub(crate) fn of(server: &str, id: u64, card: &Card) -> CardView {
        let open = card.state == CardState::Open;
        let mut view = CardView {
            server: server.to_owned(),
            id,
            revision: card.revision,
            symbol: "questionmark.square.dashed",
            title: t("Karte").to_owned(),
            facts: Vec::new(),
            text: String::new(),
            marks: marks(card),
            note: card.note.clone(),
            state: state(card.state),
            failed: card.state == CardState::Failed,
            act: Act::Elsewhere,
            work: None,
        };
        match &card.ask {
            CardAsk::Work {
                project,
                fits,
                agent,
                agent_name,
                mode,
                title,
                way,
                text,
                ..
            } => {
                view.symbol = "sparkles";
                view.title = way_title(*way, title);
                view.facts = work_facts(project.as_ref(), agent_name, mode);
                view.text.clone_from(text);
                view.act = match (project, way) {
                    (None, _) => Act::Choose(fits.clone()),
                    (_, Way::Start) => Act::Decide(t("Agent starten")),
                    (_, Way::Send | Way::Resume) => Act::Decide(t("Anweisung senden")),
                    (_, Way::Unknown) => Act::Elsewhere,
                };
                let project = project.as_ref().map(|project| project.workspace.clone());
                view.work = open.then(|| (project, agent.clone()));
            }
            CardAsk::Search {
                connection,
                action,
                target,
                arguments,
                ..
            } => {
                view.symbol = "magnifyingglass";
                view.title = tf("Anfrage an {}", &[connection]);
                view.facts = vec![labelled(t("Aktion"), action), tf("Geht an {}", &[target])];
                view.text.clone_from(arguments);
                view.act = Act::Decide(t("Erlauben"));
            }
            CardAsk::Calendar { question, text, .. } => {
                view.symbol = "calendar";
                view.title.clone_from(question);
                view.text.clone_from(text);
                view.act = Act::Decide(t("Eintragen"));
            }
            CardAsk::Unknown => {}
        }
        if !open {
            view.act = if card.state == CardState::Unknown {
                Act::Elsewhere
            } else {
                Act::Decided
            };
        }
        view
    }

    /// The call that has the card done as it shows here, or drops it.
    pub(crate) fn decide(&self, go: bool) -> Call {
        Call::AnswerCard {
            card: self.id,
            revision: self.revision,
            go,
            spoken: false,
        }
    }

    pub(crate) fn can_change(&self) -> bool {
        matches!(self.work, Some((Some(_), _)))
    }

    /// The call that has the card say `text` instead.
    pub(crate) fn reword(&self, text: &str) -> Option<Call> {
        let (project, agent) = self.work.as_ref()?;
        Some(self.change(text, project.as_ref()?, agent))
    }

    /// The call that makes the card one for the workspace `project`.
    pub(crate) fn for_project(&self, project: &str) -> Option<Call> {
        let (_, agent) = self.work.as_ref()?;
        Some(self.change(&self.text, project, agent))
    }

    fn change(&self, text: &str, project: &str, agent: &str) -> Call {
        Call::ChangeCard {
            card: self.id,
            revision: self.revision,
            text: text.to_owned(),
            project: project.to_owned(),
            agent: agent.to_owned(),
        }
    }
}

/// A project as a button names it, by its folder too where there may be another of the name.
pub(crate) fn named(project: &ProjectRef) -> String {
    if project.path.is_empty() {
        project.name.clone()
    } else {
        format!("{} · {}", project.name, project.path)
    }
}

fn way_title(way: Way, thread: &str) -> String {
    match way {
        Way::Start => t("Neuer Thread").to_owned(),
        Way::Send => tf("An den laufenden Thread „{}“", &[thread]),
        Way::Resume => tf("Setzt den Thread „{}“ fort", &[thread]),
        Way::Unknown => t("Karte").to_owned(),
    }
}

fn work_facts(project: Option<&ProjectRef>, agent: &str, mode: &str) -> Vec<String> {
    let project = match project {
        Some(project) => labelled(t("Projekt"), &named(project)),
        None => t("Für welches Projekt?").to_owned(),
    };
    let mut facts = vec![project, labelled(t("Agent"), agent)];
    if !mode.is_empty() {
        facts.push(labelled(t("Modus"), mode));
    }
    facts
}

fn labelled(label: &str, value: &str) -> String {
    format!("{label}: {value}")
}

fn marks(card: &Card) -> Vec<&'static str> {
    let private = card
        .marks
        .private
        .then(|| t("Persönliches aus deinen Diensten geht mit"));
    let foreign = card
        .marks
        .foreign
        .then(|| t("Entstand mit Text, den Fremde schreiben können"));
    private.into_iter().chain(foreign).collect()
}

fn state(state: CardState) -> Option<&'static str> {
    match state {
        CardState::Open => None,
        CardState::Taken => Some(t("Unterwegs …")),
        CardState::Done => Some(t("Erledigt")),
        CardState::Failed => Some(t("Fehlgeschlagen")),
        CardState::Discarded => Some(t("Verworfen")),
        CardState::Unclear => Some(t("Unklar, ob es ausgeführt wurde")),
        CardState::Unknown => Some(t("Unbekannter Stand")),
    }
}
