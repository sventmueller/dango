//! Carries out what a conversation with the central agent asks for (docs/phase-43.md, E633): its few functions, what
//! the user decided after a text was read to them, and the looks for an answer. `speech::hub` says what is read.

use ide_central::wire::{Call as HubCall, EntryPlace};
use ide_companion::Session;
use ide_companion::deliver::Failure;
use objc2::MainThreadMarker;
use splat_i18n::t;

use super::leave;
use crate::commands::command_id;
use crate::context::with_cloud;
use crate::hub_model::kept::Held;
use crate::hub_model::place::{Leads, leads};
use crate::speech::hub::{News, QUESTION, STATE, TELL, Waits, last_spoken, news, settled, state, waits};
use crate::speech::reading::{Decision, Reading, Undone};
use crate::speech::realtime::Call;
use crate::speech::tools::{Brought, NO_ICLOUD, Outcome};
use crate::{hub_link, link, remote};

/// Runs `f` with what the hub shows while its server answers.
fn with_held<T>(mtm: MainThreadMarker, f: impl FnOnce(&Held) -> T) -> Option<T> {
    hub_link::with_hub(mtm, |hub| hub.held().filter(|_| hub.is_current()).map(f)).flatten()
}

fn silent() -> Outcome {
    Outcome::reads(Reading::plain(t("Der Mac antwortet gerade nicht.")))
}

/// Carries out `call`; `done` runs on some thread.
pub(super) fn run(mtm: MainThreadMarker, call: &Call, done: impl FnOnce(Outcome) + Send + 'static) {
    match call.name.as_str() {
        "stay_silent" => done(Outcome {
            quiet: true,
            ..Outcome::result(serde_json::json!({}))
        }),
        TELL => match call.arguments["text"].as_str() {
            Some(text) => tell(mtm, text.to_owned(), done),
            None => done(Outcome::refused("no text")),
        },
        STATE => done(with_held(mtm, |held| Outcome::reads(state(held, leave::is_given()))).unwrap_or_else(silent)),
        QUESTION => {
            let number = call.arguments["number"].as_u64().map(usize::try_from);
            let number = number.and_then(Result::ok).unwrap_or(1);
            let found = with_held(mtm, |held| {
                (waits(held, number, leave::is_given()), held.prefix.clone())
            });
            match found {
                None => done(silent()),
                Some((Waits::Read(reading), _)) => done(Outcome::reads(reading)),
                Some((Waits::Thread(place), prefix)) => question(mtm, *place, prefix, done),
            }
        }
        _ => done(Outcome::refused("unknown function")),
    }
}

/// Says `text`, the user's own words, in the one conversation.
fn tell(mtm: MainThreadMarker, text: String, done: impl FnOnce(Outcome) + Send + 'static) {
    let Some(prefix) = hub_link::with_hub(mtm, |hub| hub.held().map(|held| held.prefix.clone())).flatten() else {
        return done(silent());
    };
    let call = HubCall::Say {
        once: command_id(crate::clock::now()),
        text,
        project: None,
        spoken: true,
        files: Vec::new(),
    };
    hub_link::change(mtm, &prefix, call, move |mtm, said| {
        done(match said {
            Ok(()) => Outcome {
                carried: true,
                brought: (hub_link::with_hub(mtm, |hub| hub.held().and_then(last_spoken)).flatten())
                    .map(|entry| Box::new(Brought::Owed(entry))),
                ..Outcome::result(serde_json::json!({"note": "The hub has it; the app reads its answer aloud."}))
            },
            Err(Failure::Refused(why)) => Outcome::refused(&why),
            Err(Failure::Lost(_) | Failure::Unclear(_)) => {
                Outcome::refused("the Mac did not answer; it is unclear whether the hub has the words")
            }
        });
    });
}

/// Has the request read that waits in the thread at `place`.
fn question(mtm: MainThreadMarker, place: EntryPlace, prefix: String, done: impl FnOnce(Outcome) + Send + 'static) {
    let mut done = Some(done);
    with_cloud(mtm, |cloud| {
        let Some(done) = done.take() else { return };
        let reader = cloud.clone();
        link::snapshots(cloud, move |found| {
            let leads = found.and_then(|found| leads(&place, &prefix, &found));
            let Some(Leads::Session(_, session)) = leads else {
                return done(on_screen());
            };
            let Session { id, agent, .. } = session;
            link::thread(&reader, &id.clone(), move |view| {
                let request = view.and_then(|view| view.requests.into_iter().next());
                let agent = agent.map_or_else(
                    || t("Ein Agent").to_owned(),
                    |agent| crate::appearance::agent_name(&agent),
                );
                done(match request {
                    Some(request) => Outcome::reads(Reading::of_request(id, &agent, &request)),
                    None => on_screen(),
                });
            });
        });
    });
    if let Some(done) = done {
        done(Outcome::refused(NO_ICLOUD));
    }
}

fn on_screen() -> Outcome {
    Outcome::reads(Reading::plain(t(
        "Diese Frage kann ich nicht vorlesen. Sie steht am Bildschirm.",
    )))
}

/// Carries out what the user decided; `done` hears why it came to nothing.
pub(super) fn decide(
    mtm: MainThreadMarker,
    decision: Decision,
    done: impl FnOnce(Result<(), Undone>) + Send + 'static,
) {
    let (prefix, card, revision, go) = match decision {
        Decision::Card {
            prefix,
            card,
            revision,
            go,
        } => (prefix, card, revision, go),
        Decision::Answer(action) => {
            return remote::deliver(mtm, link::spoken(action), Vec::new(), move |_, answered| {
                done(answered.map_err(|why| Undone(why.reason().to_owned())));
            });
        }
    };
    if with_held(mtm, |held| held.prefix == prefix) != Some(true) {
        return done(Err(Undone(t("Der Mac antwortet gerade nicht.").to_owned())));
    }
    let call = HubCall::AnswerCard {
        card,
        revision,
        go,
        spoken: true,
    };
    hub_link::change(mtm, &prefix, call, move |mtm, answered| {
        done(match answered {
            Ok(()) => {
                hub_link::with_hub(mtm, |hub| hub.held().map_or(Ok(()), |held| settled(held, card))).unwrap_or(Ok(()))
            }
            Err(why) => Err(Undone(why.reason().to_owned())),
        });
    });
}

/// What came into the hub after entry `after`, none while its server does not answer, and asks it for more.
pub(super) fn look(mtm: MainThreadMarker, after: u64) -> Option<News> {
    hub_link::refresh(mtm, false);
    with_held(mtm, |held| news(held, after, leave::is_given()))
}
