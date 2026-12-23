//! What a session the user drives in an agent tab needs: messages into the turn that runs, permission answers with
//! an edited input and rules to keep, and the played recordings of the self-test.

use ide_thread::{EntryKind, PermissionOption, PermissionRequest, Status, UserMessage};
use serde_json::Value;

use super::requests::pending;
use super::{AnswerError, Driver, Prompt, SendError, compacting, told};
use crate::id::TurnId;
use ide_agent_core::{Joined, PermissionAnswer};

/// Why `always`, the suggestions of `asked` to keep as rules, may not be kept, with `edited` the input the user
/// changed: a destructive git command and one that could not be understood are never allowed for good (E27, E33),
/// and only offered suggestions are kept.
fn refused_rules(asked: &PermissionRequest, edited: Option<&Value>, always: &[usize]) -> Option<String> {
    if always.is_empty() {
        return None;
    }
    let always_asks = asked.tool_name == "Bash"
        && [Some(&asked.input), edited]
            .into_iter()
            .flatten()
            .any(|input| ide_thread::shell::always_asks_input(input).is_some());
    if always_asks {
        return Some(
            "a destructive git command, or one that could not be read in full, is allowed once at most".into(),
        );
    }
    let offered = |wanted: usize| {
        (asked.options.iter())
            .any(|o| matches!(o, PermissionOption::AllowAlways { suggestion, .. } if *suggestion == wanted))
    };
    (always.iter())
        .find(|n| !offered(**n))
        .map(|n| format!("the request offers no rule {n} to keep"))
}

impl Driver {
    /// Whether a recording plays instead of an agent.
    pub fn is_replay(&self) -> bool {
        self.agent.is_replay()
    }

    /// Whether a view may hand the session messages: it has not ended, its agent has opened it, and an agent runs it,
    /// not a recording. One whose agent the user ended takes them too, and the first starts the agent again.
    pub fn takes_prompts(&self) -> bool {
        !self.is_ended()
            && !self.agent.is_replay()
            && (self.restart.holds() || self.agent.is_ready() && !self.agent.is_ended())
    }

    /// Hands `message` to the turn that runs, at once and without a checkpoint, as the user's messages reach a running
    /// Claude or Codex turn from an agent tab; the agent's id of the message where the path gives one. An order's session, and
    /// a path that is busy, has not opened the session or is asked to stop its turn, take it as a prompt that waits
    /// instead (E184), with no id.
    pub fn steer(&mut self, message: UserMessage) -> Result<Option<String>, SendError> {
        self.outgoing.set_steered(None);
        if self.is_ended() {
            return Err(SendError::Ended);
        }
        let queued = |driver: &mut Driver, message| {
            let prompt = Prompt {
                message,
                ..Prompt::default()
            };
            let turn = driver.send(prompt)?;
            driver.outgoing.set_steered(Some(turn));
            Ok(None)
        };
        let closed = !self.agent.is_replay() && (self.restart.holds() || self.unheeded() || !self.agent.is_ready());
        if closed || !self.for_user() || !self.next_may_go() {
            return queued(self, message);
        }
        match self.agent.join(message.clone()) {
            Ok(joined) => {
                let id = match &joined {
                    Joined::Taken(id) => id.clone(),
                    Joined::Held(_) => None,
                };
                let turn = self.outgoing.joined(joined, &self.agent);
                self.outgoing.set_steered(Some(turn));
                Ok(id)
            }
            Err(error) if error.is_busy() => queued(self, message),
            Err(error) => Err(SendError::Refused(told("steering a turn", error))),
        }
    }

    /// Hands `prompt` to the turn that runs where the agent takes it there, at once and without a checkpoint; else as
    /// [`Driver::send`]. The turn it is answered with then counts as delivered and begins none of its own.
    pub fn join(&mut self, prompt: Prompt) -> Result<TurnId, SendError> {
        if !joins(self, &prompt) || !self.next_may_go() {
            return self.send(prompt);
        }
        match self.agent.join(prompt.message.clone()) {
            Ok(joined) => Ok(self.outgoing.joined(joined, &self.agent)),
            Err(error) if error.is_busy() => self.send(prompt),
            Err(error) => Err(SendError::Refused(told("steering a turn", error))),
        }
    }

    /// Whether the gate lets the next prompt go to the agent now.
    fn next_may_go(&mut self) -> bool {
        let turn = self.outgoing.upcoming();
        self.outgoing.may_go(turn, &self.agent)
    }

    /// Answers the permission request `request` as the user does in an AI tab, with the input they edited and the
    /// suggestions to keep as rules, which only Claude takes; keeping a rule for a destructive git command is refused
    /// (E27, E33).
    pub fn answer_permission_as(&mut self, request: &str, answer: PermissionAnswer) -> Result<(), AnswerError> {
        let Some(EntryKind::PermissionRequest(asked)) = pending(&self.agent, request) else {
            return Err(AnswerError::NoRequest(request.into()));
        };
        if let PermissionAnswer::Allow { updated_input, always } = &answer
            && let Some(why) = refused_rules(&asked, updated_input.as_ref(), always)
        {
            let unfit = splat_i18n::t("Die Antwort passt nicht zur Anfrage.");
            return Err(AnswerError::Path(
                ide_agent_core::AgentError::new(ide_agent_core::ErrorKind::Unsupported, unfit).with_detail(why),
            ));
        }
        self.agent.answer_permission(&asked, answer).map_err(AnswerError::Path)
    }
}

/// Whether `prompt` goes into the turn that runs: not past prompts that wait already, nor into one the user stopped,
/// which an agent that does not react would take with it as it is ended, nor while a request waits
/// for its answer or the agent compacts outside a turn (E286).
fn joins(driver: &Driver, prompt: &Prompt) -> bool {
    let thread = driver.agent.snapshot();
    driver.agent.joining().is_some()
        && driver.for_user()
        && driver.is_ready()
        && !driver.unheeded()
        && prompt.schema.is_none()
        && driver.outgoing.is_empty()
        && !driver.running.waits()
        && thread.status() == Status::Running
        && (!driver.running.is_idle() || !compacting(&thread))
}

#[cfg(any(test, feature = "selftest"))]
impl Driver {
    /// Plays recorded `lines` into the recording the session plays and hands what changed to the subscribers at
    /// once, without a hop to the main thread; what changed, nothing on the other paths.
    pub fn feed(&mut self, lines: &str) -> Vec<ide_thread::Change> {
        let Some(changes) = self.agent.feed(lines) else {
            return Vec::new();
        };
        self.publish_now(&changes);
        changes
    }

    /// Answers the plan `request` of a played recording with the frame a session would send, handed to the
    /// subscribers at once; what changed, nothing on the other paths.
    pub fn replay_plan(&mut self, request: &str, reply: ide_agent_core::PlanAnswer) -> Vec<ide_thread::Change> {
        let Some(changes) = self.agent.replay_plan(request, reply) else {
            return Vec::new();
        };
        self.publish_now(&changes);
        changes
    }

    fn publish_now(&mut self, changes: &[ide_thread::Change]) {
        let mut signals = self.publisher.take_held();
        self.agent.look();
        (self.requests).decide(self.agent.seen(), &self.agent, &mut signals);
        self.publish(changes, &signals);
    }
}

#[cfg(test)]
mod tests {
    use ide_thread::{RequestState, RuleScope};
    use serde_json::json;

    use super::*;

    fn asked(command: &str) -> PermissionRequest {
        PermissionRequest {
            request_id: "r1".into(),
            tool_call: None,
            tool_name: "Bash".into(),
            title: None,
            description: None,
            reason: None,
            blocked_path: None,
            input: json!({ "command": command }),
            options: vec![
                PermissionOption::AllowOnce,
                PermissionOption::AllowAlways {
                    suggestion: 1,
                    rule: "Bash(cargo test:*)".into(),
                    scope: RuleScope::Project,
                },
                PermissionOption::Deny,
            ],
            default_to_no: false,
            state: RequestState::Pending,
            answered_by: None,
        }
    }

    #[test]
    fn only_offered_rules_are_kept_and_never_one_for_destructive_git() {
        assert_eq!(refused_rules(&asked("cargo test"), None, &[1]), None);
        assert!(refused_rules(&asked("cargo test"), None, &[0]).is_some());
        assert!(refused_rules(&asked("git reset --hard"), None, &[1]).is_some());
        assert!(refused_rules(&asked("cargo test 'x"), None, &[1]).is_some());
        assert_eq!(
            refused_rules(&asked("git reset --hard"), None, &[]),
            None,
            "once is allowed"
        );
        let edited = json!({ "command": "git push --force" });
        assert!(refused_rules(&asked("cargo test"), Some(&edited), &[1]).is_some());
    }
}
