//! The app's side of the central workspace: what it asks and hears of the server that has it (docs/phase-43.md,
//! E620–E623), which is this Mac's until it moves; `whereabouts` finds out which one it is (docs/phase-44.md, E639).

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
mod whereabouts;

use std::rc::Rc;
use std::time::Duration;

use ide_central::model::talk::Conversation;
use ide_central::wire::{Call, CentralOverview, CentralSettings, DraftDeed, Event as Heard, Talk};
use ide_wire::capability::CENTRAL;
use ide_wire::{Content, Event, Reply};

use crate::server_workspaces::Failure;
use crate::window::AppContext;

pub(crate) use whereabouts::{added_changed, away, is_sought, server, server_name};

/// How long the server may take for `call`: files take their time on a slow connection, and a service has two minutes to
/// answer what is sent to it.
fn patience(call: &Call) -> Duration {
    let is_long = match call {
        Call::ReadAttachment { .. } | Call::ReadSaidFile { .. } => true,
        Call::Say { files, .. } => !files.is_empty(),
        Call::UseDraft { deed, .. } => matches!(deed, DraftDeed::Attach { .. } | DraftDeed::Send {}),
        _ => false,
    };
    Duration::from_secs(if is_long { 150 } else { 10 })
}

/// Asks the server that has the central workspace `call`.
pub(crate) fn ask<T: serde::de::DeserializeOwned + 'static>(
    cx: &AppContext,
    call: &Call,
    then: impl FnOnce(&Rc<AppContext>, Result<T, Failure>) + 'static,
) {
    ask_content(cx, call, move |cx, content| {
        then(
            cx,
            content.and_then(|content| content.read().map_err(|why| Failure::Refused(why.to_string().into()))),
        );
    });
}

/// [`ask`] with the answer as it came. One that nobody can be asked now fails with where the workspace is.
pub(crate) fn ask_content(
    cx: &AppContext,
    call: &Call,
    then: impl FnOnce(&Rc<AppContext>, Result<Content, Failure>) + 'static,
) {
    #[cfg(feature = "selftest")]
    let Some(then) = selftest_probe::unanswered(cx, call, then) else {
        return;
    };
    let Some(server) = server(cx) else {
        let why = away(cx).map_or(Failure::Unreachable, |away| {
            let words = away.text.map(|text| format!("{}. {text}", away.title));
            Failure::Refused(words.unwrap_or(away.title).into())
        });
        let _ = cx.back().with(|cx| then(cx, Err(why)));
        return;
    };
    let patience = patience(call);
    let call = match ide_wire::Call::addon(CENTRAL, call) {
        Ok(call) => call,
        Err(why) => return ide_core::diag::report("asking about the central workspace", why),
    };
    crate::server_workspaces::ask_patiently(cx, server, call, patience, move |cx, reply| {
        let content = reply.and_then(|reply| match reply {
            Reply::Answer(Some(content)) => Ok(content),
            other => Err(Failure::unexpected(&other)),
        });
        then(cx, content);
    });
}

/// This Mac's server is there.
pub(crate) fn connected(cx: &AppContext) {
    whereabouts::joined(cx, None);
}

/// This Mac's server went: what it said last stays, as its row does, but nobody can say what waits now.
pub(crate) fn disconnected(cx: &AppContext) {
    whereabouts::settle(cx);
}

/// Reads all that is known of the server that has it now, whose answers of before may never come.
fn read_anew(cx: &AppContext) {
    let state = cx.central();
    state.overview_read.give_up();
    state.talk_read.give_up();
    state.quiet_read.give_up();
    state.talk_anew.set(true);
    if knows(cx) {
        read(cx);
        read_talk(cx);
        read_quiet(cx);
        // Nobody said what changed while the server was away; the views ask nothing until `show` says that it is back.
        if !state.away.get() {
            ide_ui_central::drafts_changed();
            ide_ui_central::plans_changed();
        }
    } else {
        show(cx, None);
    }
}

/// Whether the server that has the central workspace is there and offers it.
fn knows(cx: &AppContext) -> bool {
    whereabouts::is_offered(cx)
}

/// Takes the news of the central workspace of `server`, this Mac's without one, and says whether `event` was one.
pub(crate) fn heard(cx: &AppContext, server: Option<&str>, event: Option<&Event>) -> bool {
    let Some(Event::Addon { addon, event }) = event else {
        return false;
    };
    if addon != CENTRAL {
        return false;
    }
    let event = event.read();
    if self::server(cx).is_none_or(|own| own.as_deref() != server) {
        // One begins or ends at a server that is not asked.
        if matches!(event, Ok(Heard::OverviewChanged { .. })) {
            whereabouts::look(cx, server.map(str::to_owned));
        }
        return true;
    }
    match event {
        Ok(Heard::OverviewChanged { .. }) => {
            read(cx);
            read_quiet(cx);
        }
        Ok(Heard::TalkChanged { revision }) => {
            let known = cx.central().talk.borrow().as_ref().map(|talk| talk.revision);
            if known.is_none_or(|known| known < revision) {
                read_talk(cx);
            }
        }
        Ok(Heard::MemoryChanged {}) => ide_ui_central::memory_changed(),
        Ok(Heard::DraftsChanged {}) => ide_ui_central::drafts_changed(),
        Ok(Heard::PlansChanged {}) => ide_ui_central::plans_changed(),
        Err(_) => {}
    }
    true
}

/// Reads the overview, one read at a time.
fn read(cx: &AppContext) {
    if !knows(cx) || !cx.central().overview_read.begins() {
        return;
    }
    let asked = server(cx);
    ask(cx, &Call::Overview {}, move |cx, overview| {
        if server(cx) != asked {
            return;
        }
        let again = cx.central().overview_read.ends();
        match overview {
            Ok(overview) if knows(cx) => take(cx, overview),
            Ok(_) => {}
            Err(why) => ide_core::diag::report("reading the overview of the central workspace", why),
        }
        if again {
            read(cx);
        }
    });
}

/// Shows `overview`, unless it says off though the user has it on: then it moves or holds, which only a look tells.
fn take(cx: &AppContext, overview: CentralOverview) {
    let state = cx.central();
    let is_doubtful = !overview.on && whereabouts::is_switched_on(cx);
    if is_doubtful && !state.doubts.replace(true) {
        whereabouts::look(cx, server(cx).flatten());
        return;
    }
    state.doubts.set(false);
    show(cx, Some(overview));
}

/// Reads when the user wants no notices, one read at a time.
fn read_quiet(cx: &AppContext) {
    if !knows(cx) || !cx.central().quiet_read.begins() {
        return;
    }
    let asked = server(cx);
    ask::<CentralSettings>(cx, &Call::CentralSettings {}, move |cx, settings| {
        if server(cx) != asked {
            return;
        }
        let again = cx.central().quiet_read.ends();
        match settings {
            Ok(settings) => cx.central().quiet.set(settings.quiet.filter(|_| settings.on)),
            Err(why) => ide_core::diag::report("reading the quiet hours", why),
        }
        if again {
            read_quiet(cx);
        }
    });
}

/// The conversation as it was read last; the first tab that asks has it read and followed from then on.
pub(crate) fn conversation(cx: &AppContext) -> Option<Rc<Conversation>> {
    if !cx.central().follows.replace(true) {
        read_talk(cx);
    }
    cx.central().talk.borrow().clone()
}

/// Changes what the app keeps of the conversation, which every tab with it then shows.
pub(crate) fn change_talk(cx: &AppContext, change: impl FnOnce(&mut Conversation)) {
    let state = cx.central();
    let held = state.talk.take();
    let before = held.as_ref().map(|talk| talk.entries.len());
    let mut talk = held.unwrap_or_default();
    change(Rc::make_mut(&mut talk));
    if before.is_none_or(|before| talk.entries.len() < before) {
        ide_ui_central::sweep_opened(&talk);
    }
    state.talk.replace(Some(talk));
    ide_ui_central::talk_changed();
}

/// Reads what changed of the conversation, one read at a time, while a tab shows it.
fn read_talk(cx: &AppContext) {
    if !cx.central().follows.get() || !knows(cx) || !cx.central().talk_read.begins() {
        return;
    }
    let anew = cx.central().talk_anew.take();
    let known = cx.central().talk.borrow().as_ref().map(|talk| talk.revision);
    let since = known.filter(|_| !anew);
    let asked = server(cx);
    ask::<Talk>(cx, &Call::Talk { since }, move |cx, talk| {
        if server(cx) != asked {
            return;
        }
        let again = cx.central().talk_read.ends();
        match talk {
            Ok(talk) => change_talk(cx, |held| {
                if anew {
                    held.revision = 0;
                }
                held.take(talk);
            }),
            Err(why) => {
                cx.central().talk_anew.set(anew);
                ide_core::diag::report("reading the conversation of the central workspace", why);
            }
        }
        if again {
            read_talk(cx);
        }
    });
}

fn show(cx: &AppContext, overview: Option<CentralOverview>) {
    let state = cx.central();
    let was_away = state.away.replace(!knows(cx));
    state.switches.set(false);
    state.overview.replace(overview);
    changed(cx);
    if was_away && !state.away.get() {
        ide_ui_central::drafts_changed();
        ide_ui_central::plans_changed();
    }
}

/// The rows and the pages of every window follow what is known now.
fn changed(cx: &AppContext) {
    let shown = whereabouts::shown_now(cx);
    cx.central().shown.replace(shown);
    crate::window::workspaces::central_changed(cx);
    ide_ui_central::changed();
    ide_ui_central::talk_changed();
}
