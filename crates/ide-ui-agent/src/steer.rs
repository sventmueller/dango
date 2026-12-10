//! What an agent tab does on a command from outside its window, such as the iPhone companion's (E241): a message
//! sent without taking the focus, and an answer to a request that still waits.

use ide_thread::{Attachment, EntryKind, PermissionOption, UserMessage};

use super::cards::request::{ALLOW_ONCE, DENY, PLAN_APPROVE, PLAN_REJECT, PLAN_REVISE};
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

/// Sends `text` with `attachments` to `tab` as the user's message without moving the keyboard focus, queued while a
/// turn runs.
pub fn send_remote(tab: &AgentTab, text: &str, attachments: Vec<Attachment>) {
    tab.dispatch(UserMessage {
        text: text.to_string(),
        attachments,
        message_id: None,
    });
}

/// Answers the request of entry `entry` in `tab` with `reply`; false when it no longer waits or `reply` does not fit it.
pub fn answer_request(tab: &AgentTab, entry: u64, reply: Reply) -> bool {
    let Some(found) = tab.entry(entry) else {
        return false;
    };
    if !found.kind.waits_for_answer() {
        return false;
    }
    let card = tab.request(entry);
    match (&found.kind, reply) {
        (EntryKind::PermissionRequest(request), Reply::Permission(index)) => {
            let Some(option) = request.options.get(index) else {
                return false;
            };
            if tab.agent.is_acp() {
                card.acp_permission(ALLOW_ONCE, Some(index));
                return true;
            }
            #[cfg(feature = "own-agent")]
            if tab.agent.is_own() {
                crate::own::own_permission(tab, entry, tag_of(option));
                return true;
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
                return false;
            }
            card.answer(question, option);
        }
        (EntryKind::PlanApproval(_), Reply::Plan(plan)) => card.plan(match plan {
            PlanReply::Approve => PLAN_APPROVE,
            PlanReply::Revise => PLAN_REVISE,
            PlanReply::Reject => PLAN_REJECT,
        }),
        _ => return false,
    }
    true
}

/// Answers the request of entry `entry` in `tab` with what the user typed, as the Mac's card takes it: a question's
/// own answer, for each of its questions still without one; a permission refused with the text as the reason; a plan
/// revised by the text as a comment. False when it no longer waits or [`takes_text`] says no.
pub fn answer_request_text(tab: &AgentTab, entry: u64, text: &str) -> bool {
    let Some(found) = tab.entry(entry) else {
        return false;
    };
    let text = text.trim();
    if text.is_empty() || !found.kind.waits_for_answer() || !takes_text(tab, &found.kind) {
        return false;
    }
    let card = tab.request(entry);
    match &found.kind {
        EntryKind::Question(_) => card.answer_rest(text),
        EntryKind::PermissionRequest(_) => card.deny_with(text),
        EntryKind::PlanApproval(_) => {
            card.plan_with_comment(text);
            true
        }
        _ => false,
    }
}

/// Answers the questions of entry `entry` in `tab` with `answers`, one each in turn, as the Mac's card sends them;
/// false when they no longer wait or a question would stay without an answer.
pub fn answer_questions(tab: &AgentTab, entry: u64, answers: &[String]) -> bool {
    let waits = tab
        .entry(entry)
        .is_some_and(|found| matches!(found.kind, EntryKind::Question(_)) && found.kind.waits_for_answer());
    waits && tab.request(entry).answer_each(answers)
}

/// Whether [`answer_text`] takes a typed answer to a request of `kind` in `tab`; a permission only where the agent
/// hears why it was refused.
pub(crate) fn takes_text(tab: &AgentTab, kind: &EntryKind) -> bool {
    match kind {
        EntryKind::Question(_) | EntryKind::PlanApproval(_) => true,
        EntryKind::PermissionRequest(_) => super::requests::hears_reasons(tab),
        _ => false,
    }
}

/// Cancels the question of entry `entry` in `tab` as Esc does in Claude Code: the agent hears that the user declined
/// it, and the turn stops. False when no question waits there.
pub fn cancel_question(tab: &AgentTab, entry: u64) -> bool {
    let waits = tab
        .entry(entry)
        .is_some_and(|found| matches!(found.kind, EntryKind::Question(_)) && found.kind.waits_for_answer());
    if !waits {
        return false;
    }
    tab.request(entry).decline();
    tab.stop_turn(super::Stop::Remote);
    true
}

/// The tag of the permission card's button that stands for `option`.
fn tag_of(option: &PermissionOption) -> u8 {
    match option {
        PermissionOption::AllowOnce => ALLOW_ONCE,
        PermissionOption::AllowAlways { .. } => super::cards::request::ALLOW_ALWAYS,
        PermissionOption::Deny => DENY,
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
