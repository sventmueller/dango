//! What the user answers in an agent tab's cards: permissions and their rules, questions, plans, and the background tasks a turn started.

use ide_session::{PermissionAnswer, PlanAnswer};
use ide_thread::{Answer, EntryKind, PermissionOption, RequestState, RuleScope};
use ide_ui_common::alert::Alert;
use objc2::rc::Retained;
use objc2::sel;
use objc2_app_kit::{NSMenu, NSView};
use splat_i18n::{t, tf};

use super::actions::pop_up;
use super::cards::pack;
use super::cards::request::{ALLOW_ALWAYS, ALLOW_ONCE, DENY, PLAN_APPROVE, PLAN_REJECT, edited_input, scope_name};
use super::tab::AgentTab;

/// What the model is told when the user refuses a tool; for the model, so not translated.
const DENIED: &str = "The user denied this tool call.";
/// What the model is told of a question the user cancelled; for the model, so not translated.
const DECLINED: &str = "The user declined to answer this question.";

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
}

impl AgentTab {
    /// The card of entry `id`, to answer.
    pub(crate) fn request(&self, id: u64) -> RequestCard<'_> {
        RequestCard { tab: self, id }
    }

    /// Stops a subagent or background task by its task id.
    pub fn stop_task(&self, task: &str) {
        self.state.borrow().source().stop_task(task);
    }
}

impl RequestCard<'_> {
    /// Answers the permission request of entry `id` with the button tagged `what`, offering the rules at `view` when
    /// several would allow it always.
    pub(crate) fn permission(&self, what: u8, view: Option<&NSView>) {
        let id = self.id;
        let several_rules = || {
            self.tab.entry(id).is_some_and(|e| match &e.kind {
                EntryKind::PermissionRequest(r) => {
                    r.options
                        .iter()
                        .filter(|o| matches!(o, PermissionOption::AllowAlways { .. }))
                        .count()
                        > 1
                }
                _ => false,
            })
        };
        if self.tab.agent.is_acp() && !(what == ALLOW_ALWAYS && several_rules()) {
            return self.acp_permission(what, None);
        }
        #[cfg(feature = "own-agent")]
        if self.tab.agent.is_own() {
            return crate::own::own_permission(self.tab, id, what);
        }
        let Some(entry) = self.tab.entry(id) else { return };
        let EntryKind::PermissionRequest(request) = &entry.kind else {
            return;
        };
        if request.state != RequestState::Pending {
            return;
        }
        let answer = match what {
            ALLOW_ONCE => {
                let Some(input) = self.edited(&request.tool_name, &request.input) else {
                    return;
                };
                PermissionAnswer::Allow {
                    updated_input: Some(input).filter(|i| *i != request.input),
                    always: Vec::new(),
                }
            }
            ALLOW_ALWAYS => {
                let rules = always_rules(&request.options);
                if rules.len() > 1 {
                    if let Some(view) = view {
                        pop_up(&self.rule_items(entry.id, &rules), view);
                    }
                    return;
                }
                let Some((suggestion, _, _)) = rules.first() else {
                    return;
                };
                return self.allow_rule(*suggestion);
            }
            DENY => PermissionAnswer::Deny {
                message: DENIED.to_string(),
                interrupt: false,
            },
            _ => return,
        };
        self.settle(&request.request_id, answer);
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
    pub(crate) fn allow_rule(&self, suggestion: usize) {
        let id = self.id;
        if self.tab.agent.is_acp() {
            return self.acp_permission(ALLOW_ALWAYS, Some(suggestion));
        }
        let Some(entry) = self.tab.entry(id) else { return };
        let EntryKind::PermissionRequest(request) = &entry.kind else {
            return;
        };
        let Some(input) = self.edited(&request.tool_name, &request.input) else {
            return;
        };
        let answer = PermissionAnswer::Allow {
            updated_input: Some(input).filter(|i| *i != request.input),
            always: vec![suggestion],
        };
        crate::host::host().remember_claude_rules(self.tab.cwd());
        self.settle(&request.request_id, answer);
    }

    pub(super) fn settle(&self, request: &str, answer: PermissionAnswer) {
        let id = self.id;
        let result = self.tab.state.borrow().source().answer(request, answer);
        if let Err(error) = result {
            ide_core::diag::report("answering a permission request", &error);
        }
        self.tab.timeline().inputs().borrow_mut().forget(id);
    }

    /// The input as the user edited it; `None`, after telling them, when the edit is not valid.
    fn edited(&self, tool: &str, original: &serde_json::Value) -> Option<serde_json::Value> {
        let id = self.id;
        let text = self.tab.timeline().inputs().borrow().editor_text(id);
        let Some(text) = text else {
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

    /// Option `option` of question `question` of request `id`; sent once every question has an answer.
    pub(crate) fn answer(&self, question: u8, option: u8) {
        let id = self.id;
        let Some(entry) = self.tab.entry(id) else { return };
        let EntryKind::Question(asked) = &entry.kind else {
            return;
        };
        let Some(label) = asked
            .items
            .get(usize::from(question))
            .and_then(|i| i.options.get(usize::from(option)))
            .map(|o| o.label.clone())
        else {
            return;
        };
        self.tab
            .timeline()
            .inputs()
            .borrow_mut()
            .chosen
            .insert((id, question), label);
        self.send_answers();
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
        if !self.send_answers() {
            objc2_app_kit::NSBeep();
        }
    }

    /// Answers every question of request `id` that has no answer yet with `text`, and sends the answers.
    pub(crate) fn answer_rest(&self, text: &str) -> bool {
        let id = self.id;
        let Some(entry) = self.tab.entry(id) else { return false };
        let EntryKind::Question(asked) = &entry.kind else {
            return false;
        };
        {
            let mut inputs = self.tab.timeline().inputs().borrow_mut();
            for question in (0..asked.items.len()).filter_map(|n| u8::try_from(n).ok()) {
                inputs.chosen.entry((id, question)).or_insert_with(|| text.to_owned());
            }
        }
        self.send_answers()
    }

    /// Answers the questions of request `id` with `answers`, one each in turn, and sends them; false unless every
    /// question has one.
    pub(crate) fn answer_each(&self, answers: &[String]) -> bool {
        let id = self.id;
        let Some(entry) = self.tab.entry(id) else { return false };
        let EntryKind::Question(asked) = &entry.kind else {
            return false;
        };
        if answers.len() != asked.items.len() || answers.iter().any(|a| a.trim().is_empty()) {
            return false;
        }
        {
            let mut inputs = self.tab.timeline().inputs().borrow_mut();
            for (question, answer) in answers.iter().enumerate() {
                let Ok(question) = u8::try_from(question) else {
                    return false;
                };
                inputs.chosen.insert((id, question), answer.trim().to_owned());
            }
        }
        self.send_answers()
    }

    /// Answers every question of request `id` as declined, whatever was chosen for it so far.
    pub(crate) fn decline(&self) -> bool {
        let id = self.id;
        let Some(entry) = self.tab.entry(id) else { return false };
        let EntryKind::Question(asked) = &entry.kind else {
            return false;
        };
        let Some(request) = asked.request_id.clone() else {
            return false;
        };
        let answers = (asked.items.iter())
            .map(|item| Answer {
                question: item.question.clone(),
                answer: DECLINED.to_owned(),
            })
            .collect();
        let result = self.tab.state.borrow().source().answer_questions(&request, answers);
        self.tab.timeline().inputs().borrow_mut().forget(id);
        match result {
            Ok(()) => true,
            Err(error) => {
                ide_core::diag::report("declining a question", &error);
                false
            }
        }
    }

    /// Refuses permission request `id`, telling the agent `reason`; false where the agent would not hear it.
    pub(crate) fn deny_with(&self, reason: &str) -> bool {
        if !hears_reasons(self.tab) {
            return false;
        }
        let Some(entry) = self.tab.entry(self.id) else {
            return false;
        };
        let EntryKind::PermissionRequest(request) = &entry.kind else {
            return false;
        };
        if request.state != RequestState::Pending {
            return false;
        }
        let answer = PermissionAnswer::Deny {
            message: format!("{DENIED} They said: {reason}"),
            interrupt: false,
        };
        self.settle(&request.request_id, answer);
        true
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

    /// Sends the answers of request `id` once every question has one; false while one is still missing.
    fn send_answers(&self) -> bool {
        let id = self.id;
        let Some(entry) = self.tab.entry(id) else { return false };
        let EntryKind::Question(asked) = &entry.kind else {
            return false;
        };
        let Some(request) = asked.request_id.clone() else {
            return false;
        };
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
            return false;
        };
        let result = self.tab.state.borrow().source().answer_questions(&request, answers);
        if let Err(error) = result {
            ide_core::diag::report("answering a question", &error);
        }
        self.tab.timeline().inputs().borrow_mut().forget(id);
        true
    }

    /// Answers plan `id` as its button `what` says: approve, revise with the comment, or reject.
    pub(crate) fn plan(&self, what: u8) {
        let answer = match what {
            PLAN_APPROVE => PlanAnswer::Approve,
            PLAN_REJECT => PlanAnswer::Reject,
            _ => PlanAnswer::Revise(crate::plan::plan_feedback(self.tab, self.id)),
        };
        self.answer_plan(answer);
    }

    /// Has the agent revise plan `id` by `comment`, after the comments written in its card.
    pub(crate) fn plan_with_comment(&self, comment: &str) {
        let feedback = match crate::plan::plan_feedback(self.tab, self.id) {
            Some(notes) => format!("{notes}\n\n{comment}"),
            None => comment.to_owned(),
        };
        self.answer_plan(PlanAnswer::Revise(Some(feedback)));
    }

    fn answer_plan(&self, answer: PlanAnswer) {
        let id = self.id;
        let Some(entry) = self.tab.entry(id) else { return };
        let EntryKind::PlanApproval(plan) = &entry.kind else {
            return;
        };
        let Some(request) = plan.request_id.clone() else { return };
        if let Some(state) = self.tab.agents() {
            super::plan::close_comment(&state);
        }
        let approved = answer == PlanAnswer::Approve;
        let result = self.tab.state.borrow_mut().answer_plan(&request, answer);
        if approved && result.is_ok() {
            self.tab.plan_plus.approved(self.tab);
        }
        match result {
            Ok(changes) if !changes.is_empty() => {
                let snapshot = self.tab.state.borrow().source().snapshot();
                if let Some(snapshot) = snapshot {
                    self.tab.absorb(snapshot, &changes);
                }
            }
            Ok(_) => {}
            Err(error) => ide_core::diag::report("answering a plan", &error),
        }
        self.tab.timeline().inputs().borrow_mut().forget(id);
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
    /// always (the rule `rule`, when given), refusing.
    pub(super) fn acp_permission(&self, what: u8, rule: Option<usize>) {
        let id = self.id;
        let Some(entry) = self.tab.entry(id) else { return };
        let EntryKind::PermissionRequest(request) = &entry.kind else {
            return;
        };
        if request.state != RequestState::Pending {
            return;
        }
        let index = match (what, rule) {
            (_, Some(rule)) => Some(rule),
            (ALLOW_ONCE, None) => request.options.iter().position(|o| *o == PermissionOption::AllowOnce),
            (ALLOW_ALWAYS, None) => request
                .options
                .iter()
                .position(|o| matches!(o, PermissionOption::AllowAlways { .. })),
            _ => request.options.iter().position(|o| *o == PermissionOption::Deny),
        };
        let result = self
            .tab
            .state
            .borrow()
            .source()
            .answer_option(&request.request_id, index);
        if let Err(error) = result {
            ide_core::diag::report("answering a permission request", &error);
        }
    }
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
