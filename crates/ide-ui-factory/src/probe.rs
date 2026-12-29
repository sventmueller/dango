//! The self-test's one way into the Leitstand's views: what a window's panel, tabs and dialog show, as plain data, and
//! the clicks and typing it does there. The files' `selftest_probe` modules behind it stay private to the crate.

use std::rc::Rc;

use ide_ui_common::workspace_host::{Tabs, Workspace};

use crate::state::State;

pub fn panel(window: Workspace, state: &Rc<State>) -> Option<PanelSeen> {
    state.panels.of(window).map(|panel| panel.seen())
}

/// What each row of the Leitstand panel of `window` shows, its view made as scrolling it into sight does.
pub fn panel_rows(window: Workspace, state: &Rc<State>) -> Option<Vec<PanelRowSeen>> {
    state.panels.of(window).map(|panel| panel.rows_seen())
}

/// The draft tab of `window` most recently opened, while it has one.
fn draft_tab(window: Workspace, state: &Rc<State>) -> Option<objc2::rc::Retained<crate::draft::DraftTab>> {
    state
        .drafts
        .live()
        .into_iter()
        .rev()
        .find(|tab| tab.window_of() == window)
}

/// What the draft tab of `window` most recently opened shows.
pub fn draft(window: Workspace, state: &Rc<State>) -> Option<DraftSeen> {
    draft_tab(window, state).map(|tab| tab.seen())
}

/// Fills the fields of the draft tab of `window` with `typed`, as the user types; whether it has one.
pub fn type_into_draft(window: Workspace, state: &Rc<State>, typed: &DraftTyped) -> bool {
    draft_tab(window, state).inspect(|tab| tab.type_in(typed)).is_some()
}

/// Clicks `control` of the draft tab of `window`; whether it has one with that control enabled.
pub fn press_draft(window: Workspace, state: &Rc<State>, control: DraftControl) -> bool {
    draft_tab(window, state).is_some_and(|tab| tab.press(control))
}

/// Opens the sheet that chooses the services of the draft tab of `window`, with `offer` as what the server has.
pub fn offer_services(window: Workspace, state: &Rc<State>, offer: crate::services::Offer) -> bool {
    draft_tab(window, state)
        .inspect(|tab| tab.answer_offer(offer))
        .is_some()
}

/// The sheet that chooses the services of the draft tab of `window`, while it is open.
pub fn services_sheet(window: Workspace, state: &Rc<State>) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
    draft_tab(window, state)?.services_window()
}

/// Ticks the actions `names` in that sheet and takes the choice; whether it could.
pub fn choose_services(window: Workspace, state: &Rc<State>, names: &[&str]) -> bool {
    draft_tab(window, state).is_some_and(|tab| tab.choose_actions(names))
}

/// Takes every file out of the draft tab of `window`, as removing their chips does; whether it has one.
pub fn forget_draft_files(window: Workspace, state: &Rc<State>) -> bool {
    draft_tab(window, state).inspect(|tab| tab.forget_files()).is_some()
}

/// Hands `pasteboard` to the description of the draft tab of `window`, as dropping or pasting does; whether it took
/// anything.
pub fn drop_on_draft(window: Workspace, state: &Rc<State>, pasteboard: &objc2_app_kit::NSPasteboard) -> bool {
    draft_tab(window, state).is_some_and(|tab| tab.drop_pasteboard(pasteboard))
}

/// What the Leitstand tab of `window` shows, while it has one.
pub fn board(window: Workspace, state: &Rc<State>) -> Option<BoardSeen> {
    let tab = window.tab_with_key(crate::board::TAB_KEY)?;
    state
        .boards
        .live()
        .into_iter()
        .find(|board| board.tab() == Some(tab))
        .map(|board| board.seen())
}

/// Opens the figures' section of the Leitstand tab of `window`; whether the window has the tab.
pub fn open_metrics(window: Workspace, state: &Rc<State>) -> bool {
    let Some(tab) = window.tab_with_key(crate::board::TAB_KEY) else {
        return false;
    };
    let board = state.boards.live().into_iter().find(|board| board.tab() == Some(tab));
    board.inspect(|board| board.open_metrics()).is_some()
}

/// What the tab of the order `order` in `window` shows, while the window has it.
pub fn order(window: Workspace, state: &Rc<State>, order: &ide_factory::OrderId) -> Option<OrderSeen> {
    let key = crate::order::tab_key(order);
    let tab = window.tab_with_key(&key)?;
    state
        .orders
        .live()
        .into_iter()
        .find(|order_tab| order_tab.tab() == Some(tab))
        .map(|order_tab| order_tab.seen())
}

/// Answers the request the order `order` waits on with `text` from its tab in `window`, as the card's field and
/// "Antwort senden" do; whether the tab shows the field.
pub fn answer_order(window: Workspace, state: &Rc<State>, order: &ide_factory::OrderId, text: &str) -> bool {
    let key = crate::order::tab_key(order);
    let Some(tab) = window.tab_with_key(&key) else {
        return false;
    };
    state
        .orders
        .live()
        .into_iter()
        .find(|order_tab| order_tab.tab() == Some(tab))
        .is_some_and(|order_tab| order_tab.answer_with(text))
}

/// Allows or refuses the permission request the order `order` waits on from its tab in `window`, as "Erlauben" and
/// "Ablehnen" do; whether the tab shows them.
pub fn decide_order(window: Workspace, state: &Rc<State>, order: &ide_factory::OrderId, allow: bool) -> bool {
    let key = crate::order::tab_key(order);
    let Some(tab) = window.tab_with_key(&key) else {
        return false;
    };
    state
        .orders
        .live()
        .into_iter()
        .find(|order_tab| order_tab.tab() == Some(tab))
        .is_some_and(|order_tab| order_tab.decide_with(allow))
}

/// Runs `command` in the tab of the order `order` in `window` as its button does; whether the window has the tab.
pub fn press_order(
    window: Workspace,
    state: &Rc<State>,
    order: &ide_factory::OrderId,
    command: crate::model::detail::Command,
) -> bool {
    let key = crate::order::tab_key(order);
    let Some(tab) = window.tab_with_key(&key) else {
        return false;
    };
    state
        .orders
        .live()
        .into_iter()
        .find(|order_tab| order_tab.tab() == Some(tab))
        .inspect(|order_tab| order_tab.press(command))
        .is_some()
}

fn order_tab(
    window: Workspace,
    state: &Rc<State>,
    order: &ide_factory::OrderId,
) -> Option<objc2::rc::Retained<crate::order::OrderTab>> {
    let tab = window.tab_with_key(&crate::order::tab_key(order))?;
    state
        .orders
        .live()
        .into_iter()
        .find(|order_tab| order_tab.tab() == Some(tab))
        .inspect(|order_tab| order_tab.read_if_stale())
}

/// The files of the review in the tab of the order `order` in `window`, once the review shows.
pub fn review(
    window: Workspace,
    state: &Rc<State>,
    order: &ide_factory::OrderId,
) -> Option<Vec<ide_ui_git::review::ProbeFile>> {
    order_tab(window, state, order).map(|tab| tab.review().probe_files())
}

/// Clicks the checkbox of the hunk `id` in the review of the order `order`; whether it was there and enabled.
pub fn toggle_hunk(window: Workspace, state: &Rc<State>, order: &ide_factory::OrderId, id: &str) -> bool {
    order_tab(window, state, order).is_some_and(|tab| tab.review().probe_click_hunk(id))
}

/// Clicks "Durchgesehen" of the file `path` in the review of the order `order`; whether it was there and enabled.
pub fn view_file(window: Workspace, state: &Rc<State>, order: &ide_factory::OrderId, path: &std::path::Path) -> bool {
    order_tab(window, state, order).is_some_and(|tab| tab.review().probe_click_viewed(path))
}

/// Opens the hunk `id` in the review of the order `order` as an editable excerpt; whether one opened.
pub fn open_excerpt(window: Workspace, state: &Rc<State>, order: &ide_factory::OrderId, id: &str) -> bool {
    order_tab(window, state, order).is_some_and(|tab| tab.review().probe_open_excerpt(id))
}

/// Closes the excerpt of the hunk `id` in the review of the order `order`; whether it closed at once.
pub fn close_excerpt(window: Workspace, state: &Rc<State>, order: &ide_factory::OrderId, id: &str) -> bool {
    order_tab(window, state, order).is_some_and(|tab| tab.review().probe_close_excerpt(id))
}

/// What the split of the order `order` asks in its tab: the planner's questions, the choices of the proposed parts and
/// the lines of a parent's sub-orders.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanSeen {
    pub questions: Vec<String>,
    /// The proposed parts as their fields read.
    pub parts: Vec<crate::model::detail::PartChoice>,
    /// A parent's sub-orders, a line each.
    pub children: Vec<String>,
}

/// The split of the order `order` as its tab in `window` shows it.
pub fn plan(window: Workspace, state: &Rc<State>, order: &ide_factory::OrderId) -> Option<PlanSeen> {
    let tab = order_tab(window, state, order)?;
    let parts = tab.part_choices();
    let detail = tab.detail()?;
    Some(PlanSeen {
        questions: detail.questions().to_vec(),
        parts,
        children: detail
            .children()
            .iter()
            .map(crate::model::detail::Child::line)
            .collect(),
    })
}

/// Types `answers` into the tab of the order `order` and presses "Antworten senden"; whether it asks as many.
pub fn answer_questions(
    window: Workspace,
    state: &Rc<State>,
    order: &ide_factory::OrderId,
    answers: &[String],
) -> bool {
    order_tab(window, state, order).is_some_and(|tab| {
        let typed = tab.type_answers(answers);
        if typed {
            tab.answer_questions();
        }
        typed
    })
}

/// Sets `choices` on the proposed parts in the tab of the order `order` and presses "Teilaufträge anlegen"; whether
/// a split waited with as many parts.
pub fn approve_split(
    window: Workspace,
    state: &Rc<State>,
    order: &ide_factory::OrderId,
    choices: &[crate::model::detail::PartChoice],
) -> bool {
    order_tab(window, state, order).is_some_and(|tab| tab.choose_parts(choices) && tab.approve_split())
}

/// The dialog "Software Factory für <Ordner>" open on `window`.
fn project_sheet(window: Workspace, state: &Rc<State>) -> Option<objc2::rc::Retained<crate::project::ProjectSheet>> {
    state
        .projects
        .live()
        .into_iter()
        .find(|sheet| sheet.window() == window && sheet.open_now())
}

/// What each row of the dialog "Software Factory für <Ordner>" on `window` shows, while it is open.
pub fn project(window: Workspace, state: &Rc<State>) -> Option<Vec<ProjectRowSeen>> {
    project_sheet(window, state).map(|sheet| sheet.seen())
}

/// Presses "Auf Vorgabe zurücksetzen" of `value` in the dialog on `window`; whether the button could be pressed.
pub fn reset_project_value(window: Workspace, state: &Rc<State>, value: crate::model::settings::ProjectValue) -> bool {
    project_sheet(window, state).is_some_and(|sheet| sheet.press_reset(value))
}

/// Presses "Sichern" in the dialog on `window`; whether it was open.
pub fn save_project(window: Workspace, state: &Rc<State>) -> bool {
    project_sheet(window, state)
        .inspect(|sheet| sheet.press_save())
        .is_some()
}

/// What an order's tab shows, as the self-test reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderSeen {
    /// The texts of its condition line and its body, in their order.
    pub texts: Vec<String>,
    /// Every button in its body and every command of its pull-down, with whether it can be pressed.
    pub buttons: Vec<(String, bool)>,
    /// The titles of the buttons in its command bar, the next step first.
    pub bar: Vec<String>,
    /// Whether the station strip stands wider than its stations, or it or a station hugs no harder than the column
    /// pulls it wide.
    pub strip_spread: bool,
}

/// What a row of the dialog "Software Factory für <Ordner>" shows, as the self-test reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRowSeen {
    /// The row's title, such as "Prüfer:".
    pub title: String,
    pub value: String,
    /// "Vorgabe" or "factory.toml".
    pub origin: String,
    /// Whether "Auf Vorgabe zurücksetzen" can be pressed.
    pub resettable: bool,
}

/// What a panel shows, as the self-test reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelSeen {
    /// The empty state shows instead of the list.
    pub empty: bool,
    /// The list's lines: a station's heading or an order's title.
    pub lines: Vec<String>,
    /// The drafts it lists above the orders.
    pub drafts: Vec<String>,
}

/// What a row of the panel's list shows, as the self-test reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelRowSeen {
    /// Its texts: a station's heading, or an order's title and detail.
    pub texts: Vec<String>,
    /// How many symbols it shows: an order's condition, and the red dot while it waits.
    pub symbols: usize,
}

/// What a draft's tab shows, as the self-test reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftSeen {
    pub id: String,
    pub title: String,
    pub description: String,
    pub criteria: Vec<String>,
    /// The names of the files it brings along.
    pub files: Vec<String>,
    /// Every label and note that shows, such as the note that the text is an issue's.
    pub labels: Vec<String>,
    /// The lines of what keeps the order back and its notes; empty while there are none.
    pub messages: Vec<String>,
    /// Whether "Starten" can be pressed.
    pub start: bool,
    /// Whether "Mit Planung" can be chosen.
    pub can_plan: bool,
    /// Whether "Mit Planung" is chosen.
    pub planned: bool,
    /// Whether "Einzelauftrag" is chosen.
    pub single: bool,
    /// The chain of agents that will run the order.
    pub chain: String,
    /// Whether "Spezifikation ohne Freigabe" can be ticked.
    pub skip: bool,
    /// The setup above the draft, while the project needs one.
    pub setup: Option<SetupSeen>,
    /// What it says of its connected services; none where it can have none.
    pub services: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupSeen {
    pub commands: Vec<String>,
    /// The line about the test services, empty while it is hidden.
    pub services: String,
    /// The line about the trial run.
    pub trial: String,
    /// Whether "Probelauf" can be pressed.
    pub can_try: bool,
    /// Whether "Einrichtung bestätigen" can be pressed.
    pub can_confirm: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DraftTyped {
    pub title: String,
    pub description: String,
    pub criteria: Vec<String>,
    pub scope: String,
    /// The budget in dollars.
    pub budget: String,
    /// The first check command of the setup, where the self-test types one.
    pub setup_command: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftControl {
    /// "Mit Planung".
    Planned,
    /// "Direkt".
    Direct,
    /// "Einzelauftrag".
    Single,
    /// The risk choice at this index of the popup.
    Risk(usize),
    /// The box "Spezifikation ohne Freigabe".
    Skip,
    /// "Starten".
    Start,
    /// "Verwerfen".
    Discard,
    /// "Auswählen …" beside the connected services.
    Services,
    /// "Probelauf" of the setup.
    Trial,
    /// "Einrichtung bestätigen".
    ConfirmSetup,
}

/// What a Leitstand tab shows, as the self-test reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardSeen {
    /// The strip's buttons, such as "Bau 2".
    pub strip: Vec<String>,
    pub rows: usize,
    /// The table's columns, by their header.
    pub columns: Vec<String>,
    /// The note the tab shows without rows, empty while it has some or shows the steps.
    pub empty: String,
    /// Whether it shows the four steps of an order, as it does without orders.
    pub steps: bool,
    /// The figures' section under the fleet line.
    pub metrics: MetricsSeen,
}

/// What the figures' section of a Leitstand tab shows, as the self-test reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetricsSeen {
    /// The disclosure's title, such as "Kennzahlen, 2 Zeilen".
    pub title: String,
    /// The lines above the table: what the figures rest on, the median wait, the tie-break's minimum.
    pub lines: Vec<String>,
    pub rows: usize,
    /// The text of each row's cells, in the order sorted.
    pub cells: Vec<Vec<String>>,
    /// The table's columns, by their header.
    pub columns: Vec<String>,
    pub table_shown: bool,
}
