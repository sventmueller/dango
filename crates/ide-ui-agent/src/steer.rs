//! What an agent tab does on a command from outside its window, such as the iPhone companion's (E241): a message
//! sent without taking the focus, and an answer to a request that still waits.

use ide_thread::{Attachment, EntryKind, PermissionOption, UserMessage};

use super::cards::request::{ALLOW_ONCE, DENY, DENY_ALWAYS, PLAN_APPROVE, PLAN_REJECT, PLAN_REVISE};
use super::tab::AgentTab;

/// An answer to a request, given outside the tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    /// The option of a permission request at this index of its options.
    Permission(usize),
    /// Option `option` of question `question`; the answers go out once every question has one.
    Question {
        /// The question's index.
        question: u8,
        /// The option's index.
        option: u8,
    },
    /// What becomes of a plan.
    Plan(PlanReply),
}

/// What becomes of a plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanReply {
    /// It is carried out.
    Approve,
    /// The agent revises it.
    Revise,
    /// It is not carried out and the agent stops.
    Reject,
}

/// Why an answer given outside the tab did not reach the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// The request no longer waits, or never did.
    NotWaiting,
    /// The answer does not fit the request.
    Unfit,
    /// The agent cannot decline the request without stopping its turn (E284).
    NotDeclinable,
    /// The agent did not take the answer; the request still waits (E283).
    Failed,
}

/// Sends `text` with `attachments` to `tab` as the user's message without moving the keyboard focus, queued while a
/// turn runs.
pub fn send_remote(tab: &AgentTab, text: &str, attachments: Vec<Attachment>) {
    tab.dispatch(UserMessage {
        text: text.to_string(),
        attachments,
        message_id: None,
    });
}

/// The request of entry `entry` in `tab` while it waits for an answer.
fn waiting(tab: &AgentTab, entry: u64) -> Result<std::sync::Arc<ide_thread::Entry>, Refused> {
    let found = tab.entry(entry).ok_or(Refused::NotWaiting)?;
    if found.kind.waits_for_answer() {
        Ok(found)
    } else {
        Err(Refused::NotWaiting)
    }
}

/// Answers the request of entry `entry` in `tab` with `reply`, with the input the agent asked with rather than one
/// edited on the Mac (E284).
pub fn answer_request(tab: &AgentTab, entry: u64, reply: Reply) -> Result<(), Refused> {
    let found = waiting(tab, entry)?;
    let card = tab.remote_request(entry);
    match (&found.kind, reply) {
        (EntryKind::PermissionRequest(request), Reply::Permission(index)) => {
            let option = request.options.get(index).ok_or(Refused::Unfit)?;
            if tab.agent.is_acp() {
                return card.acp_permission(ALLOW_ONCE, Some(index));
            }
            #[cfg(feature = "own-agent")]
            if tab.agent.is_own() {
                return crate::own::own_permission(tab, entry, tag_of(option));
            }
            match option {
                PermissionOption::AllowAlways { suggestion, .. } => card.allow_rule(*suggestion),
                other => card.permission(tag_of(other), None),
            }
        }
        (EntryKind::Question(asked), Reply::Question { question, option }) => {
            let fits = asked
                .items
                .get(usize::from(question))
                .is_some_and(|item| usize::from(option) < item.options.len());
            if !fits {
                return Err(Refused::Unfit);
            }
            card.answer(question, option)
        }
        (EntryKind::PlanApproval(_), Reply::Plan(plan)) => card.plan(match plan {
            PlanReply::Approve => PLAN_APPROVE,
            PlanReply::Revise => PLAN_REVISE,
            PlanReply::Reject => PLAN_REJECT,
        }),
        _ => Err(Refused::Unfit),
    }
}

/// Answers the request of entry `entry` in `tab` with what the user typed, as the Mac's card takes it: a question's
/// own answer, for each of its questions still without one; a permission refused with the text as the reason; a plan
/// revised by the text as a comment.
pub fn answer_request_text(tab: &AgentTab, entry: u64, text: &str) -> Result<(), Refused> {
    let found = waiting(tab, entry)?;
    let text = text.trim();
    if text.is_empty() || !takes_text(tab, &found.kind) {
        return Err(Refused::Unfit);
    }
    let card = tab.remote_request(entry);
    match &found.kind {
        EntryKind::Question(_) => card.answer_rest(text),
        EntryKind::PermissionRequest(_) => card.deny_with(text),
        EntryKind::PlanApproval(_) => card.plan_with_comment(text),
        _ => Err(Refused::Unfit),
    }
}

/// Answers the questions of entry `entry` in `tab` with `answers`, one each in turn, as the Mac's card sends them;
/// refused when a question would stay without an answer.
pub fn answer_questions(tab: &AgentTab, entry: u64, answers: &[String]) -> Result<(), Refused> {
    let found = waiting(tab, entry)?;
    if !matches!(found.kind, EntryKind::Question(_)) {
        return Err(Refused::Unfit);
    }
    tab.remote_request(entry).answer_each(answers)
}

/// Whether [`answer_request_text`] takes a typed answer to a request of `kind` in `tab`; a permission only where the
/// agent hears why it was refused.
pub(crate) fn takes_text(tab: &AgentTab, kind: &EntryKind) -> bool {
    match kind {
        EntryKind::Question(_) | EntryKind::PlanApproval(_) => true,
        EntryKind::PermissionRequest(_) => super::requests::hears_reasons(tab),
        _ => false,
    }
}

/// Declines the request of entry `entry` in `tab` as the card's close button does: the agent hears that the user
/// declined it and its turn goes on (E284); refused where [`declinable`] says no.
pub fn decline_request(tab: &AgentTab, entry: u64) -> Result<(), Refused> {
    waiting(tab, entry)?;
    tab.remote_request(entry).decline()
}

/// Whether the agent of `tab` can decline a request of `kind` without stopping its turn, which the card's close
/// button needs (E284).
pub fn declinable(tab: &AgentTab, kind: &EntryKind) -> bool {
    declines(kind, matches!(tab.agent, crate::acp::Agent::Claude))
}

/// Whether a request of `kind` can be declined with the turn going on; `claude` when Claude asks, whose plan goes
/// back to planning when the user declines it.
pub(crate) fn declines(kind: &EntryKind, claude: bool) -> bool {
    match kind {
        // Every agent hears a declined question as its answer.
        EntryKind::Question(_) => true,
        // Refusing once goes on with the turn; refusing always would keep a rule the user did not ask for.
        EntryKind::PermissionRequest(request) => request.options.contains(&PermissionOption::Deny),
        EntryKind::PlanApproval(_) => claude,
        _ => false,
    }
}

/// How often `tab`'s session has finished since it opened (E285).
pub fn finished(tab: &AgentTab) -> u64 {
    tab.attention.finished()
}

/// The tag of the permission card's button that stands for `option`.
fn tag_of(option: &PermissionOption) -> u8 {
    match option {
        PermissionOption::AllowOnce => ALLOW_ONCE,
        PermissionOption::AllowAlways { .. } => super::cards::request::ALLOW_ALWAYS,
        PermissionOption::Deny => DENY,
        PermissionOption::DenyAlways => DENY_ALWAYS,
    }
}

/// One model or effort the tab's picker offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setting {
    /// What [`configure`] takes to choose it.
    pub id: String,
    /// What the picker calls it.
    pub label: String,
}

/// The models and efforts the tab's picker offers, and those chosen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    /// The model the session runs with.
    pub model: Option<Setting>,
    /// The reasoning effort it runs with.
    pub effort: Option<Setting>,
    /// The models offered.
    pub models: Vec<Setting>,
    /// The efforts offered.
    pub efforts: Vec<Setting>,
}

/// An entry of the model pill's menu.
struct Offer {
    setting: Setting,
    effort: bool,
    checked: bool,
    /// Picked through the model action, as an ACP agent's thought levels are.
    via_model: bool,
    tag: usize,
}

/// What the model pill of `tab` offers, read from the menu the Mac shows, so both list the same.
pub fn settings(tab: &AgentTab) -> Settings {
    let offers = offers(tab);
    let current = |effort: bool| {
        offers
            .iter()
            .find(|o| o.effort == effort && o.checked)
            .map(|o| o.setting.clone())
    };
    let model = current(false).or_else(|| {
        let id = tab.state.borrow().thread().model().map(str::to_owned)?;
        let label = super::model::model_name(&id);
        // The running model's id is the full one, an offer's often its alias, so its name finds it among them.
        let offered = offers.iter().find(|o| !o.effort && o.setting.label == label);
        Some(offered.map_or(Setting { label, id }, |o| o.setting.clone()))
    });
    let effort = current(true);
    let (efforts, models): (Vec<&Offer>, Vec<&Offer>) = offers.iter().partition(|o| o.effort);
    Settings {
        model,
        effort,
        models: models.into_iter().map(|o| o.setting.clone()).collect(),
        efforts: efforts.into_iter().map(|o| o.setting.clone()).collect(),
    }
}

/// Chooses `model` and `effort` of [`settings`] for `tab` as its model pill would; one it no longer offers is
/// ignored.
pub fn configure(tab: &AgentTab, model: Option<&str>, effort: Option<&str>) {
    for (wanted, effort) in [(model, false), (effort, true)] {
        let Some(wanted) = wanted else { continue };
        let Some(offer) = offers(tab)
            .into_iter()
            .find(|o| o.effort == effort && o.setting.id == wanted)
        else {
            continue;
        };
        if offer.effort && !offer.via_model {
            tab.menus.pick_effort(tab, offer.tag);
        } else {
            tab.menus.pick_model(tab, offer.tag);
        }
    }
    crate::host::host().thread_changed(tab);
}

/// The entries of the model pill's menu that choose something, built afresh so the menus' offer matches them.
fn offers(tab: &AgentTab) -> Vec<Offer> {
    let menu = tab.menus.model_items(tab);
    let thought = tab
        .state
        .borrow()
        .acp_caps()
        .and_then(|caps| caps.thought_level().map(|option| format!("{}\u{1f}", option.id)));
    let offered = tab.menus.offered();
    menu.itemArray()
        .iter()
        .filter(|item| !item.isSeparatorItem() && item.isEnabled())
        .filter_map(|item| {
            let tag = usize::try_from(item.tag()).ok()?;
            let via_model = item.action() == Some(objc2::sel!(ideAgentPickModel:));
            let id = if via_model {
                offered.models.get(tag)?
            } else {
                offered.efforts.get(tag)?
            };
            let effort = !via_model || thought.as_ref().is_some_and(|prefix| id.starts_with(prefix));
            Some(Offer {
                setting: Setting {
                    id: id.clone(),
                    label: item.title().to_string(),
                },
                effort,
                checked: item.state() == objc2_app_kit::NSControlStateValueOn,
                via_model: via_model && effort,
                tag,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use ide_thread::{PermissionRequest, PlanApproval, Question, RequestState};

    use super::*;

    fn permission(options: Vec<PermissionOption>) -> EntryKind {
        EntryKind::PermissionRequest(PermissionRequest {
            request_id: "r".into(),
            tool_call: None,
            tool_name: "Bash".into(),
            title: None,
            description: None,
            reason: None,
            blocked_path: None,
            input: serde_json::Value::Null,
            options,
            default_to_no: false,
            state: RequestState::Pending,
        })
    }

    #[test]
    fn only_what_the_agent_declines_with_the_turn_going_on_is_declinable() {
        let question = EntryKind::Question(Question {
            request_id: Some("q".into()),
            tool_call: "t".into(),
            items: Vec::new(),
            state: RequestState::Pending,
        });
        assert!(declines(&question, false));
        assert!(declines(
            &permission(vec![PermissionOption::AllowOnce, PermissionOption::Deny]),
            false
        ));
        assert!(
            !declines(&permission(vec![PermissionOption::AllowOnce]), false),
            "without a refusing option the agent would hear a cancellation"
        );
        assert!(
            !declines(
                &permission(vec![PermissionOption::AllowOnce, PermissionOption::DenyAlways]),
                false
            ),
            "refusing always keeps a rule nobody asked for"
        );
        let plan = EntryKind::PlanApproval(PlanApproval {
            request_id: Some("p".into()),
            tool_call: "t".into(),
            plan: "1. a".into(),
            state: RequestState::Pending,
        });
        assert!(declines(&plan, true), "Claude goes on planning");
        assert!(!declines(&plan, false));
    }
}
