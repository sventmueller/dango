//! What agents do with the services the user connected: finding an action and carrying one out, once the user agreed
//! where the table of `ide_connectors::rights` wants that.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use ide_connectors::desk::{Desk, Found, NotUsed, Wanted};
use ide_connectors::mcp;
use ide_connectors::recipe::{Class, Field};
use ide_connectors::rights::{self, Ask, Marks, Role, Scope, Setting, Use};
use ide_mcp::link::{Hello, Outcome, Part, Reason};
use ide_mcp::reading::foreign;
use ide_thread::ThreadId;
use serde_json::{Value, json};
use splat_i18n::{t, tf};

use super::asking::{self, Agreed, Denied};
use super::calls::{Call, Who};
use super::reading::pretty;
use super::servers;
use super::words::Words;
use crate::hub::Hub;
use crate::known_services;

/// The most of a result an agent gets at once; the rest it reads from a file.
const SHOWN: usize = 24_000;
/// The most the user is asked about, all of which a phone shows too.
const ASKED: usize = 20_000;
/// How long the file of a large result stays.
const KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

pub(super) fn run(hub: &Arc<Hub>, call: &Call, who: &Who) -> Result<Outcome, Reason> {
    may_look(who.role)?;
    if !call.text("server").is_empty() {
        return servers::connector(hub, call, who);
    }
    let desk = hub.connectors().desk().ok_or("This server has no connectors.")?;
    match call.tool.name {
        "find_connector_tools" => Ok(Outcome::text(find(hub, desk, call, who))),
        "use_connector" => carry_out(hub, desk, call, who),
        _ => Err("The server does not know this tool.".into()),
    }
}

/// Refuses a role that has no connectors at all.
fn may_look(role: Role) -> Result<(), Reason> {
    let nothing = Use {
        class: Class::Read,
        reach: Field::Plain,
        target: String::new(),
        setting: Setting::Usual,
        context: Marks::default(),
    };
    match rights::ask(role, &nothing) {
        Ask::Refused(why) => Err(why.into()),
        _ => Ok(()),
    }
}

/// What the agent that greeted with `hello` is told of the services connected for its project before it looks for any.
pub(super) fn known(hub: &Hub, hello: &Hello, starter: &str) -> Option<String> {
    let desk = hub.connectors().desk().filter(|desk| !desk.is_empty())?;
    let known = super::calls::running(hub).and_then(|agents| {
        let who = super::calls::who(hub, hello, starter, &agents)?;
        may_look(who.role)?;
        if who.is_guest {
            return Err("it works for another server".into());
        }
        Ok(desk.named(&who.home.folder))
    });
    // Whoever may not use them, or works in no project of the user's, learns nothing of them.
    known_services::sentence(&known.unwrap_or_default())
}

/// Notes that content of the thread `from` comes into the context of `to`.
pub(super) fn pass(hub: &Hub, from: &str, to: &str) {
    if let Some(desk) = hub.connectors().desk() {
        desk.threads().pass(from, to);
    }
}

/// Notes that something from another server comes into the context of `who`, of which nothing more is known.
pub(super) fn from_elsewhere(hub: &Hub, who: &Who) {
    if let Some(desk) = hub.connectors().desk() {
        desk.threads().add(&who.key, Marks::BOTH);
    }
}

/// Notes that text which strangers can write comes into the context of `who`.
pub(super) fn strange(hub: &Hub, who: &Who) {
    if let Some(desk) = hub.connectors().desk() {
        let marks = Marks {
            private: false,
            foreign: true,
        };
        desk.threads().add(&who.key, marks);
    }
}

fn find(hub: &Hub, desk: &Desk, call: &Call, who: &Who) -> String {
    let project = &who.home.folder;
    let connection = Some(call.text("connection")).filter(|name| !name.is_empty());
    let connected = desk.of_project(project);
    if connected.is_empty() {
        return "No service is connected for this project. The user connects one in the settings under Connectors."
            .to_owned();
    }
    let names: Vec<Value> = (connected.iter())
        .map(|one| json!({"connection": one.name, "state": one.state}))
        .collect();
    let found = desk.search(project, call.text("query"), connection);
    if !found.is_empty() {
        // The services themselves describe their actions.
        strange(hub, who);
    }
    let actions: Vec<Value> = found.iter().map(shown).collect();
    foreign(
        "the connected services",
        &pretty(&json!({"connections": names, "actions": actions})),
    )
}

fn shown(found: &Found) -> Value {
    let action = &found.action;
    json!({
        "connection": found.connection,
        "action": action.name,
        "description": action.description,
        "arguments": action.schema,
        "only_reads": action.class == Class::Read,
    })
}

/// The marks of what the agent of `who` has in its context; nothing is known of one the app did not start.
fn context(desk: &Desk, who: &Who) -> Marks {
    match who.role {
        Role::Outside => Marks::BOTH,
        _ => desk.threads().of(&who.key),
    }
}

fn carry_out(hub: &Hub, desk: &Desk, call: &Call, who: &Who) -> Result<Outcome, Reason> {
    let arguments = call.arguments.get("arguments").cloned().unwrap_or_else(|| json!({}));
    let caller = (who.role, who.home.folder.as_path(), context(desk, who));
    let named = (call.text("connection"), call.text("action"));
    let wanted = desk.want(caller, named, arguments).map_err(told)?;
    let agree = |words| {
        let agreed = asking::ask_app(hub, (who, &who.home), call.tool.name, words, &call.cancel);
        agreed.map_err(|denied| {
            if matches!(denied, Denied::ByUser(_)) {
                desk.decline(&wanted, &who.name);
            }
            Reason::from(denied)
        })
    };
    let own = who.works_for.as_deref();
    match rights::ask(who.role, &wanted.used) {
        Ask::Refused(why) => return Err(why.into()),
        Ask::Never => {}
        _ if own.is_some_and(|own| own.chose(&wanted) || own.may(desk, &wanted)) => {}
        Ask::Once(scope) if desk.allows(&wanted.need(scope.clone())) => {}
        Ask::Once(scope) => {
            let words = words(who, &wanted, Lasts::Scope(&scope))?;
            if agree(words)? == Agreed::Always {
                desk.allow(wanted.permit(scope))
                    .unwrap_or_else(|why| ide_core::diag::report("keeping what agents may do", why));
            }
        }
        Ask::EveryTime => {
            let automation =
                (own.and_then(|own| own.automation.as_ref())).filter(|_| rights::lasts_in_automation(&wanted.used));
            let lasts = automation.map_or(Lasts::Never, |one| Lasts::Automation(&one.name));
            if agree(words(who, &wanted, lasts)?)? == Agreed::Always
                && let Some(automation) = automation
            {
                desk.allow(wanted.permit_automation(automation))
                    .unwrap_or_else(|why| ide_core::diag::report("keeping what an automation may do", why));
            }
        }
    }
    call.go_on()?;
    // Before the answer is there, so that none reaches the agent without its marks.
    desk.threads().add(&who.key, wanted.marks());
    let outcome = desk.carry_out(&wanted, &who.name).map_err(told)?;
    Ok(answer(&format!("the service {}", wanted.connection.name), outcome))
}

/// Why nothing came of it; what the service itself says is no instruction.
fn told(why: NotUsed) -> Reason {
    match why {
        NotUsed::Refused(said) => format!("The service refused.\n{}", foreign("its answer", &said)).into(),
        why => why.to_string().into(),
    }
}

/// What `source` answered, as the agent reads it.
pub(super) fn answer(source: &str, outcome: mcp::Outcome) -> Outcome {
    let (mut texts, mut pictures) = (Vec::new(), Vec::new());
    for part in outcome.parts {
        match part {
            mcp::Part::Text(text) => texts.push(text),
            mcp::Part::Picture { media_type, base64 } => pictures.push(Part::Picture { media_type, base64 }),
        }
    }
    let text = texts.join("\n");
    let text = match cut(&text) {
        None => foreign(source, &text),
        Some(start) => {
            let whole = text.chars().count();
            let more = keep(&results(), &text).map_or_else(
                |error| {
                    ide_core::diag::report("keeping a connector's large answer", error);
                    "the rest could not be kept".to_owned()
                },
                |file| format!("all of it is in {}", file.display()),
            );
            format!(
                "{}\nThese are the first {SHOWN} of {whole} characters; {more}.",
                foreign(source, start)
            )
        }
    };
    let mut parts = vec![Part::Text(text)];
    parts.append(&mut pictures);
    Outcome {
        parts,
        failed: outcome.failed,
    }
}

/// The part of `text` that is shown, where that is not all of it.
fn cut(text: &str) -> Option<&str> {
    let (end, _) = text.char_indices().nth(SHOWN)?;
    text.get(..end)
}

fn results() -> PathBuf {
    ide_core::data_dir().join("connector-results")
}

/// Writes `text` into a file of its own in `folder` and drops those that are old.
fn keep(folder: &Path, text: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let is_old = |path: &PathBuf| {
        let written = path.metadata().and_then(|about| about.modified());
        written.is_ok_and(|at| SystemTime::now().duration_since(at).is_ok_and(|age| age > KEPT))
    };
    for old in ide_core::atomic_write::entries(folder)?.into_iter().filter(is_old) {
        ide_core::atomic_write::remove(&old)?;
    }
    let file = folder.join(format!("{}.txt", ThreadId::new()));
    ide_core::atomic_write::write_private(&file, text.as_bytes())?;
    Ok(file)
}

/// What the user can allow for good.
#[derive(Clone, Copy)]
enum Lasts<'a> {
    Never,
    Scope(&'a Scope),
    /// The action, for the automation of this name.
    Automation(&'a str),
}

/// The question before `wanted` runs, with all that is sent.
fn words(who: &Who, wanted: &Wanted, lasts: Lasts<'_>) -> Result<Words, Reason> {
    let sent = serde_json::to_string_pretty(&wanted.arguments).unwrap_or_default();
    let command = format!("{}\n{sent}", wanted.action.name);
    let long = command.chars().count();
    if long > ASKED {
        return Err(Reason::from(format!(
            "These arguments have {long} characters; the user is only asked about what they can read whole, of at most {ASKED}. Send less at once."
        )));
    }
    let (name, connection) = (who.name.as_str(), wanted.connection.name.as_str());
    let target = wanted.used.target.as_str();
    let title = match wanted.used.class {
        Class::Read => tf("Darf „{}“ aus „{}“ lesen?", &[name, connection]),
        Class::Write => tf("Darf „{}“ in „{}“ etwas ändern oder senden?", &[name, connection]),
        Class::Delete => tf(
            "Darf „{}“ in „{}“ etwas löschen, bezahlen oder freigeben?",
            &[name, connection],
        ),
    };
    let detail = match lasts {
        Lasts::Scope(Scope::Connection) => t(
            "„Immer erlauben“ gilt in diesem Projekt für alles, was in dieser Verbindung nur liest, bis du es in den Einstellungen zurücknimmst.",
        )
        .to_owned(),
        Lasts::Scope(Scope::Target(_)) => tf(
            "Der Text geht an {}. „Immer erlauben“ gilt in diesem Projekt für lesende Anfragen dorthin, bis du es in den Einstellungen zurücknimmst.",
            &[target],
        ),
        Lasts::Automation(automation) => tf(
            "Das geht an {}. „Immer erlauben“ gilt nur für die Automation „{}“ und für diese Aktion, dann aber mit jedem Inhalt und Empfänger, bis du die Automation änderst oder es in den Einstellungen zurücknimmst.",
            &[target, automation],
        ),
        Lasts::Never if wanted.used.class == Class::Read && wanted.used.context.private => tf(
            "Der Text geht an {}. In diesem Thread stehen private Inhalte aus einem verbundenen Dienst, deshalb wirst du jedes Mal gefragt.",
            &[target],
        ),
        Lasts::Never => tf("Das geht an {}. Du wirst jedes Mal gefragt.", &[target]),
    };
    Ok(Words {
        title,
        detail,
        command: Some(command),
        always: match lasts {
            Lasts::Never => None,
            Lasts::Scope(_) => Some(connection.to_owned()),
            Lasts::Automation(automation) => Some(automation.to_owned()),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_answer_is_cut_and_kept_whole_for_a_while() {
        assert_eq!(cut("short"), None);
        let long = "ä".repeat(SHOWN + 1);
        assert_eq!(cut(&long).map(|start| start.chars().count()), Some(SHOWN));
        let folder = ide_core::testing::scratch("connector-results");
        let first = keep(folder.path(), &long).unwrap();
        assert_eq!(std::fs::read_to_string(&first).unwrap(), long);
        let old = SystemTime::now() - KEPT - Duration::from_secs(60);
        std::fs::File::options()
            .write(true)
            .open(&first)
            .and_then(|file| file.set_modified(old))
            .unwrap();
        let second = keep(folder.path(), "next").unwrap();
        assert!(!first.exists() && second.exists());
    }
}
