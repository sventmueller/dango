//! Changing values of a stopped program and completing what is typed into the debug console (E377).

use serde_json::{Value, json};

use super::Session;
use super::requests::send;
use crate::convert;
use crate::error::Error;
use crate::types::{Completion, Evaluation, FrameId, Reply, State, VariablesRef};

impl Session {
    /// Sets the variable `name` among the children of `parent` to `value` (`Capabilities::set_variable`); the answer
    /// is the new value as the adapter writes it.
    pub fn set_variable(&self, parent: VariablesRef, name: &str, value: &str, reply: Reply<Evaluation>) {
        if !self.capabilities().set_variable {
            return reply(Err(Error::Unsupported));
        }
        let arguments = json!({"variablesReference": parent, "name": name, "value": value});
        self.while_stopped("setVariable", arguments, convert::set_value, reply);
    }

    /// Sets what the assignable `expression` names in `frame` to `value` (`Capabilities::set_expression`).
    pub fn set_expression(&self, expression: &str, value: &str, frame: Option<FrameId>, reply: Reply<Evaluation>) {
        if !self.capabilities().set_expression {
            return reply(Err(Error::Unsupported));
        }
        let mut arguments = json!({"expression": expression, "value": value});
        if let Some(frame) = frame {
            arguments["frameId"] = json!(frame);
        }
        self.while_stopped("setExpression", arguments, convert::set_value, reply);
    }

    /// The completions of `text` with the caret at `column`, in UTF-16 code units from 1, in `frame` or globally
    /// (`Capabilities::completions`).
    pub fn completions(&self, text: &str, column: u32, frame: Option<FrameId>, reply: Reply<Vec<Completion>>) {
        if !self.capabilities().completions {
            return reply(Err(Error::Unsupported));
        }
        let mut arguments = json!({"text": text, "column": column});
        if let Some(frame) = frame {
            arguments["frameId"] = json!(frame);
        }
        send(self.inner(), "completions", arguments, convert::completions, reply);
    }

    /// Sends `command` while the program is stopped; an answer that comes after it ran on, or stopped anew, speaks of
    /// values that are gone and ends as `Error::NotStopped`.
    fn while_stopped<T: Send + 'static>(
        &self,
        command: &str,
        arguments: Value,
        convert: fn(&Value) -> T,
        reply: Reply<T>,
    ) {
        let inner = self.inner();
        let stops = {
            let shared = inner.lock();
            if !matches!(shared.state, State::Stopped(_)) {
                drop(shared);
                return reply(Err(Error::NotStopped));
            }
            shared.stops
        };
        let weak = super::weak(inner);
        send(
            inner,
            command,
            arguments,
            Value::clone,
            Box::new(move |answer: Result<Value, Error>| {
                let current = weak.upgrade().is_some_and(|inner| {
                    let shared = inner.lock();
                    shared.stops == stops && matches!(shared.state, State::Stopped(_))
                });
                reply(match answer {
                    Ok(_) if !current => Err(Error::NotStopped),
                    answer => answer.map(|body| convert(&body)),
                });
            }),
        );
    }
}
