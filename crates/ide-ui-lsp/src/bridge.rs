//! What Vue's server asks TypeScript's (E549): it knows no types itself and reaches the other server only through the
//! client, by a pair of notifications and a command of vtsls.

use std::path::Path;

use ide_lsp::{Language, Server};
use serde_json::{Value, json};

use crate::engine::TYPESCRIPT;
use crate::held::servers::{Slot, State};
use crate::servers::workspace;
use crate::state::State as LspState;

/// The command with which vtsls hands a request to the TypeScript it runs.
const COMMAND: &str = "typescript.tsserverRequest";
const RESPONSE: &str = "tsserver/response";

/// A question in the notification's `params`: its number, TypeScript's command and the arguments.
fn questions(params: &Value) -> Vec<(Value, Value, Value)> {
    let one = |value: &Value| {
        let parts = value.as_array()?;
        let command = parts.get(1).filter(|command| command.is_string())?;
        Some((
            parts.first()?.clone(),
            command.clone(),
            parts.get(2).cloned().unwrap_or(Value::Null),
        ))
    };
    match one(params) {
        Some(question) => vec![question],
        None => params.as_array().into_iter().flatten().filter_map(one).collect(),
    }
}

/// Puts what the server of `asking` wants to know to TypeScript's server of the window of `folder`. Every question is
/// answered, if only with nothing, as the server waits for each.
pub(crate) fn forward(state: &LspState, folder: &Path, asking: &Slot, params: &Value) {
    let State::Running(server) = &*asking.state.borrow() else {
        return;
    };
    let typescript = typescript(state, folder);
    for (id, command, arguments) in questions(params) {
        let answer = {
            let (server, id) = (server.clone(), id.clone());
            move |body: Value| {
                if let Err(error) = server.notify_value(RESPONSE, json!([[id, body]])) {
                    ide_core::diag::report("handing on what TypeScript's server said", error);
                }
            }
        };
        let Some(typescript) = &typescript else {
            answer(Value::Null);
            continue;
        };
        let unasked = answer.clone();
        let asked = typescript.execute_command(COMMAND, vec![command, arguments], move |said| {
            let body = match said {
                Ok(said) => said.get("body").cloned(),
                Err(error) => {
                    ide_core::diag::report("asking TypeScript's server for another one", error);
                    None
                }
            };
            answer(body.unwrap_or(Value::Null));
        });
        if asked.is_err() {
            unasked(Value::Null);
        }
    }
}

/// The running server for TypeScript of the window of `folder` that takes such commands, the one nearest to its root.
fn typescript(state: &LspState, folder: &Path) -> Option<Server> {
    let workspace = workspace(state, folder)?;
    let slots = workspace.slots.borrow();
    let running = slots.iter().filter(|slot| slot.language == Language::TypeScript);
    running
        .filter_map(|slot| match &*slot.state.borrow() {
            State::Running(server) if server.label() == TYPESCRIPT => {
                Some((slot.root.components().count(), server.clone()))
            }
            _ => None,
        })
        .min_by_key(|(depth, _)| *depth)
        .map(|(_, server)| server)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_read_whether_it_is_wrapped_or_not() {
        let question = (json!(7), json!("_vue:projectInfo"), json!({"file": "/a.vue"}));
        let bare = json!([7, "_vue:projectInfo", {"file": "/a.vue"}]);
        assert_eq!(questions(&bare), std::slice::from_ref(&question));
        assert_eq!(questions(&json!([bare])), [question]);
        assert_eq!(questions(&json!([[1, "x"]])), [(json!(1), json!("x"), Value::Null)]);
        assert!(questions(&json!({"odd": true})).is_empty());
        assert!(questions(&json!([])).is_empty());
    }
}
