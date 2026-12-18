//! What a session the user drives in an agent tab needs: messages into the turn that runs, permission answers with
//! an edited input and rules to keep, and the played recordings of the self-test.

use ide_thread::{EntryKind, PermissionOption, PermissionRequest, Status, UserMessage};
use serde_json::Value;

use super::{AnswerError, Driver, Phase, Prompt, SendError, compacting};
use crate::id::TurnId;
use ide_agent_core::{Joined, PermissionAnswer};

/// Why `always`, the suggestions of `asked` to keep as rules, may not be kept, with `edited` the input the user
/// changed: a destructive git command is never allowed for good (E27, E33), and only offered suggestions are
/// kept.
fn refused_rules(asked: &PermissionRequest, edited: Option<&Value>, always: &[usize]) -> Option<String> {
    if always.is_empty() {
        return None;
    }
    let destructive = asked.tool_name == "Bash"
        && [Some(&asked.input), edited]
            .into_iter()
            .flatten()
            .any(|input| ide_thread::shell::destructive_input(input).is_some());
    if destructive {
        return Some("a destructive git command is allowed once at most".into());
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
        self.backend.is_replay()
    }

    /// Whether a view may hand the session messages: it has not ended, its agent has opened it, and an agent runs it,
    /// not a recording.
    pub fn takes_prompts(&self) -> bool {
        !self.is_ended() && self.backend.is_ready() && !self.backend.is_ended() && !self.backend.is_replay()
    }

    /// Hands `message` to the turn that runs, at once and without a checkpoint, as the user's messages reach a running
    /// Claude or Codex turn from an agent tab; the agent's id of the message where the path gives one. An order's session, and
    /// a path that is busy, take it as a prompt that waits for the turn instead (E184), with no id.
    pub fn steer(&mut self, message: UserMessage) -> Result<Option<String>, SendError> {
        self.steered = None;
        if self.is_ended() {
            return Err(SendError::Ended);
        }
        let queued = |driver: &mut Driver, message| {
            let prompt = Prompt {
                message,
                ..Prompt::default()
            };
            driver.steered = Some(driver.send(prompt)?);
            Ok(None)
        };
        if !self.for_user() {
            return queued(self, message);
        }
        match self.backend.join(message.clone()) {
            Ok(Joined::Taken(id)) => Ok(id),
            Ok(held) => {
                self.steered = Some(self.joined(held));
                Ok(None)
            }
            Err(error) if error.is_busy() => queued(self, message),
            Err(error) => Err(SendError::Refused(error.text)),
        }
    }

    /// Hands `prompt` to the turn that runs where the agent takes it there, at once and without a checkpoint; else as
    /// [`Driver::send`]. The turn it is answered with then counts as delivered and begins none of its own.
    pub fn join(&mut self, prompt: Prompt) -> Result<TurnId, SendError> {
        if !self.joins(&prompt) {
            return self.send(prompt);
        }
        match self.backend.join(prompt.message.clone()) {
            Ok(joined) => Ok(self.joined(joined)),
            Err(error) if error.is_busy() => self.send(prompt),
            Err(error) => Err(SendError::Refused(error.text)),
        }
    }

    /// Whether `prompt` goes into the turn that runs: not past prompts that wait already, nor while a request waits
    /// for its answer or the agent compacts outside a turn (E286).
    fn joins(&self, prompt: &Prompt) -> bool {
        let thread = self.backend.snapshot();
        let sent = (self.open.as_ref()).is_none_or(|open| matches!(open.phase, Phase::Running));
        self.kind.joins_turn()
            && self.for_user()
            && self.is_ready()
            && prompt.schema.is_none()
            && self.queue.is_empty()
            && sent
            && thread.status() == Status::Running
            && (self.open.is_some() || !compacting(&thread))
    }

    /// Answers the permission request `request` as the user does in an AI tab, with the input they edited and the
    /// suggestions to keep as rules, which only Claude takes; keeping a rule for a destructive git command is refused
    /// (E27, E33).
    pub fn answer_permission_as(&mut self, request: &str, answer: PermissionAnswer) -> Result<(), AnswerError> {
        let Some(EntryKind::PermissionRequest(asked)) = self.pending(request) else {
            return Err(AnswerError::NoRequest(request.into()));
        };
        if let PermissionAnswer::Allow { updated_input, always } = &answer
            && let Some(why) = refused_rules(&asked, updated_input.as_ref(), always)
        {
            return Err(AnswerError::Path(ide_agent_core::AgentError::new(
                ide_agent_core::ErrorKind::Unsupported,
                why,
            )));
        }
        self.backend
            .answer_permission(&asked, answer)
            .map_err(AnswerError::Path)
    }
}

#[cfg(any(test, feature = "selftest"))]
impl Driver {
    /// Plays recorded `lines` into the recording the session plays and hands what changed to the subscribers at
    /// once, without a hop to the main thread; what changed, nothing on the other paths.
    pub fn feed(&mut self, lines: &str) -> Vec<ide_thread::Change> {
        let Some(changes) = self.backend.feed(lines) else {
            return Vec::new();
        };
        self.publish_now(&changes);
        changes
    }

    /// Answers the plan `request` of a played recording with the frame a session would send, handed to the
    /// subscribers at once; what changed, nothing on the other paths.
    pub fn replay_plan(&mut self, request: &str, reply: ide_agent_core::PlanAnswer) -> Vec<ide_thread::Change> {
        let Some(changes) = self.backend.replay_plan(request, reply) else {
            return Vec::new();
        };
        self.publish_now(&changes);
        changes
    }

    fn publish_now(&mut self, changes: &[ide_thread::Change]) {
        let mut signals = std::mem::take(&mut self.outbox);
        self.thread = self.backend.snapshot();
        self.decide_requests(&mut signals);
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
        }
    }

    #[test]
    fn only_offered_rules_are_kept_and_never_one_for_destructive_git() {
        assert_eq!(refused_rules(&asked("cargo test"), None, &[1]), None);
        assert!(refused_rules(&asked("cargo test"), None, &[0]).is_some());
        assert!(refused_rules(&asked("git reset --hard"), None, &[1]).is_some());
        assert_eq!(
            refused_rules(&asked("git reset --hard"), None, &[]),
            None,
            "once is allowed"
        );
        let edited = json!({ "command": "git push --force" });
        assert!(refused_rules(&asked("cargo test"), Some(&edited), &[1]).is_some());
    }
}
