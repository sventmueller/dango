//! The iPhone's way to the server without iCloud (docs/phase-22.md, E292, stage 5): over a paired network connection
//! the iPhone reads the same snapshot and threads the iCloud bridge writes and sends it the same commands, answered at
//! once with what a receipt and a detail would say.

use ide_companion::wire::PhoneCall;
use ide_companion::{Answered, Command, Outcome, fit};
use ide_core::clock::now_ms_f64 as now_ms;
use ide_core::explain::Explained;
use ide_server_agents::sessions::{self, Agent};
use ide_session::{Command as SessionCommand, Reply as SessionReply};
use ide_thread::actor::Actor;
use ide_wire::{Content, Refusal};
use splat_i18n::t;

use super::commands::{self, By, Handled};
use super::forward::{FORWARD_WAIT, forward};
use super::prompt_lines::Again;
use super::run_once::Begun;
use super::threads::thread_view_as;
use super::{Host, images, snapshot};

/// What the server tells in JSON, or the refusal where it cannot be written.
fn told(content: serde_json::Result<Content>) -> Result<Content, Refusal> {
    content.map_err(|error| Refusal::from(error.to_string()))
}

/// Answers `call` of the iPhone's add-on from `actor`.
pub fn phone(hub: &dyn Host, call: PhoneCall, actor: Actor) -> Result<Content, Refusal> {
    match call {
        PhoneCall::Bridge => {
            let companion = hub.companion();
            let prefix = companion.bridging().then(|| companion.identity().prefix);
            told(Content::of(&prefix))
        }
        PhoneCall::Snapshot => {
            // Without an answer from the agents' thread the snapshot would drop every session.
            let agents = sessions::running(hub.agents()).ok_or(t("Der Server antwortet nicht."))?;
            snapshot::name_conversations(hub, &agents);
            let identity = hub.companion().identity();
            told(Content::from_text(
                snapshot::snapshot(hub, &agents, &identity).to_json(),
            ))
        }
        PhoneCall::Thread { session } => {
            let json = thread(hub, &session).ok_or(t("Die Sitzung gibt es auf dem Server nicht mehr."))?;
            told(Content::from_text(json))
        }
        PhoneCall::Command(command) => told(Content::of(&carry_out_now(hub, &command, actor))),
    }
}

/// The thread record's JSON of agent session `session` with its revision, as the iCloud bridge writes it; an id the
/// server named the thread by earlier reads what runs now.
fn thread(hub: &dyn Host, session: &str) -> Option<String> {
    let identity = hub.companion().identity();
    let ids = identity.ids();
    let agents = sessions::running(hub.agents())?;
    let now = super::names::resolve(hub, &ids, &agents, session);
    let Some(id) = ids.agent_of(&now) else {
        let json = super::saved::thread(hub, &ids, &agents, session)?;
        return Some(hub.companion().revisions().stamped_now(session, &json));
    };
    let SessionReply::Thread(thread) = sessions::command(hub.agents(), id, SessionCommand::Thread)? else {
        return None;
    };
    let agent = Agent {
        id,
        thread: *thread,
        finished: 0,
    };
    let mut shown = thread_view_as(hub, session, &ids, &agent);
    let json = fit(&mut shown, super::companion::FIT_BYTES);
    Some(hub.companion().revisions().stamped_now(session, &json))
}

/// Where a push from the trusted project in `folder` goes, as an agent's question about it shows it.
pub fn push_target(hub: &dyn Host, folder: &std::path::Path) -> Result<String, Explained> {
    let place = ide_server_tabs::place::Place::unlisted(folder.to_path_buf(), true);
    ide_agent_host::git::push_target(&super::git::repo(hub, &place)?)
}

/// A text that changes with what a commit in the trusted project in `folder` takes.
pub fn contents_mark(hub: &dyn Host, folder: &std::path::Path) -> Result<String, Explained> {
    let place = ide_server_tabs::place::Place::unlisted(folder.to_path_buf(), true);
    ide_agent_host::git::contents_mark(&super::git::repo(hub, &place)?)
}

/// Carries out `action` for `actor`, an agent of this machine, wherever the iPhone's commands run.
pub fn carry_out_for(hub: &dyn Host, action: &ide_companion::Action, actor: Actor) -> Handled {
    let identity = hub.companion().identity();
    let Some(agents) = sessions::running(hub.agents()) else {
        return commands::refused(t("Der Server antwortet nicht."));
    };
    let by = By {
        key: None,
        actor,
        sent: None,
        spoken: false,
    };
    match commands::carry_out_keyed(hub, &identity, &agents, action, Vec::new(), &by) {
        Handled::Forward { connection, action } => {
            let command = ide_thread::ThreadId::new().to_string();
            forward(hub, &identity, connection, action, &command)
        }
        handled => handled,
    }
}

/// Carries out `command` of `actor` and waits for it, as the direct way answers at once; one that came before, either way, is
/// answered as it ended, not run again.
pub fn carry_out_now(hub: &dyn Host, command: &Command, actor: Actor) -> Answered {
    let identity = hub.companion().identity();
    if !command.is_for(&identity.prefix) {
        return answered(commands::refused(t("Der Befehl ist für ein anderes Gerät.")));
    }
    let now = now_ms();
    if command.expired(now) {
        return answered(commands::refused(t("Der Befehl kam zu spät auf dem Server an.")));
    }
    let once = hub.companion().once();
    let sort = super::run_once::Sort::of(&command.action);
    match once.begin(&command.id, (command.sent, now), sort) {
        Begun::New => {}
        Begun::Ended(handled, _) => match super::prompt_lines::again(hub, &identity.ids(), command, *handled) {
            Again::Answer(handled) => return answered(*handled),
            Again::Run => {}
            Again::Busy => return answered(once.wait(&command.id, FORWARD_WAIT).unwrap_or_else(commands::unknown)),
        },
        Begun::Running => return answered(once.wait(&command.id, FORWARD_WAIT).unwrap_or_else(commands::unknown)),
        Begun::Refused(why) => return answered(Handled::NotRun(why)),
    }
    let files = images::inline(&command.action);
    if !images::complete(&command.action, &files) {
        once.drop_it(&command.id);
        return answered(images::lost());
    }
    let Some(agents) = sessions::running(hub.agents()) else {
        once.drop_it(&command.id);
        return answered(commands::refused(t("Der Server antwortet nicht.")));
    };
    let images = images::attachments(&command.action, files);
    let sent = images.clone();
    let by = By {
        key: Some(&command.id),
        actor,
        sent: Some(command.sent),
        spoken: command.spoken,
    };
    let noted = (command.id.as_str(), &command.action, sent.as_slice());
    let carried = super::prompt_lines::noting(hub, &identity.ids(), &agents, noted, || {
        super::opened_by::noting(hub, &command.id, &command.action, || {
            commands::carry_out_keyed(hub, &identity, &agents, &command.action, images, &by)
        })
    });
    let handled = match carried {
        Handled::Forward { connection, action } => forward(hub, &identity, connection, action, &command.id),
        handled => handled,
    };
    once.end(&command.id, &handled);
    answered(handled)
}

fn answered(handled: Handled) -> Answered {
    let unclear = matches!(handled, Handled::Unclear(_));
    let (outcome, detail, asset) = match handled {
        Handled::Done | Handled::Silent => (Outcome::Done, None, None),
        Handled::Detail(detail) => (Outcome::Done, Some(detail), None),
        Handled::DetailAsset(detail, file) => match inline_asset(&file) {
            Ok(asset) => (Outcome::Done, Some(detail), Some(asset)),
            Err(why) => (Outcome::Refused(why.0), None, None),
        },
        Handled::Refused(why) | Handled::Unclear(why) | Handled::NotRun(why) => (Outcome::Refused(why), None, None),
        Handled::Forward { .. } => (
            Outcome::Refused(t("Der Mac hat nicht geantwortet.").to_owned()),
            None,
            None,
        ),
    };
    Answered {
        outcome,
        detail,
        asset,
        unclear,
    }
}

/// File `file` in base64 for the direct way, which has no assets.
fn inline_asset(file: &std::path::Path) -> Result<String, Explained> {
    use base64::Engine;
    let unread = |_| Explained(t("Eine Datei ließ sich nicht lesen oder schreiben.").to_owned());
    if std::fs::metadata(file).map_err(unread)?.len() > ide_companion::MAX_PREVIEW_BYTES {
        return Err(Explained(t("Die Datei ist zu groß für das iPhone.").to_owned()));
    }
    let bytes = std::fs::read(file).map_err(unread)?;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

#[cfg(test)]
mod tests;
