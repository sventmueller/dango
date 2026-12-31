//! A hub to show while no Mac has one, beside the workspaces of [`ide_companion::Demo`]. `pages` holds what its pages
//! beside the conversation show.

pub(crate) mod pages;

use ide_central::wire::{
    AutomationPlace, Call, Card, CardAsk, CardState, CentralOverview, DraftAttachment, EntryPlace, Marks, NextEntry,
    ProjectRef, RunningEntry, RunningKind, Said, SaidFile, SettingsPage, Talk, TalkEntry, Task, TaskState,
    WaitingEntry, WaitsFor, Way,
};

use super::kept::Held;
use super::{Answer, Heard, Hub};

/// Stands for every server of the sample workspaces.
pub(crate) const PREFIX: &str = "demo";
const REVISION: u64 = 13;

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
            files: Vec::new(),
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
            files: Vec::new(),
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
            files: vec![DraftAttachment {
                id: "sketch".into(),
                name: "Pricing sketch.txt".into(),
                size: 2_400,
            }],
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
        Said::Drafted {
            draft: "mail".into(),
            title: "Release 2.4 on Friday".into(),
        },
        Said::Noted {
            note: "n1".into(),
            text: "The supplier delivers on Tuesdays only.".into(),
            proposed: true,
        },
        Said::Barred {
            text: "Slack is not released for this conversation.".into(),
            page: SettingsPage::Central,
        },
        Said::Card(Card {
            state: CardState::Done,
            revision: 2,
            ask: CardAsk::Search {
                connection: "Linear".into(),
                action: "search_issues".into(),
                target: "Linear".into(),
                arguments: "{\n  \"query\": \"login\"\n}".into(),
                connection_id: Some("linear".into()),
                mark: None,
            },
            marks: Marks::default(),
            note: String::new(),
        }),
        Said::Found {
            card: 11,
            connection: "Linear".into(),
            text: "- **APP-214** The login form loses the session\n- **APP-198** Remember the last account".into(),
        },
        Said::Agent {
            text: "APP-214 is the one Claude works on. The session goes with this line:\n\n```ts\ncookies.set(\"sid\", id, \
                   { maxAge: 60 });\n```\n\nI wrote a mail about the release for you to read."
                .into(),
            agent: "Claude".into(),
            writes: false,
        },
    ]
}

fn overview(now: u64) -> CentralOverview {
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
    let site = EntryPlace {
        workspace: "site".into(),
        project: "Website".into(),
        thread: Some("thread-site-1".into()),
        ..EntryPlace::default()
    };
    let of_hub = |id: &str, name: &str| EntryPlace {
        workspace: "hub".into(),
        project: "Zentrale".into(),
        automation: Some(AutomationPlace {
            automation: id.into(),
            name: name.into(),
            run: None,
        }),
        ..EntryPlace::default()
    };
    let draft = EntryPlace {
        workspace: "hub".into(),
        draft: Some("mail".into()),
        ..EntryPlace::default()
    };
    let next = |id: &str, title: &str, due| NextEntry {
        id: format!("next-{id}"),
        title: title.into(),
        due,
        place: of_hub(id, title),
    };
    let signs_in = EntryPlace {
        workspace: "hub".into(),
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
            waits("4", WaitsFor::Draft, "Release 2.4 on Friday", draft),
            waits("5", WaitsFor::SignIn, "Gmail", signs_in),
        ],
        running: vec![RunningEntry {
            id: "6".into(),
            what: RunningKind::Thread,
            title: "New pricing page".into(),
            detail: "Writing pricing.html".into(),
            agent: Some("claude".into()),
            since: Some(now.saturating_sub(1200)),
            place: site,
        }],
        next: vec![
            next("call", "Call the tax office back", now + 3 * 3600),
            next("morning", "Morning overview", now + 20 * 3600),
        ],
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
        revision: REVISION,
        whole: true,
        entries: entries.collect(),
        takes_files: true,
        ..Talk::default()
    };
    let heard = |answer| Heard {
        prefix: PREFIX.into(),
        name: "Studio".into(),
        answer,
    };
    let mut hub = Hub::default();
    let on = Answer::On {
        overview: Some(Box::new(overview(seconds))),
        talk,
    };
    hub.take(vec![heard(on)], true, None, if away { now - 3_600_000.0 } else { now });
    if away {
        let why = splat_i18n::t("Der Server antwortet nicht.").to_owned();
        hub.take(vec![heard(Answer::Silent(why))], false, Some(REVISION), now);
    }
    hub
}

/// What a server would answer to `call` about the conversation `held` at `now`, in seconds since 1970.
pub(crate) fn answer(held: &Held, call: &Call, now: u64) -> Talk {
    let revision = held.revision + 1;
    let mut talk = Talk {
        revision,
        takes_files: true,
        ..Talk::default()
    };
    let (id, said) = match call {
        Call::Say { text, files, .. } => {
            let next = held.entries.last().map_or(1, |entry| entry.id + 1);
            let text = text.clone();
            (
                next,
                Said::User {
                    text,
                    project: None,
                    spoken: false,
                    files: files.iter().enumerate().map(said_file).collect(),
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
        Call::ClearTalk {} => {
            talk.whole = true;
            return talk;
        }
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

fn said_file((at, file): (usize, &SaidFile)) -> DraftAttachment {
    DraftAttachment {
        id: at.to_string(),
        name: file.name.clone(),
        size: file.content.len() as u64 / 4 * 3,
    }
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
