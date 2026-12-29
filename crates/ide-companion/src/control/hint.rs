//! The commands a record carries: an iPhone's presence record too, so that the Macs need no query to find them.

use serde::Deserialize;
use serde_json::Value;

use super::{Action, Command, to_json};

/// How long an iPhone keeps a command in its presence record, in milliseconds, so that the Macs see each of several
/// commands sent at once within their next read of it instead of waiting for a query to find them.
pub const HINT_KEEP_MS: f64 = 15_000.0;
/// The most commands a presence record carries.
pub const HINT_KEEP: usize = 8;
/// The most bytes of JSON the commands in a presence record take; the oldest go first.
pub const HINT_BYTES: usize = 64 * 1024;

/// The presence record's command field for `recent`, oldest first: those sent within [`HINT_KEEP_MS`] of the last,
/// at most [`HINT_KEEP`] and [`HINT_BYTES`].
pub fn hint_json(recent: &[Command]) -> String {
    let last = recent.last().map_or(0.0, |command| command.sent);
    let mut kept: Vec<&Command> = recent
        .iter()
        .filter(|command| last - command.sent <= HINT_KEEP_MS)
        .collect();
    let excess = kept.len().saturating_sub(HINT_KEEP);
    kept.drain(..excess);
    let mut json = to_json(&kept);
    while json.len() > HINT_BYTES && kept.len() > 1 {
        kept.remove(0);
        json = to_json(&kept);
    }
    json
}

/// The commands a record's command field carries: a list, as a presence record has it, or one, as its own record and an
/// older app's presence record do. One whose action this version cannot read comes as [`Action::Unknown`], so that
/// whom it names can refuse it.
pub fn commands(text: &str) -> Vec<Command> {
    let commands = match serde_json::from_str(text) {
        Ok(Value::Array(commands)) => commands,
        Ok(command) => vec![command],
        Err(_) => Vec::new(),
    };
    commands.into_iter().filter_map(command).collect()
}

fn command(value: Value) -> Option<Command> {
    #[derive(Deserialize)]
    struct Unread {
        id: String,
        sent: f64,
        action: Value,
        #[serde(default)]
        spoken: bool,
    }
    Command::deserialize(&value).ok().or_else(|| {
        let unread = Unread::deserialize(value).ok()?;
        let target = target(&unread.action).unwrap_or_default().to_owned();
        Some(Command {
            id: unread.id,
            sent: unread.sent,
            action: Action::Unknown { target },
            spoken: unread.spoken,
        })
    })
}

/// What an action this version cannot read is about: every action names it in one of these fields.
fn target(action: &Value) -> Option<&str> {
    let fields = action.as_object()?;
    let named = ["session", "workspace", "server", "target"]
        .iter()
        .find_map(|name| fields.get(*name)?.as_str());
    named.or_else(|| fields.values().find_map(target))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_command_of_a_newer_iphone_reaches_whom_it_names_and_hides_none_beside_it() {
        let known = Command {
            id: "c1".into(),
            sent: 1.0,
            action: Action::Stop {
                session: "mac-t4".into(),
            },
            spoken: false,
        };
        let text = json!([
            {"id": "c2", "sent": 2.0, "action": {"teleport": {"to": "moon", "session": "mac-t4"}}},
            known,
            {"id": "c3", "sent": 3.0, "action": {"fetch": {"dream": {"workspace": "mac-w1"}}}},
            {"id": "c4"},
        ]);
        let found = commands(&text.to_string());
        let targets: Vec<(&str, &str)> = found.iter().map(|c| (c.id.as_str(), c.action.target())).collect();
        assert_eq!(targets, [("c2", "mac-t4"), ("c1", "mac-t4"), ("c3", "mac-w1")]);
        assert!(matches!(found[0].action, Action::Unknown { .. }));
        assert_eq!(found[1], known);
        assert!(found[0].is_for("mac") && !found[0].is_for("ma"));
        assert!(commands("7").is_empty());
    }
}
