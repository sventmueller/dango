//! The commands the iPhone sends this Mac as `Command` records (E241, E245): read on a push, at launch and every
//! 30 seconds, carried out here on the main thread once each and then deleted. Commands for other Macs stay for
//! them; one that waited longer than its lifetime is deleted unread. A prompt's images are read from its record only
//! when it is carried out.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use ide_cloud::{Push, Value};
use ide_companion::{
    ALIVE_EVERY_MS, ALIVE_PREFIX, Action, COMMAND_FIELD, COMMAND_TYPE, Command, HERE_LIFETIME_MS, HERE_PREFIX, Image,
    MAX_IMAGES, SEEN_FIELD, from_json,
};
use ide_core::explain::Explained;
use ide_core::main_thread::{main_after, main_soon};
use ide_thread::Attachment;
use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;

use splat_i18n::t;

use super::answer::Answer;
use super::view::reply_of;
use ide_ui_common::workspace_host::{Trust, Workspace};

use crate::snapshot::{agent_session, workspace_id};
use crate::{Back, State, host};

/// How often the Mac reads the commands that wait, in case a push did not come.
const POLL: Duration = Duration::from_secs(30);

/// The commands carried out, by id, so that one read twice before its record is gone runs once.
#[derive(Default)]
pub(super) struct Commands {
    done: RefCell<HashSet<String>>,
    /// When the iPhone app was last seen in front or a command last arrived, in milliseconds since 1970.
    seen: Cell<f64>,
    /// When the poll last read the commands, in milliseconds since 1970.
    read: Cell<f64>,
    /// The presence records of the iPhones the last query found, which carry the command each sent last.
    here: RefCell<Vec<String>>,
    /// Whether a read of the presence records is under way.
    hinting: Cell<bool>,
    /// When the presence records were last read, in milliseconds since 1970.
    hinted: Cell<f64>,
    /// When this Mac last wrote that the app answers, in milliseconds since 1970 (E261).
    alive: Cell<f64>,
    /// When the app launched, in milliseconds since 1970; a presence record's older command is left to the query, as
    /// one carried out before the launch would run again.
    launched: Cell<f64>,
    /// Whether the poll runs, so that turning the link on again starts no second one.
    polling: Cell<bool>,
}

/// How often the Mac reads the iPhones' presence records while the app is in front there; unlike a query, such a read
/// sees a command as soon as it is saved.
const POLL_OFTEN: Duration = Duration::from_millis(250);

/// How often the Mac reads the iPhones' presence records while none is in front there, so that it notices within
/// seconds when one comes to the front, which a query every [`POLL`] would take half a minute for.
const HINT_IDLE: Duration = Duration::from_secs(2);

/// How often the Mac queries the commands while the iPhone app is in front, since macOS holds a silent push back to a
/// few an hour and a presence record carries only the command sent last.
const QUERY_OFTEN: Duration = Duration::from_secs(1);

/// Starts receiving commands as the app launched: subscribes to them, registers for pushes, reads those that wait
/// and every 30 seconds again.
pub(crate) fn launched(cx: &State, mtm: MainThreadMarker) {
    let Some(link) = cx.link() else {
        return;
    };
    cx.commands.launched.set(millis_now());
    NSApplication::sharedApplication(mtm).registerForRemoteNotifications();
    let id = format!("commands-{}", link.prefix);
    link.cloud.subscribe(&id, COMMAND_TYPE, Push::Silent, |done| {
        if let Err(why) = done {
            ide_core::diag::report("subscribing to the iPhone's commands", why);
        }
    });
    super::threads::sweep(link);
    super::answer::sweep(cx);
    if !cx.commands.polling.replace(true) {
        poll(Back);
    }
}

fn poll(back: Back) {
    let alive = back.with(|cx| {
        let commands = &cx.commands;
        if cx.link().is_none() {
            commands.polling.set(false);
            return false;
        }
        super::heartbeat(cx);
        let now = millis_now();
        let often = now - commands.seen.get() < HERE_LIFETIME_MS;
        if often && now - commands.alive.get() >= ALIVE_EVERY_MS {
            commands.alive.set(now);
            alive(cx, now);
        }
        let due = if often { QUERY_OFTEN } else { POLL };
        if now - commands.read.get() >= due.as_secs_f64() * 1000.0 {
            commands.read.set(now);
            read(cx);
        } else if often || now - commands.hinted.get() >= HINT_IDLE.as_secs_f64() * 1000.0 {
            commands.hinted.set(now);
            hints(cx);
        }
        true
    });
    if alive == Some(true) {
        main_after(POLL_OFTEN, move || poll(back));
    }
}

fn millis_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64() * 1000.0)
}

/// A push about record `record` arrived; a command's has the Mac read the commands that wait.
pub fn pushed(record: &str) {
    latency(&format!("push {record}"));
    if record.starts_with("cmd-")
        && let Some(host) = crate::host::installed()
    {
        read(&host.state());
    }
}

fn read(cx: &State) {
    let Some(link) = cx.link() else {
        return;
    };
    latency("query start");
    let back = crate::Back;
    link.cloud
        .query(COMMAND_TYPE, &[COMMAND_FIELD, SEEN_FIELD], move |found| match found {
            Ok(records) => {
                latency(&format!("query done {}", records.len()));
                let seen = (records.iter())
                    .filter(|(name, _)| name.starts_with(HERE_PREFIX))
                    .flat_map(|(_, fields)| fields)
                    .filter_map(|(key, value)| match value {
                        Value::Number(seen) if key == SEEN_FIELD => Some(*seen),
                        _ => None,
                    })
                    .fold(0.0, f64::max);
                let here: Vec<String> = (records.iter())
                    .filter(|(name, _)| name.starts_with(HERE_PREFIX))
                    .map(|(name, _)| name.clone())
                    .collect();
                let commands: Vec<(String, Option<Command>)> = records
                    .into_iter()
                    .map(|(name, fields)| {
                        let command = fields.into_iter().find_map(|(key, value)| match value {
                            Value::Text(json) if key == COMMAND_FIELD => from_json::<Command>(&json),
                            _ => None,
                        });
                        (name, command)
                    })
                    .collect();
                main_soon(move || {
                    back.with(|cx| {
                        let known = &cx.commands;
                        known.seen.set(known.seen.get().max(seen));
                        *known.here.borrow_mut() = here;
                        carry_out(cx, commands);
                    });
                });
            }
            Err(why) => ide_core::diag::report("reading the iPhone's commands", why),
        });
}

/// Writes that the app on this Mac answers as of `now`, which the iPhone shows and gives up waiting by (E261).
fn alive(cx: &State, now: f64) {
    let Some(link) = cx.link() else {
        return;
    };
    let fields = [(SEEN_FIELD, Value::Number(now))];
    link.cloud.save(
        COMMAND_TYPE,
        &format!("{ALIVE_PREFIX}{}", link.prefix),
        &fields,
        |done| {
            if let Err(why) = done {
                ide_core::diag::report("telling the iPhone that the app answers", why);
            }
        },
    );
}

/// Reads the iPhones' presence records and carries out the commands each sent last that are new since the launch.
fn hints(cx: &State) {
    let (Some(link), commands) = (cx.link(), &cx.commands) else {
        return;
    };
    let names = commands.here.borrow().clone();
    if names.is_empty() || commands.hinting.replace(true) {
        return;
    }
    let since = commands.launched.get();
    let back = crate::Back;
    link.cloud
        .fetch_all(&names, &[COMMAND_FIELD, SEEN_FIELD], move |found| {
            let fields: Vec<(String, Value)> = match found {
                Ok(records) => records.into_iter().flat_map(|(_, fields)| fields).collect(),
                Err(why) => {
                    ide_core::diag::report("reading the iPhone's presence", why);
                    Vec::new()
                }
            };
            let mut seen = 0.0_f64;
            let mut commands: Vec<(String, Option<Command>)> = Vec::new();
            for (key, value) in fields {
                match value {
                    Value::Number(at) if key == SEEN_FIELD => seen = seen.max(at),
                    Value::Text(json) if key == COMMAND_FIELD => {
                        for command in ide_companion::hinted(&json).into_iter().filter(|c| c.sent >= since) {
                            commands.push((command.record(), Some(command)));
                        }
                    }
                    _ => {}
                }
            }
            main_soon(move || {
                back.with(|cx| {
                    let known = &cx.commands;
                    known.hinting.set(false);
                    known.seen.set(known.seen.get().max(seen));
                    carry_out(cx, commands);
                });
            });
        });
}

/// Carries out those of `commands` that are for this Mac and not done yet, deleting each.
fn carry_out(cx: &State, commands: Vec<(String, Option<Command>)>) {
    let publisher = cx;
    let Some(link) = publisher.link() else {
        return;
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64() * 1000.0);
    for (record, command) in commands {
        let Some(command) = command.filter(|c| c.is_for(&link.prefix)) else {
            continue;
        };
        let fresh = publisher.commands.done.borrow_mut().insert(command.id.clone());
        if fresh {
            publisher.commands.seen.set(publisher.commands.seen.get().max(now));
            latency(&format!(
                "carry out {} sent {:.0} ms ago",
                command.id,
                now - command.sent
            ));
        }
        if !fresh {
            continue;
        }
        if command.expired(now) {
            Answer::new(&command.id).refuse(t("Der Befehl kam zu spät auf dem Mac an."));
            delete(cx, &record);
            continue;
        }
        match &command.action {
            Action::Prompt { images, .. } if !images.is_empty() => with_images(cx, record, command),
            action => {
                execute(cx, &link.prefix, action, Vec::new(), Answer::new(&command.id));
                delete(cx, &record);
            }
        }
    }
}

/// Appends `what` with the time to the log that measures the way from the iPhone and back.
pub fn latency(what: &str) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let log = std::env::temp_dir().join(format!("{}-latency.log", ide_core::identity::identity().bundle_id));
    let _ = ide_core::log_file::append(&log, &format!("{now} {what}"), u64::MAX);
}

fn delete(cx: &State, record: &str) {
    let Some(link) = cx.link() else {
        return;
    };
    link.cloud.delete(record, |done| {
        if let Err(why) = done {
            ide_core::diag::report("removing a command of the iPhone", why);
        }
    });
}

/// Reads the images of prompt `command` from its record, then carries it out and deletes the record.
fn with_images(cx: &State, record: String, command: Command) {
    let Some(link) = cx.link() else {
        return;
    };
    let Action::Prompt { images, .. } = &command.action else {
        return;
    };
    let images: Vec<Image> = images.iter().take(MAX_IMAGES).cloned().collect();
    let fields: Vec<String> = images.iter().map(|image| image.field.clone()).collect();
    let keys: Vec<&str> = fields.iter().map(String::as_str).collect();
    let back = crate::Back;
    let prefix = link.prefix.clone();
    let name = record.clone();
    link.cloud.fetch(&name, &keys, move |found| {
        let files: Vec<(String, Vec<u8>)> = match found {
            Ok(fields) => fields
                .unwrap_or_default()
                .into_iter()
                .filter_map(|(key, value)| match value {
                    Value::Asset(path) => ide_cloud::take_asset(&path).ok().map(|data| (key, data)),
                    _ => None,
                })
                .collect(),
            Err(why) => {
                ide_core::diag::report("reading the images of the iPhone's prompt", why);
                Vec::new()
            }
        };
        let attachments = attachments(&images, files);
        main_soon(move || {
            back.with(|cx| {
                execute(cx, &prefix, &command.action, attachments, Answer::new(&command.id));
                delete(cx, &record);
            });
        });
    });
}

/// The images of a prompt as attachments, their bytes taken from `files` by field; those of another media type or
/// without bytes are left out.
fn attachments(images: &[Image], mut files: Vec<(String, Vec<u8>)>) -> Vec<Attachment> {
    images
        .iter()
        .filter(|image| image.media_type.starts_with("image/"))
        .filter_map(|image| {
            let at = files.iter().position(|(field, _)| *field == image.field)?;
            let (_, data) = files.swap_remove(at);
            Some(Attachment::Image {
                name: image.name.clone(),
                media_type: image.media_type.clone(),
                data: Arc::from(data),
            })
        })
        .collect()
}

fn execute(cx: &State, prefix: &str, action: &Action, attachments: Vec<Attachment>, answer: Answer) {
    let gone = || Explained(t("Den Thread gibt es auf dem Mac nicht mehr.").to_owned());
    match action {
        Action::Prompt { session, text, .. } => {
            let tab = find_tab(cx, prefix, session).map(|(_, tab)| tab);
            if let Some(tab) = &tab {
                ide_ui_agent::send_remote(tab, text, attachments);
            }
            answer.done(tab.map(|_| ()).ok_or_else(gone));
        }
        Action::Answer { session, entry, choice } => {
            let replied = find_tab(cx, prefix, session)
                .map(|(_, tab)| tab)
                .zip(reply_of(choice))
                .is_some_and(|(tab, reply)| ide_ui_agent::answer_request(&tab, *entry, reply));
            answer.done(
                replied
                    .then_some(())
                    .ok_or_else(|| Explained(t("Die Anfrage wartet nicht mehr.").to_owned())),
            );
        }
        Action::Stop { session } => {
            let tab = find_tab(cx, prefix, session).map(|(_, tab)| tab);
            if let Some(tab) = &tab {
                tab.stop_turn(ide_ui_agent::Stop::Remote);
            }
            answer.done(tab.map(|_| ()).ok_or_else(gone));
        }
        Action::StopTask { session, task } => {
            let tab = find_tab(cx, prefix, session).map(|(_, tab)| tab);
            if let Some(tab) = &tab {
                tab.stop_task(task);
            }
            answer.done(tab.map(|_| ()).ok_or_else(gone));
        }
        Action::Configure { session, model, effort } => {
            let tab = find_tab(cx, prefix, session).map(|(_, tab)| tab);
            if let Some(tab) = &tab {
                ide_ui_agent::configure(tab, model.as_deref(), effort.as_deref());
            }
            answer.done(tab.map(|_| ()).ok_or_else(gone));
        }
        Action::NewThread {
            workspace,
            agent,
            prompt,
        } => answer.done(new_thread(cx, prefix, workspace, agent, prompt.as_deref())),
        Action::Fetch(want) => super::fetch::fetch(cx, prefix, want, answer),
        #[cfg(feature = "checkpoints")]
        Action::Restore {
            session,
            checkpoint,
            head,
        } => super::changes::restore(cx, prefix, session, checkpoint, head, answer),
        Action::Commit {
            workspace,
            message,
            head,
        } => super::git::commit(cx, prefix, workspace, message, head, answer),
        Action::Push { workspace, head } => super::git::push(cx, prefix, workspace, head, answer),
        Action::Interrupt { session } => super::terminal::interrupt(cx, prefix, session, answer),
        Action::CreateFile { workspace, path, text } => super::files::create(cx, prefix, workspace, path, text, answer),
        Action::SaveFile {
            workspace,
            path,
            text,
            revision,
        } => super::files::save(cx, prefix, workspace, path, (text, revision), answer),
        Action::NewTerminal { workspace, command } => {
            super::terminal::open(cx, prefix, workspace, command.as_deref(), answer);
        }
        Action::TypeLine { session, text, running } => {
            super::terminal::type_line(cx, prefix, session, text, running.as_deref(), answer);
        }
        other => host().act(prefix, other, answer),
    }
}

/// Opens a thread of `agent` in workspace `workspace` and sends it `prompt`, only in a folder the user trusts (E22).
fn new_thread(cx: &State, prefix: &str, workspace: &str, agent: &str, prompt: Option<&str>) -> Result<(), Explained> {
    let workspace = find_workspace(cx, prefix, workspace).ok_or_else(|| Explained(no_workspace().to_owned()))?;
    if !runs(workspace) {
        return Err(Explained(not_trusted().to_owned()));
    }
    let tab = ide_ui_agent::open_agent(&workspace, ide_ui_agent::Agent::of_thread(agent), None)
        .ok_or_else(|| Explained(t("Der Mac konnte den Thread nicht öffnen.").to_owned()))?;
    if let Some(prompt) = prompt.filter(|p| !p.trim().is_empty()) {
        ide_ui_agent::send_remote(&tab, prompt, Vec::new());
    }
    Ok(())
}

/// Carries out `action` as if this Mac's iPhone with ids starting `prefix` had sent it, and gives the answers.
#[cfg(feature = "selftest")]
pub fn carry_out_here(prefix: &str, action: &Action) -> Vec<String> {
    let cx = crate::state();
    execute(&cx, prefix, action, Vec::new(), Answer::new("selftest"));
    crate::answer::take_heard()
}

/// Why a command about a workspace found none.
pub fn no_workspace() -> &'static str {
    t("Der Arbeitsbereich ist auf dem Mac nicht mehr offen.")
}

/// Whether a new thread or terminal may start in `workspace` and its terminals take lines.
pub(crate) fn runs(workspace: Workspace) -> bool {
    workspace.is_trusted() || host().runs_untrusted()
}

/// Why a command that runs something in a workspace was refused.
pub fn not_trusted() -> &'static str {
    t("Dem Ordner ist auf dem Mac noch nicht vertraut.")
}

/// The open workspace the iPhone knows as `workspace`.
pub fn find_workspace(cx: &State, prefix: &str, workspace: &str) -> Option<Workspace> {
    host()
        .workspaces()
        .into_iter()
        .find(|w| workspace_id(cx, prefix, *w) == workspace)
}

/// The agent tab the iPhone knows as `session`, with its workspace.
pub fn find_tab(cx: &State, prefix: &str, session: &str) -> Option<(Workspace, Rc<ide_ui_agent::AgentTab>)> {
    host().workspaces().into_iter().find_map(|workspace| {
        let id = workspace_id(cx, prefix, workspace);
        ide_ui_agent::of_workspace(&workspace)
            .into_iter()
            .find(|tab| agent_session(&id, tab).as_deref() == Some(session))
            .map(|tab| (workspace, tab))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prompts_images_become_attachments_from_their_fields() {
        let image = |field: &str, media_type: &str| Image {
            name: None,
            media_type: media_type.into(),
            field: field.into(),
        };
        let images = [
            image("image0", "image/jpeg"),
            image("image1", "image/jpeg"),
            image("image2", "text/html"),
        ];
        let files = vec![
            ("image2".to_string(), b"html".to_vec()),
            ("image0".to_string(), b"jpeg".to_vec()),
        ];
        assert_eq!(
            attachments(&images, files),
            [Attachment::Image {
                name: None,
                media_type: "image/jpeg".into(),
                data: Arc::from(&b"jpeg"[..]),
            }]
        );
    }
}
