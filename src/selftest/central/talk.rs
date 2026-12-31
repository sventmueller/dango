//! The conversation in the `central` scenario: a model of the loopback interface answers as the central agent, so no
//! request leaves the Mac. The user sets it up, talks, turns a card down and never lets one start an agent; the other
//! cards are stand-ins. Then the narrow window, the memory and the command that writes to it.

use ide_agent::stub::{Answer, Seen, Stub};
use ide_central::wire::{Card, CardAsk, CardState, Marks, ProjectRef, Said, Task, TaskState, Way};
use ide_connectors::wire::{Call as ServicesCall, ServerModel};
use ide_ui_central::probe as page;
use ide_wire::capability::CONNECTORS;
use objc2::rc::Retained;
use objc2_app_kit::{NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSView, NSWindow};
use objc2_foundation::NSSize;
use serde_json::json;
use splat_i18n::{t, tf};

use super::super::helpers::wait_until;
use super::super::{check, give_up, snapshot};
use super::{Projects, SCENARIO, Window, id_of, texts};
use crate::window::app;

const HELLO: &str = "Was ist heute los?";
const REPLY: &str = "Es ist **ruhig**. Nur die nächtliche Automation steht an.";
const ASKS: &str = "Lass dafür noch Tests schreiben.";
const WORK: &str = "Ergänze Tests für den Login. Ändere sonst nichts.";
const PROPOSES: &str = "Dafür würde ich diese Anweisung geben:";
const CHANGED: &str = "Ergänze nur einen Test für den Login.";
const MEETS: &str = "Termin im Kalender „Arbeit“ eintragen?";
const ATTACHED: &str = "rechnung.txt";
const NOTE: &str = "Rechnungen gehen immer freitags raus.";

fn streamed(delta: &serde_json::Value, reason: &str) -> Answer {
    let part = json!({"choices": [{"index": 0, "delta": delta, "finish_reason": reason}]});
    Answer::events(&format!("data: {part}\n\ndata: [DONE]\n\n"))
}

/// What the model says to the last message it was sent.
fn answers(seen: &Seen) -> Answer {
    let sent = seen.json();
    let last = sent["messages"].as_array().and_then(|messages| messages.last());
    let (role, text) = last.map_or((String::new(), String::new()), |last| {
        (last["role"].to_string(), last["content"].to_string())
    });
    if role.contains("tool") {
        return streamed(&json!({"content": PROPOSES}), "stop");
    }
    if !text.contains(ASKS) {
        return streamed(&json!({"content": REPLY}), "stop");
    }
    let arguments = json!({"project": "central-b", "text": WORK}).to_string();
    let call =
        json!({"index": 0, "id": "c1", "type": "function", "function": {"name": "give_work", "arguments": arguments}});
    streamed(&json!({"tool_calls": [call]}), "tool_calls")
}

/// The scenario's windows, and the central workspace that shows in the first's.
pub(super) struct Stage {
    pub(super) of: Projects,
    pub(super) c: Window,
    pub(super) central: Window,
    pub(super) hub: Retained<NSView>,
}

impl Stage {
    pub(super) fn window(&self) -> Option<Retained<NSWindow>> {
        self.central.window()
    }

    pub(super) fn picture(&self, name: &str) {
        if let Some(window) = self.window() {
            snapshot(&window, name);
        }
    }
}

pub(super) fn sheet(central: &Window) -> Option<Retained<NSWindow>> {
    central.window()?.attachedSheet()
}

pub(super) fn sheet_view(central: &Window) -> Option<Retained<NSView>> {
    sheet(central)?.contentView()
}

pub(super) fn sheet_says(central: &Window, words: &str) -> bool {
    sheet_view(central).is_some_and(|view| page::sheet_words(&view).contains(words))
}

pub(super) fn picture_sheet(central: &Window, name: &str) {
    if let Some(sheet) = sheet(central) {
        snapshot(&sheet, name);
    }
}

pub(super) fn says(hub: &NSView, words: &str) -> bool {
    page::said(hub).iter().any(|said| said.contains(words))
}

pub(super) fn run(of: Projects, c: Window) {
    let central = crate::probe::central_window(&of.a);
    let hub = crate::probe::hub_of(&of.a);
    let (Some(central), Some(hub), Ok(stub)) = (central, hub, Stub::start(answers)) else {
        return give_up(
            SCENARIO,
            "the central workspace has its conversation and the model starts",
        );
    };
    let address = format!("{}/v1", stub.url());
    #[expect(clippy::disallowed_methods, reason = "the stub serves until the app quits")]
    std::mem::forget(stub);
    let at = Stage { of, c, central, hub };
    let probe = at.hub.clone();
    wait_until(
        move || says(&probe, t("Zentrale einrichten")),
        move |invites| {
            check(
                "without an agent the tab invites to set it up, between the overview and the automations",
                invites && !texts(&at.of.a).is_empty() && crate::probe::inspector_shown(&at.central),
                format!("{:?}", page::said(&at.hub)),
            );
            at.picture("central-talk-invites");
            set_up(at, address);
        },
    );
}

fn set_up(at: Stage, address: String) {
    let model = ServerModel {
        id: "local".into(),
        name: "Local".into(),
        kind: "openai-compatible".into(),
        address,
        model: "m".into(),
    };
    let Ok(call) = ide_wire::Call::addon(CONNECTORS, &ServicesCall::SetModel { model, key: None }) else {
        return give_up(SCENARIO, "the model can be sent");
    };
    crate::server_workspaces::ask_on(&app(), None, call, move |_, reply| {
        check("the server takes the model", reply.is_ok(), "");
        if let Some(window) = at.window() {
            page::set_up(&window);
        }
        let probe = at.central.clone();
        let offers = move || {
            let view = sheet_view(&probe);
            view.is_some_and(|view| page::offers(&view).iter().any(|name| name.contains("Local")))
        };
        wait_until(offers, move |offers| {
            check("the set-up offers the server's model", offers, "");
            picture_sheet(&at.central, "central-set-up");
            let done = sheet_view(&at.central).is_some_and(|view| page::end_set_up(&view, true));
            let probe = (at.central.clone(), at.hub.clone());
            wait_until(
                move || sheet(&probe.0).is_none() && says(&probe.1, t("Womit soll es losgehen?")),
                move |ready| {
                    check(
                        "after the set-up the conversation can begin",
                        done && ready,
                        format!("{:?}", page::said(&at.hub)),
                    );
                    at.picture("central-talk-empty");
                    talk(at);
                },
            );
        });
    });
}

fn talk(at: Stage) {
    let file = super::super::helpers::folder("central-a").join(ATTACHED);
    let written = std::fs::write(&file, "Rechnung 4711");
    let can = page::attach(&at.hub, file);
    check(
        "a file can go with a message and shows above its text",
        written.is_ok() && can && page::notes(&at.hub).contains(ATTACHED),
        page::notes(&at.hub),
    );
    at.picture("central-talk-attached");
    page::send(&at.hub, HELLO);
    let probe = at.hub.clone();
    wait_until(
        move || says(&probe, "nächtliche Automation") && page::invites_message(&probe),
        move |answered| {
            let invites = page::invites_message(&at.hub);
            check(
                "after sending the message field shows again what it is for",
                invites,
                "",
            );
            let opens = format!("{}: {ATTACHED}", t("Datei öffnen"));
            check(
                "the file went along and can be opened from the message",
                page::attached(&at.hub) == 0 && page::button(&at.hub, &opens).is_some(),
                format!("{:?}", page::said(&at.hub)),
            );
            check(
                "the user's message and the answer show",
                answered && says(&at.hub, HELLO) && !says(&at.hub, "**"),
                format!("{:?}", page::said(&at.hub)),
            );
            page::send(&at.hub, ASKS);
            let probe = at.hub.clone();
            wait_until(
                move || page::card(&probe).is_some_and(|(_, can)| can) && says(&probe, PROPOSES),
                move |came| {
                    check(
                        "words of its own wait on a card with project and text",
                        came && says(&at.hub, "central-b") && says(&at.hub, WORK),
                        format!("{:?}", page::said(&at.hub)),
                    );
                    if came {
                        decide(at)
                    } else {
                        give_up(SCENARIO, "the card shows")
                    }
                },
            );
        },
    );
}

fn decide(at: Stage) {
    let before = crate::probe::tab_titles(&at.of.b);
    page::write_card(&at.hub, CHANGED);
    page::send(&at.hub, " ");
    let is_open = page::card(&at.hub).is_some_and(|(_, can)| can);
    check(
        "Return in the message field confirms no card, and its text can be changed",
        is_open && says(&at.hub, CHANGED),
        format!("{:?}", page::card(&at.hub)),
    );
    // Only spaces were written, which are a text of the user's as well.
    let placeholder = page::clear_message(&at.hub);
    check("the empty message field shows what it is for", placeholder, "");
    at.picture("central-talk");
    if let Some(window) = at.window() {
        // SAFETY: The appearance's name is a constant AppKit defines for the life of the process.
        let dark = unsafe { NSAppearanceNameDarkAqua };
        window.setAppearance(NSAppearance::appearanceNamed(dark).as_deref());
        snapshot(&window, "central-talk-dark");
        window.setAppearance(None);
    }
    page::settle_card(&at.hub, false);
    let probe = at.hub.clone();
    wait_until(
        move || page::card(&probe).is_some_and(|(_, can)| !can),
        move |settled| {
            check(
                "a card turned down cannot be sent any more, and no agent started",
                settled && crate::probe::tab_titles(&at.of.b) == before,
                format!("{:?}", page::card(&at.hub)),
            );
            stands_in(at);
        },
    );
}

/// Entries the server has no occasion for here: work that runs, and a card that asks which project is meant.
fn stands_in(at: Stage) {
    let project = |of: &Window, name: &str| ProjectRef {
        workspace: id_of(of).unwrap_or_default(),
        name: name.to_owned(),
        path: format!("~/{name}"),
    };
    let (a, b) = (project(&at.of.a, "central-a"), project(&at.of.b, "central-b"));
    let task = Task {
        project: a.clone(),
        thread: "stand-in".to_owned(),
        tab: "stand-in".to_owned(),
        agent: "Claude".to_owned(),
        title: "Login prüfen".to_owned(),
        state: TaskState::Waits,
        line: "Darf ich npm install ausführen?".to_owned(),
        text: "Prüfe den Login.".to_owned(),
        from: None,
    };
    let which = Card {
        state: CardState::Open,
        revision: 1,
        ask: CardAsk::Work {
            project: None,
            fits: vec![a, b],
            agent: "claude".to_owned(),
            agent_name: "Claude".to_owned(),
            mode: String::new(),
            thread: None,
            title: String::new(),
            way: Way::Start,
            text: WORK.to_owned(),
            files: Vec::new(),
        },
        marks: Marks::default(),
        note: String::new(),
    };
    crate::probe::stand_in_entries(
        &app(),
        vec![Said::Task(task), Said::Card(calendar()), Said::Card(which)],
    );
    let card = page::card(&at.hub);
    check(
        "a card that asks which project is meant cannot be sent before the user chose",
        card.as_ref().is_some_and(|(_, can)| !can) && says(&at.hub, t("Projekt wählen")),
        format!("{card:?}"),
    );
    check(
        "work shows with its project, agent and state and can be opened",
        says(&at.hub, "Login prüfen") && says(&at.hub, t("Öffnen")),
        format!("{:?}", page::said(&at.hub)),
    );
    let whole = page::card_is_whole(&at.hub, &tf("{}: {}", &[t("Öffnen"), "Login prüfen"]));
    check(
        "the texts of a card of work are whole and its button stands at the trailing edge",
        whole.is_ok(),
        whole.err().unwrap_or_default(),
    );
    check(
        "a change to the calendar shows its question and all of its text",
        page::shows_label(&at.hub, MEETS) && says(&at.hub, "Raum 2") && says(&at.hub, t("Eintragen")),
        format!("{:?}", page::said(&at.hub)),
    );
    super::starts_below_bars(&at.of.a);
    at.picture("central-talk-cards");
    narrow(at);
}

/// A card that would add an event to the calendar.
fn calendar() -> Card {
    Card {
        state: CardState::Open,
        revision: 1,
        ask: CardAsk::Calendar {
            question: MEETS.to_owned(),
            text: "Abstimmung Relaunch\nMorgen, 10:00–10:30\nOrt: Raum 2".to_owned(),
            change: String::new(),
        },
        marks: Marks::default(),
        note: String::new(),
    }
}

fn narrow(at: Stage) {
    let Some(window) = at.window() else {
        return give_up(SCENARIO, "the central workspace has its window");
    };
    let wide = window.frame();
    let least = window.contentMinSize();
    let small = NSSize::new(least.width.max(760.0), least.height.max(560.0));
    window.setContentSize(small);
    let probe = at.central.clone();
    wait_until(
        move || !crate::probe::inspector_shown(&probe),
        move |folded| {
            check("the automations fold away first in a narrow window", folded, "");
            window.setContentSize(small);
            window.layoutIfNeeded();
            snapshot(&window, "central-talk-narrow");
            window.setFrame_display(wide, true);
            let probe = at.central.clone();
            wait_until(
                move || crate::probe::inspector_shown(&probe),
                move |back| {
                    check("they come back in a wide one", back, "");
                    memory(at);
                },
            );
        },
    );
}

fn memory(at: Stage) {
    if let Some(window) = at.window() {
        page::show_memory(&window);
    }
    let probe = at.central.clone();
    wait_until(
        move || sheet_says(&probe, t("Noch keine Anweisungen.")),
        move |opens| {
            check("the memory shows the instructions and notes", opens, "");
            if let Some(view) = sheet_view(&at.central) {
                page::note_down(&view, NOTE);
            }
            let probe = at.central.clone();
            wait_until(
                move || sheet_says(&probe, NOTE) && sheet_says(&probe, t("Frühere Fassungen")),
                move |kept| {
                    check("a note of the user's own is kept", kept, "");
                    picture_sheet(&at.central, "central-memory");
                    let there = sheet_view(&at.central).is_some_and(|view| page::forget(&view, NOTE));
                    let probe = at.central.clone();
                    wait_until(
                        move || !sheet_says(&probe, NOTE),
                        move |gone| {
                            check("a note can be deleted", there && gone, "");
                            search(at);
                        },
                    );
                },
            );
        },
    );
}

fn search(at: Stage) {
    if let Some(view) = sheet_view(&at.central) {
        page::search_history(&view, "HEUTE los");
    }
    let probe = at.central.clone();
    wait_until(
        move || sheet_says(&probe, HELLO),
        move |found| {
            check("a search finds what the user said", found, "");
            picture_sheet(&at.central, "central-memory-search");
            if let Some(view) = sheet_view(&at.central) {
                page::close_memory(&view);
            }
            let probe = at.central.clone();
            wait_until(move || sheet(&probe).is_none(), move |_| command(at));
        },
    );
}

/// "Nachricht an die Zentrale …" from a project's window.
fn command(at: Stage) {
    crate::window::workspaces::write_to_central(&at.of.a);
    let probe = at.central.clone();
    wait_until(
        move || crate::probe::writes(&probe),
        move |writes| {
            check("the command for a message leads into the message field", writes, "");
            super::drafts::run(at);
        },
    );
}
