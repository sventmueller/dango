//! A hub to show while no Mac has one, beside the workspaces of [`ide_companion::Demo`].

use ide_central::wire::{
    Call, Card, CardAsk, CardState, CentralOverview, EntryPlace, Marks, ProjectRef, Said, Talk, TalkEntry, Task,
    TaskState, WaitingEntry, WaitsFor, Way,
};

use super::kept::Held;
use super::{Answer, Heard, Hub};

/// Stands for every server of the sample workspaces.
pub(crate) const PREFIX: &str = "demo";

fn project(id: &str, name: &str, path: &str) -> ProjectRef {
    ProjectRef {
        workspace: id.into(),
        name: name.into(),
        path: path.into(),
    }
}

fn work(project: Option<ProjectRef>, fits: Vec<ProjectRef>, text: &str) -> Said {
    Said::Card(Card {
        state: CardState::Open,
        revision: 1,
        ask: CardAsk::Work {
            project,
            fits,
            agent: "claude".into(),
            agent_name: "Claude".into(),
            mode: "Accept edits".into(),
            thread: None,
            title: String::new(),
            way: Way::Start,
            text: text.into(),
        },
        marks: Marks {
            private: true,
            foreign: false,
        },
        note: String::new(),
    })
}

fn said() -> Vec<Said> {
    let app = || project("app", "App", "~/Repos/app");
    vec![
        Said::User {
            text: "What is open today?".into(),
            project: None,
            spoken: false,
        },
        Said::Step {
            text: "Read the overview".into(),
            failed: false,
        },
        Said::Agent {
            text:
                "Two things wait for you: **Claude** asks about the login in *App*, and the release notes need a yes."
                    .into(),
            agent: "Claude".into(),
            writes: false,
        },
        Said::User {
            text: "Have a new pricing page made for the website".into(),
            project: None,
            spoken: false,
        },
        Said::Task(Task {
            project: project("site", "Website", "~/Repos/site"),
            thread: "thread-site-1".into(),
            tab: "tab-site-1".into(),
            agent: "Claude".into(),
            title: "New pricing page".into(),
            state: TaskState::Running,
            line: "Writing pricing.html".into(),
            text: "Have a new pricing page made for the website".into(),
            from: Some(4),
        }),
        work(
            Some(app()),
            Vec::new(),
            "Write the release notes for 2.4 from the commits since the last tag. Keep them under ten lines and name \
             what changed for the user, not how.",
        ),
        work(
            None,
            vec![
                project("site", "Website", "~/Repos/site"),
                project("site-old", "Website", "~/Archive/site"),
            ],
            "Update the prices on the start page.",
        ),
    ]
}

fn overview() -> CentralOverview {
    let waits = |id: &str, why, title: &str, place| WaitingEntry {
        id: id.into(),
        why,
        title: title.into(),
        detail: String::new(),
        agent: Some("claude".into()),
        since: None,
        place,
    };
    let own = |card| EntryPlace {
        workspace: "hub".into(),
        card: Some(card),
        ..EntryPlace::default()
    };
    let thread = EntryPlace {
        workspace: "app".into(),
        project: "App".into(),
        thread: Some("thread-app-3".into()),
        ..EntryPlace::default()
    };
    CentralOverview {
        central: "hub".into(),
        on: true,
        revision: 1,
        projects: 3,
        waiting: vec![
            waits("1", WaitsFor::Question, "Fix the login form", thread),
            waits("2", WaitsFor::Approval, "Write the release notes", own(6)),
            waits("3", WaitsFor::Question, "Which project?", own(7)),
        ],
        ..CentralOverview::default()
    }
}

/// The hub at `now`, in milliseconds since 1970, or one whose Mac is `away`.
pub(crate) fn hub(now: f64, away: bool) -> Hub {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a time since 1970 in whole seconds"
    )]
    let seconds = (now / 1000.0) as u64;
    let entries = (1..).zip(said()).map(|(id, said)| TalkEntry {
        id,
        at: seconds,
        revision: id,
        said,
    });
    let talk = Talk {
        revision: 7,
        whole: true,
        entries: entries.collect(),
        ..Talk::default()
    };
    let heard = |answer| Heard {
        prefix: PREFIX.into(),
        name: "Studio".into(),
        answer,
    };
    let mut hub = Hub::default();
    let on = Answer::On {
        overview: Some(Box::new(overview())),
        talk,
    };
    hub.take(vec![heard(on)], true, None, if away { now - 3_600_000.0 } else { now });
    if away {
        let why = splat_i18n::t("Der Server antwortet nicht.").to_owned();
        hub.take(vec![heard(Answer::Silent(why))], false, Some(7), now);
    }
    hub
}

/// What a server would answer to `call` about the conversation `held` at `now`, in seconds since 1970.
pub(crate) fn answer(held: &Held, call: &Call, now: u64) -> Talk {
    let revision = held.revision + 1;
    let mut talk = Talk {
        revision,
        ..Talk::default()
    };
    let (id, said) = match call {
        Call::Say { text, .. } => {
            let next = held.entries.last().map_or(1, |entry| entry.id + 1);
            let text = text.clone();
            (
                next,
                Said::User {
                    text,
                    project: None,
                    spoken: false,
                },
            )
        }
        Call::AnswerCard { card, go, .. } => {
            let state = if *go { CardState::Done } else { CardState::Discarded };
            match changed(held, *card, |card| card.state = state) {
                Some(said) => (*card, said),
                None => return talk,
            }
        }
        Call::ChangeCard {
            card, text, project, ..
        } => match changed(held, *card, |card| reword(card, text, project)) {
            Some(said) => (*card, said),
            None => return talk,
        },
        _ => return talk,
    };
    talk.entries.push(TalkEntry {
        id,
        at: now,
        revision,
        said,
    });
    talk
}

fn changed(held: &Held, id: u64, change: impl FnOnce(&mut Card)) -> Option<Said> {
    let Said::Card(card) = &held.entry(id)?.said else {
        return None;
    };
    let mut card = card.clone();
    change(&mut card);
    card.revision += 1;
    Some(Said::Card(card))
}

fn reword(card: &mut Card, words: &str, id: &str) {
    if let CardAsk::Work {
        project, fits, text, ..
    } = &mut card.ask
    {
        words.clone_into(text);
        if let Some(chosen) = fits.iter().find(|fit| fit.workspace == id) {
            *project = Some(chosen.clone());
        }
    }
}
