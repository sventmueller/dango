//! What the self-test reads from and does with a window's CI panel: what it shows as plain data, and the actions
//! of its controls, carried out through the code they run.

use ide_ci::State;
use ide_ui_common::workspace_host::AsWorkspace;
use objc2::rc::Retained;

use crate::panel::CiPanel;
pub use ide_ci::panel::{Key, Tab};

/// A job with its state and number of steps.
pub type JobSeen = (String, u64, State, usize);

/// The panel's phase, account and runs.
pub struct Seen {
    pub phase: String,
    /// The service the folder's remote is on.
    pub forge: Option<String>,
    /// The account the token belongs to.
    pub account: Option<String>,
    /// Where the token came from, in words.
    pub source: Option<String>,
    /// What went wrong, as the panel says it.
    pub problem: Option<String>,
    /// The runs by name, id and state, with their jobs.
    pub runs: Vec<(String, u64, State, Vec<JobSeen>)>,
    /// How many rows the list shows.
    pub rows: isize,
    pub tab: Tab,
    /// The open merge requests or issues by number and title.
    pub items: Vec<(u64, String)>,
    /// The note below the list, when it shows.
    pub note: Option<String>,
    /// The files of the workflows that may be started by hand.
    pub workflows: Vec<String>,
    /// A re-run, start or cancel is on its way.
    pub busy: bool,
}

fn panel(window: &(impl AsWorkspace + ?Sized)) -> Option<Retained<CiPanel>> {
    crate::host::host().state().panels.of(window.as_workspace())
}

/// What the panel of `window` shows.
pub fn seen(window: &(impl AsWorkspace + ?Sized)) -> Option<Seen> {
    let panel = panel(window)?;
    let state = panel.read();
    Some(Seen {
        phase: format!("{:?}", state.phase)
            .split([' ', '{', '('])
            .next()
            .unwrap_or("")
            .to_string(),
        forge: state.forge.as_ref().map(ToString::to_string),
        account: state.account.clone(),
        source: state.source.as_ref().map(crate::model::source),
        problem: state.problem.clone(),
        runs: state
            .runs
            .iter()
            .map(|r| {
                let jobs = r
                    .jobs
                    .iter()
                    .map(|j| (j.name.clone(), j.id, j.state, j.steps.len()))
                    .collect();
                (r.run.name.clone(), r.run.id, r.run.state, jobs)
            })
            .collect(),
        rows: panel.ui().outline.numberOfRows(),
        tab: state.tab,
        items: state.items.iter().map(|i| (i.number, i.title.clone())).collect(),
        note: panel.ui().note(),
        workflows: state.workflows.iter().map(|w| w.file.clone()).collect(),
        busy: state.busy,
    })
}

/// Shows `tab`, as its segment does.
pub fn choose_tab(window: &(impl AsWorkspace + ?Sized), tab: Tab) {
    if let Some(panel) = panel(window) {
        panel.choose_tab(tab);
    }
}

/// Asks to start a run for the branch, as the header's button does.
pub fn start_run(window: &(impl AsWorkspace + ?Sized)) {
    if let Some(panel) = panel(window) {
        panel.start_run();
    }
}

/// Whether the header's start button can be pressed.
pub fn can_start_run(window: &(impl AsWorkspace + ?Sized)) -> bool {
    panel(window).is_some_and(|p| p.ui().buttons.start.isEnabled() && !p.ui().buttons.start.isHidden())
}

/// The titles of the context menu of `key`'s row and whether each can be chosen.
pub fn menu_of_job(window: &(impl AsWorkspace + ?Sized), run: u64, job: u64) -> Vec<(String, bool)> {
    panel(window).map_or_else(Vec::new, |p| p.menu_titles(crate::model::Key::Job(run, job)))
}

/// The titles of the context menu of `run`'s row and whether each can be chosen.
pub fn menu_of_run(window: &(impl AsWorkspace + ?Sized), run: u64) -> Vec<(String, bool)> {
    panel(window).map_or_else(Vec::new, |p| p.menu_titles(crate::model::Key::Run(run)))
}

/// The titles of the context menu of the row of the merge request or issue `number`.
pub fn menu_of_item(window: &(impl AsWorkspace + ?Sized), number: u64) -> Vec<(String, bool)> {
    panel(window).map_or_else(Vec::new, |p| p.menu_titles(crate::model::Key::Item(number)))
}

/// Chooses `action` in the context menu of `key`'s row, as a click on its item does.
pub fn choose_in_menu(window: &(impl AsWorkspace + ?Sized), key: Key, action: objc2::runtime::Sel) {
    let (Some(panel), Some(mtm)) = (panel(window), objc2::MainThreadMarker::new()) else {
        return;
    };
    panel.state().menu_keys = vec![key];
    let item = objc2_app_kit::NSMenuItem::new(mtm);
    // SAFETY: The panel's own action with a menu item as the sender, as AppKit sends it from the context menu.
    unsafe {
        objc2_app_kit::NSApplication::sharedApplication(mtm).sendAction_to_from(action, Some(&panel), Some(&item))
    };
}

/// The lines of the account button's menu and whether each can be chosen, separators left out.
pub fn account_menu(window: &(impl AsWorkspace + ?Sized)) -> Vec<(String, bool)> {
    let Some(panel) = panel(window) else {
        return Vec::new();
    };
    let menu = panel.ui().account_menu(&panel);
    menu.itemArray()
        .iter()
        .filter(|item| !item.isSeparatorItem())
        .map(|item| (item.title().to_string(), item.isEnabled()))
        .collect()
}

/// Re-runs the failed jobs of `run`, as its menu item does.
pub fn rerun(window: &(impl AsWorkspace + ?Sized), run: u64) {
    if let Some(panel) = panel(window) {
        panel.rerun(panel.find_run(run));
    }
}

/// Asks to cancel `run`, as its menu item does.
pub fn cancel(window: &(impl AsWorkspace + ?Sized), run: u64) {
    if let Some(panel) = panel(window) {
        panel.cancel(panel.find_run(run));
    }
}

/// Selects the row of `job` and presses Return in the list, through `keyDown:` as AppKit would.
pub fn press_return_on(window: &(impl AsWorkspace + ?Sized), run: u64, job: u64) {
    let Some(panel) = panel(window) else { return };
    let outline = &panel.ui().outline;
    let item = panel.item_for(&crate::model::Key::Job(run, job));
    // SAFETY: The panel hands this outline view the same item for that job's row.
    let Ok(row) = usize::try_from(unsafe { outline.rowForItem(Some(&item)) }) else {
        return;
    };
    outline.selectRowIndexes_byExtendingSelection(&objc2_foundation::NSIndexSet::indexSetWithIndex(row), false);
    let event = objc2_app_kit::NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        objc2_app_kit::NSEventType::KeyDown,
        objc2_foundation::NSPoint::ZERO,
        objc2_app_kit::NSEventModifierFlags::empty(),
        0.0,
        window.as_workspace().window().map_or(0, |w| w.windowNumber()),
        None,
        &ide_ui_common::util::ns("\r"),
        &ide_ui_common::util::ns("\r"),
        false,
        36,
    );
    if let Some(event) = event {
        // SAFETY: `keyDown:` takes the event, which lives for the call.
        let () = unsafe { objc2::msg_send![&**outline, keyDown: &*event] };
    }
}

/// Hands the failure of `job` to a new AI tab, as its menu item does.
pub fn send_to_agent(window: &(impl AsWorkspace + ?Sized), run: u64, job: u64) {
    if let Some(panel) = panel(window) {
        panel.send_to_agent(panel.find_job(run, job));
    }
}

/// Asks for a token, as the panel's button does.
pub fn sign_in(window: &(impl AsWorkspace + ?Sized)) {
    if let Some(panel) = panel(window) {
        panel.sign_in();
    }
}

/// Forgets the app's own token of the host, as the panel's button does.
pub fn sign_out(window: &(impl AsWorkspace + ?Sized)) {
    if let Some(panel) = panel(window) {
        panel.sign_out();
    }
}

/// Starts signing in through the browser, as the panel's button does.
pub fn browser_login(window: &(impl AsWorkspace + ?Sized)) {
    if let Some(panel) = panel(window) {
        panel.browser_login();
    }
}

/// Whether a login waits for the browser, with the code to type on GitHub.
pub fn login(window: &(impl AsWorkspace + ?Sized)) -> Option<Option<String>> {
    let panel = panel(window)?;
    let state = panel.read();
    state.login.as_ref().map(|login| login.code.clone())
}

/// The URLs the panel would have opened in the browser.
pub fn opened() -> Vec<String> {
    crate::login::opened()
}

/// Whether the panel's browser button can be pressed.
pub fn browser_button(window: &(impl AsWorkspace + ?Sized)) -> Option<bool> {
    panel(window)?.ui().browser_button()
}

/// The lines of the open log tab of `job`, and whether its find bar shows after ⌘F.
pub fn log(window: &(impl AsWorkspace + ?Sized), job: u64, find: bool) -> Option<(Vec<ide_ci::log::LogLine>, bool)> {
    crate::log_tab::inspect(window.as_workspace(), job, find)
}

/// The text in the composer of the window's newest AI tab, then the text it takes along from outside.
pub fn agent_draft(window: &(impl AsWorkspace + ?Sized)) -> Option<String> {
    ide_ui_agent::of_workspace(window).last().map(|tab| {
        let probe = ide_ui_agent::probe::tab(tab);
        let mut draft = probe.composer_text();
        for outside in probe.outside_texts() {
            draft.push('\n');
            draft.push_str(&outside);
        }
        draft
    })
}

/// Whether the window's newest AI tab takes text along from outside.
pub fn agent_has_outside(window: &(impl AsWorkspace + ?Sized)) -> bool {
    ide_ui_agent::of_workspace(window)
        .last()
        .is_some_and(|tab| !ide_ui_agent::probe::tab(tab).outside_texts().is_empty())
}
