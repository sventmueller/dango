//! The stand-in's routes behind the agent's own commands: skills, plugins, saved permissions, credentials, the
//! commands and running one, generated text, compacting, renaming, archiving and deleting the session.

use serde_json::{Value, json};

use super::wire::Request;
use super::{GENERATED, Hub, SESSION, data, turn};

/// The commands the stand-in runs, as `GET /api/command` lists them.
const COMMANDS: [&str; 3] = ["init", "review", "hello"];

type Answer = (u16, Option<Value>, bool);

impl Hub {
    /// The answer to `request` when it is one of these routes.
    pub(super) fn own_command(
        &self,
        request: &Request,
        parts: &[&str],
        location: &Value,
        directory: &str,
    ) -> Option<Answer> {
        let ok = |body: Value| Some((200, Some(body), false));
        let done = Some((204, None, false));
        match (request.method.as_str(), parts) {
            ("GET", ["skill"]) => ok(data::skills(location, directory)),
            ("GET", ["plugin"]) | ("POST", ["plugin", "check"]) => ok(data::plugins(location, directory)),
            ("POST", ["plugin", "update"]) => done,
            ("GET", ["permission", "saved"]) => ok(data::saved_permissions()),
            ("DELETE", ["permission", "saved", _]) | ("DELETE", ["credential", _]) => done,
            ("GET", ["command"]) => ok(data::commands(location)),
            ("POST", ["session", _, "command"]) => Some(self.command(request)),
            ("POST", ["session", _, "generate"]) => {
                let prompt = request.body["prompt"].as_str().unwrap_or_default();
                ok(json!({"data": {"text": format!("{GENERATED} {prompt}")}}))
            }
            ("POST", ["session", _, "compact"]) => {
                self.play(turn::compaction());
                ok(data::compaction())
            }
            ("PATCH", ["session", _]) => {
                self.update(&request.body);
                done
            }
            ("DELETE", ["session", _]) => {
                self.announce("session.deleted");
                done
            }
            _ => None,
        }
    }

    /// Plays `steps` unless a turn runs or waits.
    fn play(&self, steps: std::collections::VecDeque<turn::Step>) {
        {
            let mut world = self.world();
            if world.waiting.is_some() || !world.steps.is_empty() {
                return;
            }
            world.steps = steps;
            world.play();
        }
        self.changed.notify_all();
    }

    fn announce(&self, kind: &str) {
        self.world().emit(kind, json!({"sessionID": SESSION}));
        self.changed.notify_all();
    }

    fn command(&self, request: &Request) -> Answer {
        let name = request.body["name"].as_str().unwrap_or_default();
        if !COMMANDS.contains(&name) {
            let error = json!({"_tag": "CommandNotFoundError", "command": name,
                               "message": format!("Command not found: {name}")});
            return (404, Some(error), false);
        }
        let text = request.body["text"].as_str().unwrap_or_default();
        self.play(turn::command(name, text));
        (204, None, false)
    }

    fn update(&self, body: &Value) {
        if let Some(title) = body["title"].as_str() {
            self.world()
                .emit("session.renamed", json!({"sessionID": SESSION, "title": title}));
            self.changed.notify_all();
        }
        if body["archived"] == true {
            self.announce("session.archived");
        }
    }
}
