//! The self-test's one way into the settings window: what its pages show, as plain data, and what a user does there.
//! The window, a page's root view and the registry's panel are handed out only for pictures and layout checks.

use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSModalResponse, NSPanel, NSTableCellView, NSView, NSWindow};
use objc2_foundation::NSRect;

use crate::selftest_probe as hooks;
use crate::{agent, agents, ci, editor, host, predict, servers, shortcuts, show_tab, terminal, writer};

use crate::writer::selftest::Part;

pub use crate::agent::List as AgentList;
pub use crate::ci::List as CiList;

/// Where the page of the look sits in the sidebar.
pub const LOOK_TAB: isize = crate::state::LOOK_TAB;
/// Where the page of extensions sits in the sidebar.
pub const EXTENSIONS_TAB: isize = crate::state::EXTENSIONS_TAB;
/// Where the page of connectors sits in the sidebar.
pub const CONNECTORS_TAB: isize = crate::state::CONNECTORS_TAB;
/// The page of the servers and iPhones.
pub const SERVER_TAB: isize = crate::state::SERVER_TAB;
/// Where the page of the central workspace sits in the sidebar.
pub const CENTRAL_TAB: isize = crate::state::CENTRAL_TAB;
/// Where the page of the Mac's sources sits in the sidebar.
pub const MAC_SOURCES_TAB: isize = crate::state::MAC_SOURCES_TAB;
/// Where the page of the use of the Mac sits in the sidebar.
pub const MAC_CONTROL_TAB: isize = crate::state::MAC_CONTROL_TAB;
/// The Software Factory page.
pub const ORDERS_TAB: isize = crate::state::AGENTS_TAB + 1;
/// Where the Editor page sits in the sidebar.
pub const EDITOR_TAB: isize = crate::state::EDITOR_TAB;
/// Where the Terminal page sits in the sidebar.
pub const TERMINAL_TAB: isize = crate::state::TERMINAL_TAB;
/// Where the Shortcuts page sits in the sidebar.
pub const SHORTCUTS_TAB: isize = crate::state::SHORTCUTS_TAB;
/// Where the CI page sits in the sidebar.
pub const CI_TAB: isize = crate::state::CI_TAB;
/// Where the own agent's page sits in the sidebar.
pub const AGENT_TAB: isize = crate::state::AGENT_TAB;
/// The tag above which the dictation tab's transcription menu counts the local models.
#[cfg(feature = "dictation")]
pub const DICTATION_LOCAL: isize = crate::dictation::LOCAL;

/// What the tab of edit prediction shows of the local server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalShown {
    /// What the tab says about the provider.
    pub about: String,
    pub url: String,
    pub model: String,
    /// The models the model field offers.
    pub offered: Vec<String>,
    pub note: String,
    /// The patterns of files that never go to a provider.
    pub exclude: String,
}

/// A row of the sidebar as it is laid out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SidebarRow {
    /// The row's rectangle in window coordinates.
    pub rect: NSRect,
    /// Whether the row's label shows the page's name whole.
    pub name_whole: bool,
}

/// The settings window, if it was opened.
pub fn window() -> Option<Retained<NSWindow>> {
    crate::window(&host::host().state())
}

/// How many pages the sidebar lists, once the window was built.
pub fn page_count() -> Option<usize> {
    hooks::tabs().map(|tabs| tabs.tabViewItems().count())
}

pub fn page_title(index: usize) -> Option<String> {
    let tabs = hooks::tabs()?;
    let item = tabs.tabViewItems().iter().nth(index)?;
    Some(item.label().to_string())
}

pub fn selected_page() -> Option<isize> {
    hooks::tabs().map(|tabs| tabs.selectedTabViewItemIndex())
}

/// The root view of the page at `index`, for pictures and layout checks.
pub fn page_view(index: isize) -> Option<Retained<NSView>> {
    let tabs = hooks::tabs()?;
    let item = tabs.tabViewItems().iter().nth(usize::try_from(index).ok()?)?;
    Some(item.viewController(tabs.mtm())?.view())
}

/// Shows the page at `index` as a click on its row in the sidebar does.
pub fn select_page(index: isize) {
    hooks::select_page(index);
}

pub fn sidebar_row_height() -> Option<f64> {
    hooks::sidebar().map(|sidebar| sidebar.rowHeight())
}

pub fn sidebar_row(index: isize) -> Option<SidebarRow> {
    let sidebar = hooks::sidebar()?;
    let rect = sidebar.convertRect_toView(sidebar.rectOfRow(index), None);
    let name_whole = sidebar
        .viewAtColumn_row_makeIfNecessary(0, index, true)
        .and_then(|cell| cell.downcast::<NSTableCellView>().ok())
        // SAFETY: Reading the cell's label on the main thread, where the cell lives.
        .and_then(|cell| unsafe { cell.textField() })
        .is_some_and(|field| field.fittingSize().width <= field.frame().size.width + 0.5);
    Some(SidebarRow { rect, name_whole })
}

pub fn show_agent(mtm: MainThreadMarker) {
    crate::show_agent(&host::host().state(), mtm);
}

pub fn show_agents(mtm: MainThreadMarker) {
    crate::show_agents(&host::host().state(), mtm);
}

pub fn show_prediction(mtm: MainThreadMarker) {
    crate::show_prediction(&host::host().state(), mtm);
}

pub fn show_servers(mtm: MainThreadMarker) {
    show_tab(&host::host().state(), mtm, crate::state::LANGUAGES_TAB);
}

pub fn show_terminal(mtm: MainThreadMarker) {
    show_tab(&host::host().state(), mtm, TERMINAL_TAB);
}

#[cfg(feature = "dictation")]
pub fn show_dictation(mtm: MainThreadMarker) {
    show_tab(&host::host().state(), mtm, crate::state::DICTATION_TAB);
}

/// The Terminal tab's switches by the action each sends, with the setting it stores and its title.
pub fn terminal_switches() -> Vec<(objc2::runtime::Sel, ide_core::settings::Key<bool>, &'static str)> {
    terminal::switches()
        .into_iter()
        .chain(terminal::switches_beside_menus())
        .map(|switch| (switch.action, switch.key, switch.title))
        .collect()
}

/// Whether the Editor tab's switch of the setting named `key` shows as on, once the settings window was built.
pub fn editor_switch(key: &str) -> Option<bool> {
    editor::switch_on(key)
}

/// Turns the Editor tab's switch of the setting named `key` over as a click does; whether it was there.
pub fn press_editor_switch(key: &str) -> bool {
    editor::press(key)
}

/// Turns every switch of the Editor tab over and back; the titles of those that did not store what they show.
pub fn wrong_editor_switches() -> Vec<String> {
    editor::wrong_switches()
}

/// What the Shortcuts tab's row of `command` shows: the shortcut, whether the default can come back, and the note
/// under the row changed last.
pub fn shortcut_row(command: &str) -> Option<(String, bool, Option<String>)> {
    shortcuts::row(command)
}

/// The Shortcuts tab's button of `command` that takes a shortcut, or with `clear` or `reset` the one beside it.
pub fn shortcut_button(command: &str, which: &str) -> Option<Retained<objc2_app_kit::NSButton>> {
    shortcuts::button(command, which)
}

/// Which agents the Agents tab's switches say new tabs offer, by id.
pub fn offered_agents() -> Vec<(String, bool)> {
    hooks::offered_agents()
}

/// Chooses the built-in language `row` and gives its tools as they show: name, detail and button.
pub fn language_tools(row: usize) -> Vec<(String, String, Option<&'static str>)> {
    let Some(owner) = hooks::servers_tab() else {
        return Vec::new();
    };
    crate::languages::selftest::choose(owner.languages(), row)
        .into_iter()
        .map(|line| {
            let button = crate::model::languages::button(line.act());
            (line.title().to_owned(), line.detail().to_owned(), button)
        })
        .collect()
}

/// Picks the last item of the menu of who checks the chosen language, or the first, "automatic", and gives its words.
pub fn choose_language_checker(last: bool) -> Option<String> {
    crate::languages::selftest::choose_checker(hooks::servers_tab()?.languages(), last)
}

/// Presses the button that copies the command for what the chosen language lacks.
pub fn copy_language_command() -> Option<&'static str> {
    crate::languages::selftest::copy_command(hooks::servers_tab()?.languages())
}

/// The rows the table of the user's language servers or of the built-in languages shows, and how many it counts;
/// `None` before the tab was built.
pub fn server_rows(custom: bool) -> Option<(Vec<Vec<String>>, isize)> {
    hooks::servers_tab().map(|owner| servers::selftest::rows(&owner, custom))
}

/// Asks for a language server to add, as the add button does.
pub fn press_add_server() {
    if let Some(owner) = hooks::servers_tab() {
        servers::selftest::click_add(&owner);
    }
}

/// Types `values` into the add sheet's fields in their order and ends it with `response`; whether it found them.
pub fn answer_add_server(values: [&str; 3], response: NSModalResponse) -> bool {
    hooks::servers_tab().is_some_and(|owner| servers::selftest::answer_add(&owner, values, response))
}

/// Selects row `row` of the user's servers and clicks the remove button.
pub fn remove_server(row: usize) {
    if let Some(owner) = hooks::servers_tab() {
        servers::selftest::remove(&owner, row);
    }
}

/// The problem the language servers tab shows, if any.
pub fn server_problem() -> Option<String> {
    servers::selftest::problem(&*hooks::servers_tab()?)
}

/// The rows the CI tab's table of `list` shows, and how many it counts; `None` before the window was built.
pub fn ci_rows(list: CiList) -> Option<(Vec<[String; 2]>, isize)> {
    hooks::ci_tab().map(|owner| ci::selftest::rows(&owner, list))
}

/// Selects `row` of the CI tab's `list` and clicks its remove button.
pub fn remove_ci_row(list: CiList, row: usize) {
    if let Some(owner) = hooks::ci_tab() {
        ci::selftest::remove(&owner, list, row);
    }
}

/// Asks for a CI host to add, as the add button does.
pub fn press_add_ci_host() {
    if let Some(owner) = hooks::ci_tab() {
        ci::selftest::click_add(&owner);
    }
}

/// Types `place` and the API's host `api` into the CI host sheet and picks the service at `service`; the services its menu offers.
pub fn fill_add_ci_host((place, api): (&str, &str), service: isize) -> Vec<String> {
    hooks::ci_tab().map_or_else(Vec::new, |owner| ci::selftest::fill_add(&owner, (place, api), service))
}

/// Fills the CI host sheet as [`fill_add_ci_host`] does and ends it with `response`; whether the sheet was there.
pub fn answer_add_ci_host((place, api): (&str, &str), service: isize, response: NSModalResponse) -> bool {
    hooks::ci_tab().is_some_and(|owner| ci::selftest::answer_add(&owner, (place, api), service, response))
}

pub fn ci_problem() -> Option<String> {
    ci::selftest::problem(&*hooks::ci_tab()?)
}

/// The rows the Agent tab's table of `list` shows; `None` before the window was built.
pub fn agent_rows(list: AgentList) -> Option<Vec<Vec<String>>> {
    hooks::agent_tab().map(|owner| agent::selftest::rows(&owner, list))
}

/// The model the Agent tab's combo box shows and the line under the providers.
pub fn agent_shown() -> Option<(String, String)> {
    hooks::agent_tab().map(|owner| agent::selftest::shown(&owner))
}

/// Adds an endpoint as the Agent tab's add sheet does.
pub fn add_endpoint(kind: ide_agent::ProviderKind, name: &str, address: &str) {
    if let Some(owner) = hooks::agent_tab() {
        agent::selftest::add_endpoint(&owner, kind, name, address);
    }
}

/// Keeps `key` for the endpoint in row `row`, as the key sheet does.
pub fn set_endpoint_key(row: usize, key: &str) {
    if let Some(owner) = hooks::agent_tab() {
        agent::selftest::set_key(&owner, row, key);
    }
}

/// Picks the endpoint in row `row` for new threads, as the popup does.
pub fn choose_endpoint(row: usize) {
    if let Some(owner) = hooks::agent_tab() {
        agent::selftest::choose_endpoint(&owner, row);
    }
}

/// Adds folders for the sandbox as the open panel does.
pub fn add_sandbox_folders(folders: Vec<PathBuf>) {
    if let Some(owner) = hooks::agent_tab() {
        agent::selftest::add_folders(&owner, folders);
    }
}

/// Removes the sandbox folder in row `row`, as selecting it and clicking "−" does.
pub fn remove_sandbox_folder(row: usize) {
    if let Some(owner) = hooks::agent_tab() {
        agent::selftest::remove_folder(&owner, row);
    }
}

/// Selects row `row` of the Agent tab's `list`, as a click on it does.
pub fn select_agent_row(list: AgentList, row: usize) {
    if let Some(owner) = hooks::agent_tab() {
        agent::selftest::select(&owner, list, row);
    }
}

/// Scrolls the Agent tab down to the folders of the sandbox, for a picture.
pub fn reveal_sandbox_folders() {
    if let Some(owner) = hooks::agent_tab() {
        agent::selftest::reveal_folders(&owner);
    }
}

/// The commit message part's line about consent and whether its button can take permissions back.
pub fn commit_message_allowed() -> Option<(String, bool)> {
    writer::selftest::allowed(Part::CommitMessages)
}

/// How far right the commit message part's controls reach past the left edge of its provider's menu, and the
/// column's width; scrolls the part into view first.
pub fn commit_message_reach() -> Option<(f64, f64)> {
    writer::selftest::reach(Part::CommitMessages)
}

/// Takes every permission of the commit message part back, as its button does.
pub fn revoke_commit_message() {
    writer::selftest::revoke(Part::CommitMessages);
}

/// The line about consent of the part about rewriting in the editor and whether its button can take permissions back.
pub fn rewriting_allowed() -> Option<(String, bool)> {
    writer::selftest::allowed(Part::Rewriting)
}

/// `commit_message_reach` of the part about rewriting in the editor.
pub fn rewriting_reach() -> Option<(f64, f64)> {
    writer::selftest::reach(Part::Rewriting)
}

pub fn agents_lines() -> Vec<String> {
    hooks::agents_lines()
}

/// Puts servers that exist only here in place of the user's: `mac` as this Mac's, `linux-1`, `linux-2` and the older `nas`.
pub fn stand_in_servers(mac: &str) {
    if let Some(page) = hooks::server_page() {
        crate::links::selftest_probe::stand_in(page.links(), mac);
    }
}

/// The projects in which the server `asked` lets `asker` see how it stands.
pub fn server_allows(asked: &str, asker: &str) -> Vec<String> {
    hooks::server_page().map_or_else(Vec::new, |page| {
        crate::links::selftest_probe::allowed(page.links(), asked, asker)
    })
}

/// The servers whose central workspace works, by their names.
pub fn servers_with_central() -> Vec<String> {
    hooks::server_page().map_or_else(Vec::new, |page| crate::links::selftest_probe::centrals(page.links()))
}

/// Opens the ACP registry's window as the Agents tab's button does; the ids it lists.
pub fn open_register() -> Option<Vec<String>> {
    if !hooks::open_register() {
        return None;
    }
    agents::register_window().map(|(_, ids)| ids)
}

/// The ACP registry's window, once it was opened, for pictures and closing.
pub fn register_window() -> Option<Retained<NSPanel>> {
    agents::register_window().map(|(panel, _)| panel)
}

/// The rows of Claude's stored rules in the Agents tab: project, rule, where it applies; `None` before the window
/// was built.
pub fn stored_rule_cells() -> Option<Vec<Vec<String>>> {
    hooks::stored_rules().map(|rules| rules.cells())
}

/// Selects the stored rule in row `row` and removes it, as the user does.
pub fn remove_stored_rule(row: usize) {
    if let Some(rules) = hooks::stored_rules() {
        rules.remove_row(row);
    }
}

/// Reads the stored rules again, as the window does when it comes to the front.
pub fn read_stored_rules_again() {
    if let Some(rules) = hooks::stored_rules() {
        rules.read_again();
    }
}

/// Scrolls the Agents tab to the stored rules' last line, for a picture.
pub fn reveal_stored_rules_end() {
    if let Some(rules) = hooks::stored_rules() {
        rules.reveal_end();
    }
}

/// What the tab of edit prediction shows: the provider's title, the Copilot line, the consent line and whether its
/// button can take consent back.
pub fn prediction_shown() -> Option<(String, String, String, bool)> {
    predict::shown()
}

pub fn prediction_local() -> Option<LocalShown> {
    predict::local_shown()
}

/// The keys the open dictation tab shows: one line per provider.
#[cfg(feature = "dictation")]
pub fn dictation_keys() -> Vec<String> {
    hooks::dictation_keys()
}

/// Whether the open dictation tab offers Lowspeak's choices and shows a missing model's download.
#[cfg(feature = "dictation")]
pub fn dictation_rows() -> (bool, bool) {
    hooks::dictation_rows()
}

/// Runs `read` with the window of what `server` keeps; `None` before it was opened.
fn with_kept<R>(server: &str, read: impl FnOnce(&crate::kept::KeptWindow) -> R) -> Option<R> {
    let kept = host::host().state().kept_of(server)?;
    Some(read(kept.built()))
}

/// The window with the accounts of `server`.
pub fn kept_window(server: &str) -> Option<Retained<NSWindow>> {
    with_kept(server, crate::kept::selftest_probe::window)?
}

/// Every text the window of `server` shows.
pub fn kept_texts(server: &str) -> Vec<String> {
    with_kept(server, crate::kept::selftest_probe::texts).unwrap_or_default()
}
