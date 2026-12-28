//! Typing into the terminals of the server and closing them, which the user agrees to for the program that runs there.

use ide_companion::{Action, TypedKey};
use ide_mcp::link::Reason;
use ide_mcp::reading::foreign;
use ide_wire::TerminalFront;
use serde_json::Value;
use splat_i18n::{t, tf};

use super::calls::{Call, Project, Who};
use super::effects;
use super::words::{Words, whole};
use crate::hub::Hub;

/// A terminal as the user saw it when asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Target {
    id: u64,
    title: String,
    /// The program in front, none while the shell waits.
    running: Option<String>,
}

fn look(hub: &Hub, call: &Call) -> Result<Target, Reason> {
    let ids = hub.companion().identity().ids();
    let id = ids.terminal_of(call.text("terminal"));
    let info = id.and_then(|id| hub.terminals().list().into_iter().find(|info| info.id == id));
    let info = info.ok_or("This terminal does not run in the server, so only the user can use it.")?;
    if call.tool.name == "type_in_terminal" {
        if matches!(info.front, TerminalFront::Agent(_)) {
            return Err("A coding agent runs in this terminal, and only the user answers it.".into());
        }
        if info.password {
            return Err("The program in this terminal waits for a password, which only the user types.".into());
        }
    }
    let (title, _, running) = (hub.terminals().tail(info.id, 1, 1024)).ok_or("The terminal is gone.")?;
    Ok(Target {
        id: info.id,
        title: [title, info.name.unwrap_or_default()]
            .into_iter()
            .find(|title| !title.is_empty())
            .unwrap_or_else(|| t("Terminal").to_owned()),
        running,
    })
}

/// What `call` types: a text, or keys by their names.
#[derive(Debug, PartialEq, Eq)]
enum Typed {
    Text { text: String, enter: bool },
    Keys(Vec<TypedKey>),
    Interrupt,
}

fn typed(arguments: &Value) -> Result<Typed, Reason> {
    let text = arguments["text"].as_str();
    let keys = arguments["keys"].as_array();
    match (text, keys) {
        (Some(text), None) => Ok(Typed::Text {
            text: text.to_owned(),
            enter: arguments["enter"].as_bool().unwrap_or(true),
        }),
        (None, Some(keys)) if keys.len() == 1 && keys.iter().any(|key| key == "ctrl_c") => Ok(Typed::Interrupt),
        (None, Some(keys)) => (keys.iter())
            .map(|key| {
                serde_json::from_value(key.clone()).map_err(|_| format!("There is no key {key}, or it goes alone."))
            })
            .collect::<Result<_, _>>()
            .map(Typed::Keys)
            .map_err(Reason::from),
        _ => Err("Name either `text` or `keys`.".into()),
    }
}

pub(super) fn agree(hub: &Hub, call: &Call, who: &Who, project: &Project) -> Result<(Words, Target), Reason> {
    let target = look(hub, call)?;
    let named = [who.name.as_str(), &target.title, &project.name];
    let runs = match &target.running {
        Some(program) => tf("Dort läuft gerade: {}", &[program]),
        None => t("Dort läuft gerade nichts, die Shell wartet.").to_owned(),
    };
    let (title, command) = if call.tool.name == "close_terminal" {
        (tf("Darf „{}“ das Terminal „{}“ in „{}“ schließen?", &named), None)
    } else {
        let command = match typed(&call.arguments)? {
            Typed::Text { text, enter } => {
                let text = whole(&text, "Type less at once, or write it into a file.")?;
                if enter { format!("{text} ⏎") } else { text }
            }
            Typed::Keys(_) | Typed::Interrupt => {
                let keys = call
                    .arguments
                    .get("keys")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten();
                let keys: Vec<&str> = keys.filter_map(Value::as_str).collect();
                whole(&keys.join(" "), "Press fewer keys at once.")?
            }
        };
        (
            tf("Darf „{}“ etwas in das Terminal „{}“ in „{}“ eingeben?", &named),
            Some(command),
        )
    };
    let words = Words {
        title,
        detail: runs,
        command,
        always: None,
    };
    Ok((words, target))
}

pub(super) fn run(hub: &Hub, call: &Call, who: &Who, seen: &Target) -> Result<String, Reason> {
    let session = call.text("terminal").to_owned();
    let same = look(hub, call)?;
    if (same.id, &same.running) != (seen.id, &seen.running) {
        return Err(
            "Another program runs in the terminal than when the user was asked, so nothing was done. Look at it and call this again."
                .into(),
        );
    }
    let running = seen.running.clone();
    let (action, done) = if call.tool.name == "close_terminal" {
        (Action::Close { session }, "Closed.")
    } else {
        let action = match typed(&call.arguments)? {
            Typed::Text { text, enter } => Action::TypeText {
                session,
                text,
                enter,
                running,
            },
            Typed::Keys(keys) => Action::TypeKeys { session, keys, running },
            Typed::Interrupt => Action::Interrupt { session },
        };
        (action, "Typed. Read the terminal to see what came of it.")
    };
    call.go_on()?;
    effects::act(hub, &action, who)
        .map(|_| done.to_owned())
        .map_err(|why| Reason::from(foreign("the error", &String::from(why))))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_call_types_a_text_or_keys_never_both() {
        let text = |text: &str, enter| Typed::Text {
            text: text.into(),
            enter,
        };
        assert_eq!(typed(&json!({"text": "y"})), Ok(text("y", true)));
        assert_eq!(typed(&json!({"text": "y", "enter": false})), Ok(text("y", false)));
        assert_eq!(
            typed(&json!({"keys": ["down", "enter"]})),
            Ok(Typed::Keys(vec![TypedKey::Down, TypedKey::Enter]))
        );
        assert_eq!(typed(&json!({"keys": ["ctrl_c"]})), Ok(Typed::Interrupt));
        for wrong in [
            json!({}),
            json!({"text": "y", "keys": ["enter"]}),
            json!({"keys": ["ctrl_c", "enter"]}),
            json!({"keys": ["f13"]}),
        ] {
            assert!(typed(&wrong).is_err(), "{wrong}");
        }
    }
}
