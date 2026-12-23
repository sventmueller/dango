//! What an agent tab does on a command from outside its window, such as the iPhone companion's (E241): a message
//! sent without taking the focus, and an answer to a request that still waits.

use ide_core::explain::Explained;
use ide_thread::{Attachment, EntryKind, PermissionOption, UserMessage};
use splat_i18n::{t, tf};

use super::cards::request::{ALLOW_ONCE, DENY, DENY_ALWAYS, PLAN_APPROVE, PLAN_REJECT, PLAN_REVISE};
use super::tab::AgentTab;

/// An answer to a request, given outside the tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    /// The option of a permission request at this index of its options.
    Permission(usize),
    /// Option `option` of question `question`; the answers go out once every question has one.
    Question { question: u8, option: u8 },
    /// What becomes of a plan.
    Plan(PlanReply),
}

/// What becomes of a plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanReply {
    Approve,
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
/// turn runs or the session starts; `command` is the iPhone's command that sent it, which the message's line names
/// (E409). `done` hears on the main thread once it is settled: queued, or gone out; refused, with why, when the
/// session failed or ended or the message did not go out (E408); unclear when its registry did not answer in time
/// (E412), which a server in another process may say only later (E430).
pub fn send_remote_then(
    tab: &AgentTab,
    text: &str,
    attachments: Vec<Attachment>,
    command: Option<&str>,
    done: impl FnOnce(Result<(), crate::Unsent>) + 'static,
) {
    if let Some(why) = refusal(tab) {
        return done(Err(why.into()));
    }
    let message = UserMessage {
        text: text.to_string(),
        attachments,
        message_id: None,
        actor: None,
    };
    {
        let mut state = tab.state.borrow_mut();
        (state.commands_mut()).dispatching(command, crate::model::commands::Owed::new(done));
    }
    crate::sending::dispatch(tab, message);
    let queued = tab.state.borrow_mut().commands_mut().dispatched();
    if let Some(owed) = queued {
        owed.pay(Ok(()));
    }
}

/// Why `tab` takes no message now: its session failed to start or ended, and nothing starts it again.
fn refusal(tab: &AgentTab) -> Option<Explained> {
    let state = tab.state.borrow();
    if let Some(problem) = state.problem() {
        let why = problem.words().filter(|words| !words.is_empty()).map_or_else(
            || t("Die Sitzung läuft nicht.").to_owned(),
            |words| tf("Die Sitzung ist nicht gestartet: {}", &[words]),
        );
        return Some(Explained(why));
    }
    let source = state.source();
    let starts = !tab.is_driven() && (source.starting().is_some() || tab.parking.waits());
    (!source.is_live() && !starts).then(|| Explained(t("Die Sitzung ist beendet.").to_owned()))
}

/// The iPhone's command that sent each message of `tab` that came from it, by the message's id in the thread (E409).
pub fn prompt_commands(tab: &AgentTab) -> Vec<(String, String)> {
    let state = tab.state.borrow();
    (state.commands().all())
        .map(|(id, command)| (id.to_owned(), command.to_owned()))
        .collect()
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

/// Has `heard` learn whether the agent took the next answer to the request of entry `entry` in `tab`, where the tab's
/// session in the registry tells it, if need be after the answering call returned (E283, E430); nothing tells where
/// the session runs in the tab or the answer takes another way.
pub fn hear_answer(tab: &AgentTab, entry: u64, heard: impl FnOnce(Result<(), crate::Unsent>) + 'static) {
    let Ok(found) = waiting(tab, entry) else {
        return;
    };
    let request = match &found.kind {
        EntryKind::PermissionRequest(asked) => Some(asked.request_id.as_str()),
        EntryKind::Question(asked) => asked.request_id.as_deref(),
        EntryKind::PlanApproval(asked) => asked.request_id.as_deref(),
        _ => None,
    };
    let state = tab.state.borrow();
    let source = state.source();
    let (Some(request), Some(driven)) = (request, source.tab_session().or_else(|| source.driven())) else {
        return;
    };
    driven.on_answered(request, Box::new(heard));
}

/// Answers the request of entry `entry` in `tab` with `reply`, with the input the agent asked with rather than one
/// edited on the Mac (E284).
pub fn answer_request(tab: &AgentTab, entry: u64, reply: Reply) -> Result<(), Refused> {
    let found = waiting(tab, entry)?;
    let card = tab.remote_request(entry);
    match (&found.kind, reply) {
        (EntryKind::PermissionRequest(request), Reply::Permission(index)) => {
            let option = request.options.get(index).ok_or(Refused::Unfit)?;
            let tag = tag_of(option).ok_or(Refused::Unfit)?;
            if tab.identity.agent().is_acp() {
                return card.acp_permission(ALLOW_ONCE, Some(index));
            }
            #[cfg(feature = "own-agent")]
            if tab.identity.agent().is_own() {
                return crate::own::own_permission(tab, entry, tag);
            }
            match option {
                PermissionOption::AllowAlways { suggestion, .. } => card.allow_rule(*suggestion),
                _ => card.permission(tag, None),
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
    declines(kind, matches!(tab.identity.agent(), crate::acp::Agent::Claude))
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

/// How often `tab`'s session has finished since it opened; only this crate decides when a session counts as
/// finished (E285).
pub fn finished(tab: &AgentTab) -> u64 {
    tab.attention.finished()
}

/// The tag of the permission card's button that stands for `option`; none for one this version cannot read.
fn tag_of(option: &PermissionOption) -> Option<u8> {
    Some(match option {
        PermissionOption::AllowOnce => ALLOW_ONCE,
        PermissionOption::AllowAlways { .. } => super::cards::request::ALLOW_ALWAYS,
        PermissionOption::Deny => DENY,
        PermissionOption::DenyAlways => DENY_ALWAYS,
        PermissionOption::Unknown(_) => return None,
    })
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
    pub models: Vec<Setting>,
    pub efforts: Vec<Setting>,
    /// The permission modes the mode pill offers, empty for an order's session.
    pub modes: Vec<ide_session::modes::Mode>,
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
    Settings {
        modes: modes(tab),
        ..settings_of(&offers(tab), || {
            // The model pill falls back to the pick as well, so the iPhone names a model whenever the Mac does (E407).
            let state = tab.state.borrow();
            let running = state.thread().model().or_else(|| state.picks().model());
            running.map(str::to_owned)
        })
    }
}

/// The modes the mode pill of `tab` offers, with the one it runs in checked; none for an order's session, which takes
/// its mode from the order.
pub fn modes(tab: &AgentTab) -> Vec<ide_session::modes::Mode> {
    if tab.is_driven() {
        return Vec::new();
    }
    if tab.identity.agent().is_acp() {
        let caps = tab.state.borrow().acp_caps().cloned().unwrap_or_default();
        return ide_session::modes::reported(tab.identity.agent().id(), &caps);
    }
    #[cfg(feature = "own-agent")]
    if tab.identity.agent().is_own() {
        return crate::own::own_modes(tab);
    }
    let current = tab.state.borrow().mode_id();
    ide_session::modes::claude(&current, true)
}

/// Has `tab` run in mode `id` of [`modes`] as its mode pill would, remembered for new threads (E27); a refusal of the
/// agent shows in the thread's state, not on this Mac (E400).
pub fn set_mode(tab: &AgentTab, id: &str) -> Result<(), &'static str> {
    if !ide_session::modes::offers(&modes(tab), id) {
        return Err(splat_i18n::t("Der Thread bietet diesen Modus nicht an."));
    }
    tab.menus.mode_items(tab);
    let index = tab.menus.offered().modes.iter().position(|offered| offered == id);
    let index = index.ok_or(splat_i18n::t("Der Thread bietet diesen Modus nicht an."))?;
    tab.menus.pick_mode_from(tab, index, false);
    crate::host::host().thread_changed(tab);
    Ok(())
}

/// The settings `offers` stand for, with the model the session runs, read by `running`, when no offer is checked.
fn settings_of(offers: &[Offer], running: impl FnOnce() -> Option<String>) -> Settings {
    let current = |effort: bool| {
        offers
            .iter()
            .find(|o| o.effort == effort && o.checked)
            .map(|o| o.setting.clone())
    };
    let model = current(false).or_else(|| {
        let id = running()?;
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
        modes: Vec::new(),
    }
}

/// Chooses `model` and `effort` of [`settings`] for `tab` as its model pill would; one it no longer offers is
/// ignored.
pub fn configure(tab: &AgentTab, model: Option<&str>, effort: Option<&str>) {
    for (wanted, effort) in [(model, false), (effort, true)] {
        let Some(wanted) = wanted else { continue };
        let Some(offer) = offered(offers(tab), wanted, effort) else {
            continue;
        };
        if offer.picks_effort() {
            tab.menus.pick_effort(tab, offer.tag);
        } else {
            tab.menus.pick_model(tab, offer.tag);
        }
    }
    crate::host::host().thread_changed(tab);
}

/// The offer among `offers` that chooses `wanted`, a model or with `effort` an effort.
fn offered(offers: Vec<Offer>, wanted: &str, effort: bool) -> Option<Offer> {
    offers
        .into_iter()
        .find(|o| o.effort == effort && o.setting.id == wanted)
}

impl Offer {
    /// Whether the menus' effort action picks it rather than their model action.
    fn picks_effort(&self) -> bool {
        self.effort && !self.via_model
    }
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
mod tests;
