//! What the user answers in an agent tab's cards: permissions and their rules, questions, plans, and the background tasks a turn started.

use std::sync::Arc;

use ide_core::explain::Explained;
use ide_session::{PermissionAnswer, PlanAnswer};
use ide_thread::{Answer, Entry, EntryKind, PermissionOption, PermissionRequest, RuleScope};
use ide_ui_common::alert::Alert;
use objc2::rc::Retained;
use objc2::sel;
use objc2_app_kit::{NSMenu, NSView};
use splat_i18n::{t, tf};

use super::actions::pop_up;
use super::cards::pack;
use super::cards::request::{
    ALLOW_ALWAYS, ALLOW_ONCE, DENY, DENY_ALWAYS, PLAN_APPROVE, PLAN_REJECT, edited_input, scope_name,
};
use super::steer::Refused;
use super::tab::AgentTab;

/// What the model is told when the user refuses a tool; for the model, so not translated.
const DENIED: &str = "The user denied this tool call.";
use ide_thread::DECLINED_ANSWER as DECLINED;

/// The rules a request offers to store, by suggestion: the rule and where it would be stored.
pub(super) fn always_rules(options: &[PermissionOption]) -> Vec<(usize, String, RuleScope)> {
    options
        .iter()
        .filter_map(|o| match o {
            PermissionOption::AllowAlways {
                suggestion,
                rule,
                scope,
            } => Some((*suggestion, rule.clone(), scope.clone())),
            _ => None,
        })
        .collect()
}

/// A card that asks the user, or shows a task, by its entry: what the user answers in it.
pub(crate) struct RequestCard<'a> {
    tab: &'a AgentTab,
    id: u64,
    /// The answer comes from outside the tab, such as the iPhone: it answers what the agent asked, not what the user
    /// edited or noted in the card on the Mac (E284).
    remote: bool,
}

impl AgentTab {
    /// The card of entry `id`, to answer.
    pub(crate) fn request(&self, id: u64) -> RequestCard<'_> {
        RequestCard {
            tab: self,
            id,
            remote: false,
        }
    }

    /// The card of entry `id`, to answer from outside the tab.
    pub(crate) fn remote_request(&self, id: u64) -> RequestCard<'_> {
        RequestCard {
            tab: self,
            id,
            remote: true,
        }
    }

    /// Stops a subagent or background task by its task id.
    pub fn stop_task(&self, task: &str) {
        self.state.borrow().source().stop_task(task);
    }
}

/// The permission request of entry `id` in `tab` while it waits.
fn waiting_permission(tab: &AgentTab, id: u64) -> Result<(Arc<Entry>, PermissionRequest), Refused> {
    let entry = tab.entry(id).ok_or(Refused::NotWaiting)?;
    let EntryKind::PermissionRequest(request) = &entry.kind else {
        return Err(Refused::Unfit);
    };
    if !entry.kind.waits_for_answer() {
        return Err(Refused::NotWaiting);
    }
    let request = request.clone();
    Ok((entry, request))
}

/// `result` of handing an answer to the agent, reported where it failed.
fn sent<T>(result: Result<T, Explained>, doing: &str) -> Result<T, Refused> {
    result.map_err(|error| {
        ide_core::diag::report(doing, &error);
        Refused::Failed
    })
}

impl RequestCard<'_> {
    /// Answers the permission request of entry `id` with the button tagged `what`, offering the rules at `view` when
    /// several would allow it always.
    pub(crate) fn permission(&self, what: u8, view: Option<&NSView>) -> Result<(), Refused> {
        let id = self.id;
        let (entry, request) = waiting_permission(self.tab, id)?;
        let rules = always_rules(&request.options);
        if self.tab.agent.is_acp() && !(what == ALLOW_ALWAYS && rules.len() > 1) {
            return self.acp_permission(what, None);
        }
        #[cfg(feature = "own-agent")]
        if self.tab.agent.is_own() {
            return crate::own::own_permission(self.tab, id, what);
        }
        let answer = match what {
            ALLOW_ONCE => {
                let input = self.edited(&request.tool_name, &request.input).ok_or(Refused::Unfit)?;
                PermissionAnswer::Allow {
                    updated_input: Some(input).filter(|i| *i != request.input),
                    always: Vec::new(),
                }
            }
            ALLOW_ALWAYS => {
                if rules.len() > 1 {
                    let view = view.ok_or(Refused::Unfit)?;
                    pop_up(&self.rule_items(entry.id, &rules), view);
                    return Ok(());
                }
                let (suggestion, _, _) = rules.first().ok_or(Refused::Unfit)?;
                return self.allow_rule(*suggestion);
            }
            DENY => PermissionAnswer::Deny {
                message: DENIED.to_string(),
                interrupt: false,
            },
            DENY_ALWAYS => {
                let option = request.options.iter().position(|o| *o == PermissionOption::DenyAlways);
                let option = option.ok_or(Refused::Unfit)?;
                let result = self
                    .tab
                    .state
                    .borrow()
                    .source()
                    .answer_option(&request.request_id, Some(option));
                sent(result, "answering a permission request")?;
                self.tab.timeline().inputs().borrow_mut().forget(id);
                return Ok(());
            }
            _ => return Err(Refused::Unfit),
        };
        self.settle(&request.request_id, answer)
    }

    /// The menu of the rules request `id` could store, each with where it would be stored.
    pub(super) fn rule_items(&self, id: ide_thread::EntryId, rules: &[(usize, String, RuleScope)]) -> Retained<NSMenu> {
        let menu = NSMenu::new(self.tab.mtm);
        for (suggestion, rule, scope) in rules {
            let tag = pack(id, u8::try_from(*suggestion).unwrap_or(0));
            crate::menus::menu_item(
                self.tab,
                &menu,
                &tf("{} · {}", &[rule, &scope_name(scope)]),
                sel!(ideAgentAllowRule:),
                tag,
            );
        }
        menu
    }

    /// Allows request `id` and stores the rule of suggestion `suggestion`.
    pub(crate) fn allow_rule(&self, suggestion: usize) -> Result<(), Refused> {
        if self.tab.agent.is_acp() {
            return self.acp_permission(ALLOW_ALWAYS, Some(suggestion));
        }
        let (_, request) = waiting_permission(self.tab, self.id)?;
        let input = self.edited(&request.tool_name, &request.input).ok_or(Refused::Unfit)?;
        let answer = PermissionAnswer::Allow {
            updated_input: Some(input).filter(|i| *i != request.input),
            always: vec![suggestion],
        };
        crate::host::host().remember_claude_rules(self.tab.cwd());
        self.settle(&request.request_id, answer)
    }

    /// Hands `answer` to permission request `request`; the card's inputs are forgotten once it went out.
    pub(super) fn settle(&self, request: &str, answer: PermissionAnswer) -> Result<(), Refused> {
        let result = self.tab.state.borrow().source().answer(request, answer);
        sent(result, "answering a permission request")?;
        self.tab.timeline().inputs().borrow_mut().forget(self.id);
        Ok(())
    }

    /// The input as the user edited it; `None`, after telling them, when the edit is not valid. An answer from
    /// outside the tab takes the input the agent asked with.
    fn edited(&self, tool: &str, original: &serde_json::Value) -> Option<serde_json::Value> {
        let id = self.id;
        let text = self.tab.timeline().inputs().borrow().editor_text(id);
        let Some(text) = text.filter(|_| !self.remote) else {
            return Some(original.clone());
        };
        let input = edited_input(tool, original, &text);
        if input.is_none() {
            Alert::new(self.tab.mtm, t("Die geänderte Eingabe ist kein gültiges JSON."))
                .informative(t("Korrigiere sie oder lehne die Anfrage ab."))
                .run_modal();
        }
        input
    }

    /// Option `option` of question `question` of request `id`; sent once every question has an answer, kept until
    /// then.
    pub(crate) fn answer(&self, question: u8, option: u8) -> Result<(), Refused> {
        let id = self.id;
        let entry = self.tab.entry(id).ok_or(Refused::NotWaiting)?;
        let EntryKind::Question(asked) = &entry.kind else {
            return Err(Refused::Unfit);
        };
        let label = asked
            .items
            .get(usize::from(question))
            .and_then(|i| i.options.get(usize::from(option)))
            .map(|o| o.label.clone())
            .ok_or(Refused::Unfit)?;
        self.tab
            .timeline()
            .inputs()
            .borrow_mut()
            .chosen
            .insert((id, question), label);
        self.send_answers().map(|_| ())
    }

    /// The user's own words, or the checked options, for question `question` of request `id`.
    pub(crate) fn answer_other(&self, question: u8) {
        let id = self.id;
        let text = self.typed(question);
        if text.is_empty() {
            objc2_app_kit::NSBeep();
            return;
        }
        self.tab
            .timeline()
            .inputs()
            .borrow_mut()
            .chosen
            .insert((id, question), text);
        if self.send_answers() != Ok(true) {
            objc2_app_kit::NSBeep();
        }
    }

    /// Answers every question of request `id` that has no answer yet with `text`, and sends the answers.
    pub(crate) fn answer_rest(&self, text: &str) -> Result<(), Refused> {
        let id = self.id;
        let entry = self.tab.entry(id).ok_or(Refused::NotWaiting)?;
        let EntryKind::Question(asked) = &entry.kind else {
            return Err(Refused::Unfit);
        };
        {
            let mut inputs = self.tab.timeline().inputs().borrow_mut();
            for question in (0..asked.items.len()).filter_map(|n| u8::try_from(n).ok()) {
                inputs.chosen.entry((id, question)).or_insert_with(|| text.to_owned());
            }
        }
        self.send_answers()?.then_some(()).ok_or(Refused::Unfit)
    }

    /// Answers the questions of request `id` with `answers`, one each in turn, and sends them; refused unless every
    /// question has one.
    pub(crate) fn answer_each(&self, answers: &[String]) -> Result<(), Refused> {
        let id = self.id;
        let entry = self.tab.entry(id).ok_or(Refused::NotWaiting)?;
        let EntryKind::Question(asked) = &entry.kind else {
            return Err(Refused::Unfit);
        };
        if answers.len() != asked.items.len() || answers.iter().any(|a| a.trim().is_empty()) {
            return Err(Refused::Unfit);
        }
        {
            let mut inputs = self.tab.timeline().inputs().borrow_mut();
            for (question, answer) in answers.iter().enumerate() {
                let question = u8::try_from(question).map_err(|_| Refused::Unfit)?;
                inputs.chosen.insert((id, question), answer.trim().to_owned());
            }
        }
        self.send_answers()?.then_some(()).ok_or(Refused::Unfit)
    }

    /// Declines request `id` so that the agent's turn goes on (E284): a question as unanswered, a permission with
    /// its refusing option, a plan sent back to plan on; refused where the agent could only stop.
    pub(crate) fn decline(&self) -> Result<(), Refused> {
        let entry = self.tab.entry(self.id).ok_or(Refused::NotWaiting)?;
        if !entry.kind.waits_for_answer() {
            return Err(Refused::NotWaiting);
        }
        if !crate::steer::declinable(self.tab, &entry.kind) {
            return Err(Refused::NotDeclinable);
        }
        match &entry.kind {
            EntryKind::Question(asked) => {
                let request = asked.request_id.clone().ok_or(Refused::NotWaiting)?;
                let answers = (asked.items.iter())
                    .map(|item| Answer {
                        question: item.question.clone(),
                        answer: DECLINED.to_owned(),
                    })
                    .collect();
                let result = self.tab.state.borrow().source().answer_questions(&request, answers);
                sent(result, "declining a question")?;
                self.tab.timeline().inputs().borrow_mut().forget(self.id);
                Ok(())
            }
            // OpenCode ends the step on a rejection without a message and goes on with one.
            EntryKind::PermissionRequest(request) if hears_reasons(self.tab) => {
                let answer = PermissionAnswer::Deny {
                    message: DENIED.to_owned(),
                    interrupt: false,
                };
                self.settle(&request.request_id, answer)
            }
            EntryKind::PermissionRequest(_) => self.permission(DENY, None),
            EntryKind::PlanApproval(_) => self.answer_plan(PlanAnswer::Revise(None)),
            _ => Err(Refused::Unfit),
        }
    }

    /// Refuses permission request `id`, telling the agent `reason`; refused where the agent would not hear it.
    pub(crate) fn deny_with(&self, reason: &str) -> Result<(), Refused> {
        if !hears_reasons(self.tab) {
            return Err(Refused::Unfit);
        }
        let (_, request) = waiting_permission(self.tab, self.id)?;
        let answer = PermissionAnswer::Deny {
            message: format!("{DENIED} They said: {reason}"),
            interrupt: false,
        };
        self.settle(&request.request_id, answer)
    }

    /// The checked options and the typed words of question `question`, joined as the official extension does.
    fn typed(&self, question: u8) -> String {
        let id = self.id;
        let inputs = self.tab.timeline().inputs().borrow();
        let mut parts = inputs
            .checks
            .get(&(id, question))
            .map(|b| super::cards::request::checked(b))
            .unwrap_or_default();
        parts.extend(inputs.field_text(id, question));
        parts.join(", ")
    }

    /// Sends the answers of request `id` once every question has one: whether they went out, false while one is
    /// still missing.
    fn send_answers(&self) -> Result<bool, Refused> {
        let id = self.id;
        let entry = self.tab.entry(id).ok_or(Refused::NotWaiting)?;
        let EntryKind::Question(asked) = &entry.kind else {
            return Err(Refused::Unfit);
        };
        if !entry.kind.waits_for_answer() {
            return Err(Refused::NotWaiting);
        }
        let request = asked.request_id.clone().ok_or(Refused::NotWaiting)?;
        for question in (0..asked.items.len()).filter_map(|n| u8::try_from(n).ok()) {
            if self
                .tab
                .timeline()
                .inputs()
                .borrow()
                .chosen
                .contains_key(&(id, question))
            {
                continue;
            }
            let text = self.typed(question);
            if !text.is_empty() {
                self.tab
                    .timeline()
                    .inputs()
                    .borrow_mut()
                    .chosen
                    .insert((id, question), text);
            }
        }
        let answers: Option<Vec<Answer>> = {
            let inputs = self.tab.timeline().inputs().borrow();
            asked
                .items
                .iter()
                .enumerate()
                .map(|(n, item)| {
                    let chosen = inputs.chosen.get(&(id, u8::try_from(n).ok()?))?;
                    Some(Answer {
                        question: item.question.clone(),
                        answer: chosen.clone(),
                    })
                })
                .collect()
        };
        let Some(answers) = answers else {
            self.tab.timeline().reload_entry(id);
            return Ok(false);
        };
        let result = self.tab.state.borrow().source().answer_questions(&request, answers);
        sent(result, "answering a question")?;
        self.tab.timeline().inputs().borrow_mut().forget(id);
        Ok(true)
    }

    /// Answers plan `id` as its button `what` says: approve, revise with the comments written in its card, or
    /// reject; from outside the tab a revision takes none of them.
    pub(crate) fn plan(&self, what: u8) -> Result<(), Refused> {
        let answer = match what {
            PLAN_APPROVE => PlanAnswer::Approve,
            PLAN_REJECT => PlanAnswer::Reject,
            _ if self.remote => PlanAnswer::Revise(None),
            _ => PlanAnswer::Revise(crate::plan::plan_feedback(self.tab, self.id)),
        };
        self.answer_plan(answer)
    }

    /// Has the agent revise plan `id` by `comment`, after the comments written in its card unless the answer comes
    /// from outside the tab.
    pub(crate) fn plan_with_comment(&self, comment: &str) -> Result<(), Refused> {
        let notes = (!self.remote)
            .then(|| crate::plan::plan_feedback(self.tab, self.id))
            .flatten();
        let feedback = match notes {
            Some(notes) => format!("{notes}\n\n{comment}"),
            None => comment.to_owned(),
        };
        self.answer_plan(PlanAnswer::Revise(Some(feedback)))
    }

    fn answer_plan(&self, answer: PlanAnswer) -> Result<(), Refused> {
        let id = self.id;
        let entry = self.tab.entry(id).ok_or(Refused::NotWaiting)?;
        let EntryKind::PlanApproval(plan) = &entry.kind else {
            return Err(Refused::Unfit);
        };
        if !entry.kind.waits_for_answer() {
            return Err(Refused::NotWaiting);
        }
        let request = plan.request_id.clone().ok_or(Refused::NotWaiting)?;
        let approved = answer == PlanAnswer::Approve;
        let result = self.tab.state.borrow_mut().answer_plan(&request, answer);
        let changes = sent(result, "answering a plan")?;
        if let Some(state) = self.tab.agents() {
            super::plan::close_comment(&state);
        }
        if approved {
            self.tab.plan_plus.approved(self.tab);
        }
        if !changes.is_empty() {
            let snapshot = self.tab.state.borrow().source().snapshot();
            if let Some(snapshot) = snapshot {
                self.tab.absorb(snapshot, &changes);
            }
        }
        self.tab.timeline().inputs().borrow_mut().forget(id);
        Ok(())
    }

    /// Stops the subagent the card `id` shows.
    pub(crate) fn stop_task_of(&self) {
        let id = self.id;
        let Some(entry) = self.tab.entry(id) else { return };
        let EntryKind::ToolCall(call) = &entry.kind else { return };
        let task = self
            .tab
            .state
            .borrow()
            .thread()
            .subagent(&call.call_id)
            .and_then(|s| s.task_id.clone());
        if let Some(task) = task {
            self.tab.stop_task(&task);
        }
    }

    pub(crate) fn move_to_background(&self) {
        let id = self.id;
        let Some(entry) = self.tab.entry(id) else { return };
        if let EntryKind::ToolCall(call) = &entry.kind {
            self.tab.state.borrow().source().background(&call.call_id);
        }
    }

    pub(crate) fn show_output_of(&self) {
        let id = self.id;
        let Some(entry) = self.tab.entry(id) else { return };
        if let EntryKind::ToolCall(call) = &entry.kind
            && let Some(task) = &call.background_task
        {
            self.tab.show_background_output(task);
        }
    }

    /// Answers permission request `id` with the option the user's choice stands for: allowing once, allowing
    /// always (the rule `rule`, when given), refusing once or always.
    pub(super) fn acp_permission(&self, what: u8, rule: Option<usize>) -> Result<(), Refused> {
        let (_, request) = waiting_permission(self.tab, self.id)?;
        let index = match (what, rule) {
            (_, Some(rule)) => Some(rule),
            (ALLOW_ALWAYS, None) => request
                .options
                .iter()
                .position(|o| matches!(o, PermissionOption::AllowAlways { .. })),
            (what, None) => option_of(&request.options, what),
        };
        // An ACP agent takes no answer but one of its options; without one it would hear a cancellation, which stops
        // its turn (E284).
        let index = index.ok_or(Refused::Unfit)?;
        let result = self
            .tab
            .state
            .borrow()
            .source()
            .answer_option(&request.request_id, Some(index));
        sent(result, "answering a permission request")
    }
}

/// The option of `options` the button tagged `what` stands for, but allowing always with a rule.
pub(crate) fn option_of(options: &[PermissionOption], what: u8) -> Option<usize> {
    let wanted = match what {
        ALLOW_ONCE => PermissionOption::AllowOnce,
        DENY => PermissionOption::Deny,
        DENY_ALWAYS => PermissionOption::DenyAlways,
        _ => return None,
    };
    options.iter().position(|o| *o == wanted)
}

/// Whether the agent of `tab` hears why the user refused a tool: Claude does, an ACP agent and the own one only
/// get the refusal.
pub fn hears_reasons(tab: &AgentTab) -> bool {
    !tab.agent.is_acp() && !tab.agent.is_own()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_options_that_store_a_rule_are_offered_as_rules() {
        let options = [
            PermissionOption::AllowOnce,
            PermissionOption::AllowAlways {
                suggestion: 2,
                rule: "Bash(cargo test:*)".into(),
                scope: RuleScope::Project,
            },
            PermissionOption::Deny,
            PermissionOption::AllowAlways {
                suggestion: 0,
                rule: "Read".into(),
                scope: RuleScope::Session,
            },
        ];
        assert_eq!(
            always_rules(&options),
            [
                (2, "Bash(cargo test:*)".to_string(), RuleScope::Project),
                (0, "Read".to_string(), RuleScope::Session),
            ]
        );
        assert!(always_rules(&[PermissionOption::AllowOnce, PermissionOption::Deny]).is_empty());
    }
}
