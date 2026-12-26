//! The user's answers to the server's requests, and switching the session's agent, model and variant.

use std::sync::Arc;
use std::time::SystemTime;

use ide_agent_core::asks::withdrawn;
use ide_thread::{Answer, Decision, ErrorKind, Update};
use serde_json::{Value, json};

use super::{After, Choice, Event, Session, SessionError, Shared, unit};
use crate::OpenCodeError;
use crate::capabilities::ModelRef;
use crate::http::encode;
use crate::requests::{self, AskKind, Offer};

/// What follows the server's word on a switch: `settle` gets whether it took it, and says what the thread shows then;
/// a refusal also shows a notice.
fn switched(settle: impl FnOnce(&mut super::State, bool) -> Vec<Update> + Send + 'static) -> After {
    Box::new(move |result, shared: &Arc<Shared>| {
        shared.core.update(|state| {
            let mut updates = settle(state, result.is_ok());
            if let Err(error) = result {
                updates.extend(
                    state
                        .mapper
                        .error(ErrorKind::Other, error.to_string(), SystemTime::now()),
                );
            }
            updates
        });
        if result.is_err() {
            shared.core.emit(Event::Capabilities);
        }
    })
}

/// Whether the server says the request `error` answered is no longer there, so nothing waits for an answer.
fn gone(error: &SessionError) -> bool {
    match error {
        SessionError::Own(OpenCodeError::Server(error)) => {
            error.status == 404
                || error.status == 409
                || error
                    .tag
                    .as_deref()
                    .is_some_and(|tag| tag.ends_with("NotFoundError") || tag.contains("Settled"))
        }
        _ => false,
    }
}

/// What the server's response to the answer of the request `id` changes: on success the request is decided, unless
/// the event stream told it first; on failure it waits again and the failure becomes a notice, or it is withdrawn
/// when the server no longer has it.
pub(super) fn answered(shared: &Shared, id: &str, result: &Result<Value, SessionError>) {
    shared.core.update(|state| {
        let Some(offer) = state.asks.get_mut(id) else {
            return Vec::new();
        };
        match result {
            Ok(_) => {
                if let Some(reading) = &mut state.reading {
                    reading.settle(id);
                }
                let decision = offer.sending.take().unwrap_or(Decision::Denied { message: None });
                let Some(offer) = state.asks.take(id) else {
                    return Vec::new();
                };
                let mut updates = requests::decided(&offer, decision, false);
                updates.extend(state.goes_on());
                updates
            }
            Err(error) => {
                offer.sending = None;
                let mut updates = Vec::new();
                if gone(error)
                    && let Some(offer) = state.asks.take(id)
                {
                    if let Some(reading) = &mut state.reading {
                        reading.settle(id);
                    }
                    updates.push(withdrawn(offer.key));
                    updates.extend(state.goes_on());
                }
                updates.extend(
                    state
                        .mapper
                        .error(ErrorKind::Other, error.to_string(), SystemTime::now()),
                );
                updates
            }
        }
    });
}

impl Session {
    /// Marks the request `request` as answered by what `plan` makes of it, the decision and the call that sends it;
    /// a request that is being answered already, or that `plan` refuses, takes no answer.
    pub(super) fn claim<T>(
        &self,
        request: &str,
        plan: impl FnOnce(&Offer) -> Result<(Decision, T), SessionError>,
    ) -> Result<(Offer, T), SessionError> {
        let mut state = self.shared.core.state();
        let Some(offer) = state.asks.get_mut(request).filter(|o| o.sending.is_none()) else {
            return Err(SessionError::UnknownRequest(request.to_string()));
        };
        let (decision, call) = plan(offer)?;
        offer.sending = Some(decision);
        Ok((offer.clone(), call))
    }

    /// Sends the answer `body` to the request's `rest` path; the request is decided once the server took it
    /// ([`answered`]), and waits again when it did not, so the call returns before the outcome is known.
    fn reply_to(
        &self,
        request: &str,
        offer: &Offer,
        method: &'static str,
        rest: String,
        body: Option<Value>,
    ) -> Result<(), SessionError> {
        let path = match self.shared.request_path(offer.session.as_deref(), &rest) {
            Ok(path) => path,
            Err(error) => {
                if let Some(offer) = self.shared.core.state().asks.get_mut(request) {
                    offer.sending = None;
                }
                return Err(error);
            }
        };
        let id = request.to_string();
        let after: After = Box::new(move |result, shared| answered(shared, &id, result));
        drop(self.shared.call(method, path, body, Some(after), unit));
        Ok(())
    }

    /// Answers the request `request` with `choice`: a permission with one of its options or a rejection, a form
    /// only with `Dismiss`, which cancels it. The request is decided once the server took the answer.
    pub fn answer(&self, request: &str, choice: Choice) -> Result<(), SessionError> {
        let id = encode(request);
        let (offer, (method, rest, body)) = self.claim(request, |offer| {
            if let AskKind::Form(_) = offer.kind {
                if choice != Choice::Dismiss {
                    return Err(SessionError::UnknownRequest(request.to_string()));
                }
                let call = ("DELETE", format!("/form/{id}"), None);
                return Ok((Decision::Denied { message: None }, call));
            }
            let pick = match choice {
                Choice::Option(n) => *offer
                    .picks
                    .get(n)
                    .ok_or_else(|| SessionError::Own(OpenCodeError::UnknownOption(n.to_string())))?,
                Choice::Dismiss => requests::Pick::Reject,
            };
            let body = json!({"decision": pick.wire()});
            Ok((pick.decision(), ("POST", format!("/permission/{id}/reply"), Some(body))))
        })?;
        self.reply_to(request, &offer, method, rest, body)
    }

    /// Answers the questions of the form `request`, matched to its fields by their text.
    pub fn answer_questions(&self, request: &str, answers: Vec<Answer>) -> Result<(), SessionError> {
        let (offer, body) = self.claim(request, |offer| match &offer.kind {
            AskKind::Form(fields) => Ok((
                Decision::Answered(answers.clone()),
                requests::form_reply(fields, &answers),
            )),
            AskKind::Permission => Err(SessionError::UnknownRequest(request.to_string())),
        })?;
        let rest = format!("/form/{}/reply", encode(request));
        self.reply_to(request, &offer, "POST", rest, Some(body))
    }

    /// Answers the form `request` with `answer`, an object of its fields' keys and values (`Form.Answer`).
    pub fn answer_form(&self, request: &str, answer: Value) -> Result<(), SessionError> {
        let decision = Decision::Allowed {
            always: false,
            edited: false,
        };
        let (offer, ()) = self.claim(request, |offer| match offer.kind {
            AskKind::Form(_) => Ok((decision, ())),
            AskKind::Permission => Err(SessionError::UnknownRequest(request.to_string())),
        })?;
        let rest = format!("/form/{}/reply", encode(request));
        self.reply_to(request, &offer, "POST", rest, Some(json!({"answer": answer})))
    }

    /// Switches the session to the agent `id`, which the UI shows as a mode.
    pub fn set_mode(&self, id: &str) -> Result<(), SessionError> {
        let known = {
            let state = self.shared.core.state();
            state.caps.agents.is_empty() || state.caps.modes().iter().any(|a| a.id == id)
        };
        if !known {
            return Err(SessionError::Own(OpenCodeError::UnknownOption(id.to_string())));
        }
        let path = self.shared.session_path("/agent")?;
        self.shared.core.update(|state| {
            state.agents.ask(&mut state.caps.agent, id.to_string());
            vec![Update::Mode(id.to_string())]
        });
        self.shared.core.emit(Event::Capabilities);
        let asked = id.to_string();
        let after = switched(move |state, taken| {
            let back = state.agents.answered(&mut state.caps.agent, &asked, taken);
            let agent = state.caps.agent.clone().filter(|_| back);
            agent.into_iter().map(Update::Mode).collect()
        });
        self.shared.call_in_order(path, json!({"agent": id}), after);
        Ok(())
    }

    /// Sets the option `option` to `value`, as an ACP session names them: `model` (as `provider/model`), `mode`
    /// (the agent) and `effort` (the model's variant, also as `variant`, `reasoning_effort` or `thought_level`).
    pub fn set_option(&self, option: &str, value: &str) -> Result<(), SessionError> {
        match option {
            "model" => self.set_model(value),
            "effort" | "variant" | "reasoning_effort" | "thought_level" => {
                self.set_effort(Some(value).filter(|v| !v.is_empty()))
            }
            "mode" | "agent" => self.set_mode(value),
            other => Err(SessionError::Own(OpenCodeError::UnknownOption(other.to_string()))),
        }
    }

    fn switch_model(&self, model: ModelRef) -> Result<(), SessionError> {
        let path = self.shared.session_path("/model")?;
        self.shared.core.update(|state| {
            state.models.ask(&mut state.caps.model, model.clone());
            vec![Update::Model(model.id()), Update::Effort(model.variant.clone())]
        });
        self.shared.core.emit(Event::Capabilities);
        let body = json!({"model": model.json()});
        let after = switched(move |state, taken| {
            let back = state.models.answered(&mut state.caps.model, &model, taken);
            let model = state.caps.model.clone().filter(|_| back);
            model
                .map(|m| vec![Update::Model(m.id()), Update::Effort(m.variant)])
                .unwrap_or_default()
        });
        self.shared.call_in_order(path, body, after);
        Ok(())
    }

    /// Uses `model`, as `provider/model`, from now on; its variant stays when the model offers it too.
    pub fn set_model(&self, model: &str) -> Result<(), SessionError> {
        let mut chosen =
            ModelRef::parse(model).ok_or_else(|| SessionError::Own(OpenCodeError::UnknownOption(model.to_string())))?;
        {
            let state = self.shared.core.state();
            let offered = state
                .caps
                .models
                .iter()
                .find(|m| m.provider == chosen.provider && (m.model_id == chosen.model || m.id == chosen.model));
            if !state.caps.models.is_empty() && offered.is_none() {
                return Err(SessionError::Own(OpenCodeError::UnknownOption(model.to_string())));
            }
            chosen.variant = state
                .caps
                .variant()
                .filter(|v| offered.is_some_and(|m| m.variants.iter().any(|o| o == v)))
                .map(str::to_string);
        }
        self.switch_model(chosen)
    }

    /// Uses the variant `variant` of the session's model, or the model's default with `None`, from now on.
    pub fn set_effort(&self, variant: Option<&str>) -> Result<(), SessionError> {
        let model = {
            let state = self.shared.core.state();
            let Some(mut model) = state.caps.effective_model().cloned() else {
                return Err(SessionError::Own(OpenCodeError::UnknownOption("model".into())));
            };
            if let Some(variant) = variant
                && !state.caps.variants().is_empty()
                && !state.caps.variants().iter().any(|v| v == variant)
            {
                return Err(SessionError::Own(OpenCodeError::UnknownOption(variant.to_string())));
            }
            model.variant = variant.map(str::to_string);
            model
        };
        self.switch_model(model)
    }
}

#[cfg(test)]
mod tests;
