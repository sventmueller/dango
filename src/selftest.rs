//! The app's side of `cargo xtask selftest`: with `IDE_SELFTEST` set it drives its own windows, writes what it saw to
//! `IDE_SELFTEST_REPORT` and quits. See docs/development.md.
#![expect(
    clippy::expect_used,
    reason = "self-test harness: a failure is the scenario's report"
)]

mod a11y;
mod acp;
mod acp_actions;
mod acp_dialogs;
mod activity_actions;
mod agent;
mod agent_accounts_menu;
mod agent_actions;
mod agent_background;
mod agent_browser;
mod agent_cards;
mod agent_code;
mod agent_compact;
mod agent_companion;
mod agent_context;
mod agent_dialogs;
mod agent_factory_sessions;
mod agent_links;
mod agent_live;
mod agent_mentions;
mod agent_outside;
mod agent_park;
mod agent_perf;
mod agent_plan;
mod agent_rewind;
mod agent_rows;
mod agent_running;
mod agent_sessions;
mod agent_sleep;
mod agent_spec;
mod agent_stand_in;
mod agent_steer;
mod agent_text_size;
mod agent_tools;
mod agent_tools_live;
mod app_context;
mod app_menus;
pub(crate) mod application;
mod backend_dialogs;
mod blame;
mod bracket_colors;
mod browser;
mod browser_dev;
mod browser_view;
mod codex;
mod command_palette;
mod containers;
mod coverage;
mod dialog_shapes;
mod diff_inline;
mod leitstand;
mod look;
mod markdown;
mod markdown_commands;
mod markdown_editor;
mod multi_cursor;
mod opencode;
mod panels;
mod panes;
mod paste_cli;
mod preview;
mod probe_app;
mod remote;
mod remote_offline;
mod remote_server;
mod reopen_tab;
mod tabs;
mod tasks;
mod terminal;
mod terminal_command;
mod terminal_links;
mod terminal_tapa;
mod terminal_view;
mod tests_panel;
mod vim;

pub(crate) use extensions::shop;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSApplication;
use splat_i18n::t;

use crate::util::{main_after, main_soon};
use crate::window::{self, Panel};

mod change_marks;
mod ci;
mod companions;
mod conflict;
mod debug;
mod debug_menus;
mod debug_restore;
#[cfg(feature = "dictation")]
mod dictation;
#[cfg(feature = "dictation")]
mod dictation_failures;
#[cfg(feature = "dictation")]
mod dictation_fn;
#[cfg(feature = "dictation")]
mod dictation_settings;
mod editor_commands;
mod editor_lines;
mod editor_multi;
mod editor_scroll;
mod editor_undo;
mod encoding;
mod ending;
mod export;
mod extension_languages;
mod extensions;
mod external_checkout;
mod file_icons;
mod files_header;
mod git;
mod git_conflict;
mod helpers;
mod inlay;
mod inlay_repo;
mod insets;
mod interface_size;
mod isolation;
mod line_diagnostics;
mod local_history;
mod lsp;
mod lsp_actions;
mod lsp_commands;
mod lsp_diagnostics;
mod lsp_navigation;
mod lsp_views;
mod memory;
mod memory_large_file;
mod memory_rounds;
mod minimap;
mod own_agent;
mod own_agent_menus;
mod own_agent_review;
mod page_preview;
mod predict;
mod predict_menu;
mod prettier;
mod quit;
mod recovery;
mod replace;
mod restore;
mod rewrite;
mod scenarios;
mod search;
mod search_replace;
mod servers;
mod servers_kept;
mod servers_offline;
mod settings_general;
mod settings_pages;
mod settings_sidebar;
mod settings_sync;
mod snappy;
mod snappy_input;
mod snappy_launch;
mod snappy_load;
mod snappy_preview;
mod snappy_recolor;
mod snappy_recolor_markdown;
mod snappy_restore;
mod snappy_scroll;
mod snappy_typing;
mod snappy_workspaces;
mod snippets;
mod split;
mod stacks;
mod sticky;
mod stored_rules;
mod user_flow;
use crate::selftest::helpers::editor_in;
pub(crate) use ending::{finish, finish_by};
mod server_detach;
mod server_tabs;
mod window_commands;
mod workspaces;
mod workspaces_full_screen;
mod workspaces_restore;
mod workspaces_server_tabs;
mod workspaces_welcome;
mod worktree;

struct Check {
    name: &'static str,
    ok: bool,
    detail: String,
}

/// How a scenario's run ended, as its report tells the runner.
enum Ending {
    Ran,
    /// Ended on purpose before its end, for the reason given, such as a tool this Mac lacks.
    Skipped(String),
    /// Ended before its end because something it needed was missing, which a failed check names.
    GaveUp(String),
}

/// The checks of the run and how it ended; a give-up stays, whatever ends the run after it.
struct Record {
    checks: Vec<Check>,
    ending: Ending,
}

thread_local! {
    static CHECKS: RefCell<Record> = const {
        RefCell::new(Record {
            checks: Vec::new(),
            ending: Ending::Ran,
        })
    };
}

/// Opens an AI tab that plays the start of the session `session`, where the app would resume it with `claude`.
pub(crate) fn replay_agent(controller: &window::WindowController, session: &str) -> bool {
    panels::replay_agent(controller, session)
}

/// The argument that makes the app print its scenarios for the runner and end.
const LIST_SCENARIOS: &str = "--list-scenarios";

/// The main thread step from which the stall detector reports in a self-test run.
pub(crate) fn stall_threshold() -> std::time::Duration {
    snappy::stall_threshold()
}

/// Prints the scenarios with `--list-scenarios` and ends; else moves the app's data and its defaults under
/// `IDE_SELFTEST_HOME`, before anything reads them.
pub(crate) fn prepare() {
    if std::env::args().any(|arg| arg == LIST_SCENARIOS) {
        println!("{}", scenarios::listing());
        std::process::exit(0);
    }
    let Some(home) = std::env::var_os("IDE_SELFTEST_HOME").map(PathBuf::from) else {
        return;
    };
    ide_core::paths::set_home(home.clone());
    ide_session::stand_in::begin_selftest();
    installing_off();
    stacks::install(snappy::stall_threshold());
    if let Ok(name) = std::env::var("IDE_SELFTEST")
        && !scenarios::WITH_WORKSPACES.contains(&name.as_str())
    {
        workspaces_off();
    }
    if std::env::var_os("IDE_SELFTEST").is_some() && own_defaults(&home).is_none() {
        check(
            "the run keeps its own defaults",
            false,
            "Foundation made no defaults with -[NSUserDefaults _initWithSuiteName:container:]",
        );
    }
}

/// Keeps the files scenarios open from installing tools from the network unasked.
fn installing_off() {
    let mut settings = ide_core::settings::Settings::load_user();
    if let Err(error) = settings.set(&ide_ui_lsp::keys::INSTALL_ON_OPEN, &false) {
        crate::diag::report("turning the installation of tools off for the self-test", error);
    }
}

/// Turns workspaces off for a scenario that checks something else, so a folder it opens and a window it closes behave
/// as before them: with them on, a second folder joins the window and closing the last window quits.
fn workspaces_off() {
    let mut settings = ide_core::settings::Settings::load_user();
    let mut hidden = settings.get(&ide_ui_settings::keys::HIDDEN_PANELS);
    if !hidden.iter().any(|id| id == Panel::Workspaces.id()) {
        hidden.push(Panel::Workspaces.id().to_string());
        if let Err(error) = settings.set(&ide_ui_settings::keys::HIDDEN_PANELS, &hidden) {
            crate::diag::report("turning workspaces off for the self-test", error);
        }
    }
}

/// Makes the standard defaults, where AppKit keeps window frames and divider positions, a domain of this run alone in
/// `home/Library/Preferences`: the app's own domain is shared by every selftest app on this Mac, including those other
/// runs start at the same time.
fn own_defaults(home: &Path) -> Option<()> {
    use objc2::{AnyThread, ClassType, msg_send, sel};
    use objc2_foundation::{NSBundle, NSURL, NSUserDefaults};

    let class = NSUserDefaults::class();
    class.instance_method(sel!(_initWithSuiteName:container:))?;
    class.class_method(sel!(setStandardUserDefaults:))?;
    // Foundation refuses a suite named like the app itself.
    let suite = crate::util::ns(&format!("{}.run", NSBundle::mainBundle().bundleIdentifier()?));
    let container = NSURL::fileURLWithPath_isDirectory(&crate::util::ns(&home.to_string_lossy()), true);
    // SAFETY: The private initializer Foundation uses for the defaults of an app's container takes the domain's name
    // and the folder whose `Library/Preferences` keeps it, and returns a defaults object or nil.
    let defaults: Option<Retained<NSUserDefaults>> =
        unsafe { msg_send![NSUserDefaults::alloc(), _initWithSuiteName: &*suite, container: &*container] };
    let defaults = defaults?;
    // SAFETY: Replaces the object `+standardUserDefaults` returns from now on, before AppKit starts and asks for it.
    let () = unsafe { msg_send![class, setStandardUserDefaults: &*defaults] };
    Some(())
}

/// How long the scenario waits after launch for the app to restore its windows, which it does without a state to
/// wait for.
const LAUNCH_SETTLE: Duration = Duration::from_millis(400);

pub(crate) fn after_launch(mtm: MainThreadMarker) {
    let Ok(scenario) = std::env::var("IDE_SELFTEST") else {
        return;
    };
    if scenario == snappy_launch::NAME {
        snappy_launch::watch(mtm);
    }
    // A scenario starts once the app found its server, which lists the folders it opens.
    main_after(LAUNCH_SETTLE, move || {
        crate::server_link::when_settled(&crate::window::app(), move |_| match scenarios::named(&scenario) {
            Some(found) => {
                look::follow_variable();
                (found.run)();
            }
            None => give_up_saying(&scenario, "the scenario exists", format!("unknown scenario {scenario}")),
        });
    });
}

/// Opens a folder with a file and stays open, naming its window in the report, for a real screen capture by the
/// runner or by hand: `screencapture -l <number> picture.png`.
fn show() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let folder = ide_core::paths::home().join("show-project");
    let _ = std::fs::create_dir_all(folder.join("src"));
    let _ = std::fs::write(
        folder.join("src/main.rs"),
        "fn main() {\n    let greeting = \"hello\"; // a comment\n    println!(\"{greeting}\");\n}\n",
    );
    crate::trust::trust(&folder);
    crate::window::open_project(&crate::window::app(), mtm, folder.clone());
    let canonical = folder.canonicalize().unwrap_or(folder);
    // The window opens once the server listed the folder as a workspace.
    helpers::wait_for_window(&canonical.clone(), move |controller| {
        if let Some(controller) = controller {
            if std::env::var_os("IDE_SHOW_FILE").is_some() {
                controller.tabs().open_file(&canonical.join("src/main.rs"));
            }
            let number = controller.window().map_or(0, |w| w.windowNumber());
            check("the window shows", number > 0, number.to_string());
        }
        write_show_report();
    });
}

/// Writes the checks of `show` into the report the runner names.
fn write_show_report() {
    if let Some(path) = std::env::var_os("IDE_SELFTEST_REPORT") {
        let checks = CHECKS.with(|c| {
            c.borrow()
                .checks
                .iter()
                .map(|c| c.detail.clone())
                .collect::<Vec<_>>()
                .join(",")
        });
        let _ = std::fs::write(path, checks);
    }
}

pub(crate) fn check(name: &'static str, ok: bool, detail: impl Into<String>) {
    CHECKS.with(|record| {
        record.borrow_mut().checks.push(Check {
            name,
            ok,
            detail: detail.into(),
        })
    });
}

/// Ends `scenario` before its end as the failed check `missing`, which names what it needed to go on; the runner
/// fails a run that gave up. `cargo xtask rules` allows no other early end than this and `skip`.
#[track_caller]
pub(crate) fn give_up(scenario: &str, missing: &'static str) {
    give_up_saying(scenario, missing, "");
}

/// `give_up` with what was found instead.
#[track_caller]
pub(crate) fn give_up_saying(scenario: &str, missing: &'static str, detail: impl Into<String>) {
    let at = std::panic::Location::caller();
    let detail = detail.into();
    let place = format!("gave up at {}:{}", at.file(), at.line());
    check(
        missing,
        false,
        if detail.is_empty() {
            place.clone()
        } else {
            format!("{detail}; {place}")
        },
    );
    CHECKS.with(|record| {
        let mut record = record.borrow_mut();
        if !matches!(record.ending, Ending::GaveUp(_)) {
            record.ending = Ending::GaveUp(format!("{missing} ({place})"));
        }
    });
    finish(scenario);
}

/// Ends `scenario` before its end on purpose, as the passed check `what` that says `why`, such as a tool this Mac
/// lacks.
pub(crate) fn skip(scenario: &str, what: &'static str, why: impl Into<String>) {
    let why = why.into();
    check(what, true, format!("skipped: {why}"));
    CHECKS.with(|record| {
        let mut record = record.borrow_mut();
        if matches!(record.ending, Ending::Ran) {
            record.ending = Ending::Skipped(why);
        }
    });
    finish(scenario);
}

fn probe() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let windows = crate::probe::open_windows();
    check(
        "a window opens",
        !windows.is_empty(),
        format!("{} windows", windows.len()),
    );
    let Some(controller) = windows.first().cloned() else {
        give_up("probe", "a window opens");
        return;
    };
    probe_window(&controller);
    probe_app::run(mtm);
}

/// The sidebar's first symbol and title start level with the tabs' top edge, which sits on its safe area's top.
fn check_sidebar_top(controller: &window::WindowController) {
    let (tabs, safe, sidebar) = crate::probe::sidebar_top(controller);
    check(
        "the sidebar's symbols and title start level with the tabs",
        (tabs - safe).abs() < 0.5 && (sidebar - (safe + crate::probe::SIDEBAR_RAISE)).abs() < 0.5,
        format!("tabs at {tabs:.1}, safe area at {safe:.1}, sidebar at {sidebar:.1}"),
    );
}

/// The sidebar's width in a new window: the activity bar and the panel beside it.
pub(crate) const DEFAULT_SIDEBAR: f64 = crate::probe::ACTIVITY_WIDTH + crate::probe::PANEL_DEFAULT_WIDTH;
/// The settings symbol the activity bar has below the panels' symbols.
pub(crate) const SETTINGS_BUTTON: usize = 1;

/// The panels, the sidebar and the tabs of the first window.
fn probe_window(controller: &window::WindowController) {
    let seen = crate::probe::inspect(controller);
    check(
        "the sidebar starts at its default width",
        (seen.sidebar_width - DEFAULT_SIDEBAR).abs() < 2.0,
        format!("{} pt", seen.sidebar_width),
    );
    check(
        "the activity bar has a symbol per panel and settings",
        seen.activity_buttons == Panel::ALL.len() + SETTINGS_BUTTON,
        format!("{} buttons", seen.activity_buttons),
    );
    check(
        "the files panel shows first",
        seen.panel == Some(Panel::Files) && seen.panel_title == Panel::Files.title(),
        seen.panel_title.clone(),
    );
    check_sidebar_top(controller);
    controller.sidebar().activate_panel(Panel::Agents);
    let seen = crate::probe::inspect(controller);
    check(
        "another panel replaces it",
        seen.panel == Some(Panel::Agents) && seen.panel_title == Panel::Agents.title(),
        seen.panel_title.clone(),
    );
    controller.sidebar().activate_panel(Panel::Agents);
    let again = crate::probe::inspect(controller).panel;
    let width = crate::probe::inspect(controller).sidebar_width;
    check(
        "a click on the active symbol keeps its panel open",
        again == Some(Panel::Agents),
        format!("{again:?}"),
    );
    check(
        "the panel keeps its width",
        (width - DEFAULT_SIDEBAR).abs() < 2.0,
        format!("{width} pt"),
    );
    check("the welcome tab is open", seen.tabs == 1, format!("{} tabs", seen.tabs));
    probe_symbol_menu(controller);
    let expected = ["Neue Datei", "Terminal", "Browser", "Auftrag", "Willkommen"].map(t);
    check(
        "the new tab menu offers every kind",
        expected
            .iter()
            .all(|title| seen.new_tab_items.iter().any(|item| item == title)),
        seen.new_tab_items.join(", "),
    );
    if let Some(window) = controller.window() {
        snapshot(&window, "probe-window");
    }
}

/// The ticked items of the context menu of `panel`'s symbol, by title, and the titles of those that are enabled.
fn symbol_menu_state(controller: &window::WindowController, panel: Panel) -> (Vec<String>, Vec<String>) {
    let Some(menu) = crate::probe::activity_menu(controller, panel) else {
        return (vec![], vec![]);
    };
    menu.update();
    let items: Vec<_> = menu.itemArray().iter().collect();
    let titles = |keep: &dyn Fn(&objc2_app_kit::NSMenuItem) -> bool| {
        items
            .iter()
            .filter(|item| keep(item))
            .map(|item| item.title().to_string())
            .collect::<Vec<_>>()
    };
    (
        titles(&|item| item.state() == objc2_app_kit::NSControlStateValueOn),
        titles(&|item| item.isEnabled()),
    )
}

/// The symbols' context menu hides a symbol for good and shows it again; the panel that showed gives way, and the
/// last symbol stays.
fn probe_symbol_menu(controller: &window::WindowController) {
    let titles: Vec<String> = crate::probe::choosable_panels()
        .map(|p| p.title().to_string())
        .collect();
    let (ticked, _) = symbol_menu_state(controller, Panel::Git);
    check(
        "a right click on a symbol offers every panel, each ticked",
        ticked == titles,
        ticked.join(", "),
    );
    controller.sidebar().activate_panel(Panel::Git);
    window::toggle_activity_symbol(&crate::window::app(), Panel::Git);
    let stored = ide_core::settings::Settings::load_user().get(&ide_ui_settings::keys::HIDDEN_PANELS);
    let after = crate::probe::inspect(controller).panel;
    check(
        "hiding the shown panel's symbol hides it, remembers that and shows the first panel left",
        !crate::probe::shown_symbols(controller).contains(&Panel::Git)
            && stored == ["git"]
            && after == Some(Panel::Files),
        format!(
            "{:?}, stored {stored:?}, showing {after:?}",
            crate::probe::shown_symbols(controller)
        ),
    );
    for panel in [
        Panel::Files,
        Panel::Search,
        Panel::Agents,
        Panel::Tests,
        Panel::Debug,
        Panel::Containers,
        Panel::Leitstand,
        Panel::Automation,
    ] {
        window::toggle_activity_symbol(&crate::window::app(), panel);
    }
    let (ticked, enabled) = symbol_menu_state(controller, Panel::Ci);
    // The workspaces' symbol switches workspaces and does not count among the panels'.
    check(
        "the last symbol stays and its item cannot hide it",
        crate::probe::shown_symbols(controller) == [Panel::Workspaces, Panel::Ci]
            && ticked == [Panel::Workspaces.title(), Panel::Ci.title()]
            && !enabled.iter().any(|title| title == Panel::Ci.title()),
        format!(
            "{:?}, ticked {ticked:?}, enabled {enabled:?}",
            crate::probe::shown_symbols(controller)
        ),
    );
    if let Some(window) = controller.window() {
        window.displayIfNeeded();
        snapshot(&window, "probe-symbols-hidden");
    }
    for panel in [
        Panel::Files,
        Panel::Search,
        Panel::Agents,
        Panel::Git,
        Panel::Tests,
        Panel::Debug,
        Panel::Containers,
        Panel::Leitstand,
        Panel::Automation,
    ] {
        window::toggle_activity_symbol(&crate::window::app(), panel);
    }
    controller.sidebar().activate_panel(Panel::Agents);
    check(
        "every symbol comes back",
        crate::probe::shown_symbols(controller) == crate::probe::choosable_panels().collect::<Vec<_>>(),
        format!("{:?}", crate::probe::shown_symbols(controller)),
    );
    window::toggle_activity_symbol(&crate::window::app(), Panel::Workspaces);
    let off = (
        crate::probe::shown_symbols(controller),
        crate::probe::workspaces_rule_shown(controller),
    );
    window::toggle_activity_symbol(&crate::window::app(), Panel::Workspaces);
    let on = (
        crate::probe::shown_symbols(controller),
        crate::probe::workspaces_rule_shown(controller),
    );
    check(
        "hiding the workspaces' symbol takes its line with it, and showing it brings both back",
        !off.0.contains(&Panel::Workspaces)
            && !off.1
            && on.0 == crate::probe::choosable_panels().collect::<Vec<_>>()
            && on.1,
        format!("{off:?} → {on:?}"),
    );
}

/// The tree lists the folder's top without ignored entries, with them while the setting is on, and then the watcher's
/// update and quick open's answer.
fn probe_ignored(root: PathBuf) {
    let rows_of = |root: &Path| window::for_project(root).map_or(0, |c| crate::probe::tree_rows(&c));
    let rows = rows_of(&root);
    check(
        "the tree lists the folder's top without ignored entries",
        rows == 3,
        format!("{rows} rows"),
    );
    window::show_ignored_files(&crate::window::app(), true);
    let probe = root.clone();
    helpers::wait_until(
        move || rows_of(&probe) > rows,
        move |_| {
            let shown = rows_of(&root);
            window::show_ignored_files(&crate::window::app(), false);
            let probe = root.clone();
            helpers::wait_until(
                move || rows_of(&probe) == rows,
                move |_| {
                    check(
                        "the setting for ignored files lists them in the tree and leaves them out again",
                        shown == rows + 1 && rows_of(&root) == rows,
                        format!("{shown} rows with them, {} without", rows_of(&root)),
                    );
                    let _ = std::fs::write(root.join("added.txt"), "new\n");
                    if let Some(controller) = window::for_project(&root) {
                        crate::probe::quick_open_with(&controller, "main");
                    }
                    let probe = root.clone();
                    helpers::wait_until(
                        move || {
                            window::for_project(&probe).is_some_and(|c| {
                                crate::probe::tree_rows(&c) > rows
                                    && crate::probe::quick_open_hits(&c).iter().any(|hit| hit == "src/main.rs")
                            })
                        },
                        move |_| probe_project(root, rows),
                    );
                },
            );
        },
    );
}

/// Checks that no window of the app, the trust sheet and the settings window among them, catches a click, which would
/// make the app the active one (see `application`).
fn clicks_pass_through(mtm: MainThreadMarker) {
    let windows = NSApplication::sharedApplication(mtm).windows();
    let catching: Vec<String> = windows
        .iter()
        .filter(|w| w.isVisible() && !w.ignoresMouseEvents())
        .map(|w| w.class().name().to_string_lossy().into_owned())
        .collect();
    let visible = windows.iter().filter(|w| w.isVisible()).count();
    check(
        "every window lets clicks through",
        visible > 1 && catching.is_empty(),
        format!("{visible} visible, catching clicks: {}", catching.join(", ")),
    );
}

/// What the folder's window shows a moment later: the watcher's update, quick open's answer and an editor tab.
fn probe_project(root: PathBuf, rows_before: isize) {
    let Some(controller) = crate::probe::open_windows()
        .into_iter()
        .find(|w| w.folder().project().as_ref() == Some(&root))
    else {
        give_up("probe", "the folder's window is open");
        return;
    };
    let rows = crate::probe::tree_rows(&controller);
    check(
        "a file created outside shows up in the tree",
        rows > rows_before,
        format!("{rows_before} then {rows}"),
    );
    let hits = crate::probe::quick_open_hits(&controller);
    check(
        "open quickly finds a file by a few letters",
        hits.iter().any(|hit| hit == "src/main.rs"),
        hits.join(", "),
    );
    let tabs = crate::probe::tab_count(&controller);
    controller.tabs().open_file(&root.join("src/main.rs"));
    controller.tabs().open_file(&root.join("src/main.rs"));
    check(
        "a file opens once in an editor tab",
        crate::probe::tab_count(&controller) == tabs + 1,
        format!("{tabs} then {}", crate::probe::tab_count(&controller)),
    );
    let windows = controller.tabs().windows();
    let front = controller.window();
    let sidebar = crate::probe::sidebar_window(&controller);
    check(
        "the file opens in a native tab of its own, which has the sidebar, and the tab bar shows",
        windows.len() == 2
            && windows
                .last()
                .zip(front.as_ref())
                .is_some_and(|(last, front)| std::ptr::eq(&**last, &**front))
            && sidebar
                .zip(front.as_ref())
                .is_some_and(|(sidebar, front)| std::ptr::eq(&*sidebar, &**front))
            && crate::probe::tab_bar_visible(&controller)
            && windows
                .first()
                .and_then(|w| w.tabbedWindows())
                .is_some_and(|tabbed| tabbed.count() == 2),
        format!("{:?}", crate::probe::window_tabs(&controller)),
    );
    let file = root.join("src/main.rs");
    if let Some(editor) = editor_in(&controller, &file) {
        // A file opens with the caret at its start.
        editor.setSelectedRange(objc2_foundation::NSRange::new(editor.string().length(), 0));
        type_into(&editor, "\nfn later() {");
        ide_ui_editor::probe::type_newline(&editor);
        type_into(&editor, "let x = 1;");
    }
    let (folder, typed) = (root.clone(), file.clone());
    helpers::wait_until(
        move || {
            window::for_project(&folder)
                .and_then(|c| editor_in(&c, &typed))
                .is_some_and(|editor| {
                    ide_ui_editor::probe::keyword_coloured(&editor, &editor.document().text().to_string())
                })
        },
        move |_| probe_editor(root, file),
    );
}

/// The editor a moment after typing: colours, indentation, the dirty mark and saving.
fn probe_editor(root: PathBuf, file: PathBuf) {
    let Some(controller) = crate::probe::open_windows()
        .into_iter()
        .find(|w| w.folder().project().as_ref() == Some(&root))
    else {
        give_up("probe", "the folder's window is open");
        return;
    };
    let Some(editor) = editor_in(&controller, &file) else {
        return give_up("probe", "the editor of the opened file is found");
    };
    let text = editor.document().text().to_string();
    check(
        "a new line after a brace is indented and the brace closed",
        text.contains("fn later() {\n    let x = 1;\n}"),
        text.clone(),
    );
    check(
        "keywords get a colour of their own, also below a line with umlauts",
        ide_ui_editor::probe::keyword_coloured(&editor, &text),
        "",
    );
    let second = text
        .split_inclusive('\n')
        .next()
        .map(|line| line.encode_utf16().count());
    check(
        "a line starts where the view counts it, also below a line with umlauts",
        editor.line_start(1) == second,
        format!("{:?} for {second:?}", editor.line_start(1)),
    );
    check("typing marks the file unsaved", editor.document().is_dirty(), "");
    ide_ui_editor::probe::save_view(&editor);
    let disk = std::fs::read_to_string(&file).unwrap_or_default();
    check(
        "saving writes the text and clears the mark",
        disk == text && !editor.document().is_dirty(),
        disk,
    );
    if let Some(window) = controller.window() {
        snapshot(&window, "probe-project");
    }
    probe_app::probe_markdown();
}

/// Types `text` into `editor` the way the keyboard does, character by character.
fn type_into(editor: &crate::editor::EditorTextView, text: &str) {
    for c in text.chars() {
        if c == '\n' {
            ide_ui_editor::probe::type_newline(editor);
        } else {
            ide_ui_editor::probe::type_text(editor, &c.to_string());
        }
    }
}

fn first_window() -> Option<Retained<window::WindowController>> {
    crate::probe::open_windows().first().cloned()
}

/// Saves a picture of `window` as `<report folder>/<name>.png`: a real capture of just this window by
/// `screencapture`, else AppKit's own drawing, which leaves out layer content such as TextKit 2 text and glass.
pub(crate) fn snapshot(window: &objc2_app_kit::NSWindow, name: &str) {
    let Some(path) = picture_path(name) else {
        return;
    };
    window.displayIfNeeded();
    flush_to_screen();
    if !capture(&["-o", "-l", &window.windowNumber().to_string()], &path) {
        draw_window(window, &path);
    }
}

/// Saves AppKit's own drawing of `window` as `<report folder>/<name>.png`, without its glass and layer content.
pub(crate) fn drawn_snapshot(window: &objc2_app_kit::NSWindow, name: &str) {
    if let Some(path) = picture_path(name) {
        draw_window(window, &path);
    }
}

/// Where the picture `name` goes, beside the report; none when the run takes no pictures, with
/// `IDE_SELFTEST_NO_PICTURES` set.
pub(crate) fn picture_path(name: &str) -> Option<PathBuf> {
    if std::env::var_os("IDE_SELFTEST_NO_PICTURES").is_some() {
        return None;
    }
    let report = std::env::var_os("IDE_SELFTEST_REPORT")?;
    Some(PathBuf::from(report).with_file_name(format!("{name}.png")))
}

/// How long `screencapture` may take before the picture counts as failed.
const CAPTURE_LIMIT: Duration = Duration::from_secs(15);

/// Has `screencapture` save what `args` select to `path`, as the only selftest run on this Mac doing so: captures of
/// several runs at once queue up in the system's capture service, up to seconds each. False if it failed or took too
/// long.
pub(crate) fn capture(args: &[&str], path: &Path) -> bool {
    let _turn = capture_turn();
    let Ok(mut child) = std::process::Command::new("/usr/sbin/screencapture")
        .arg("-x")
        .args(args)
        .arg(path)
        .stdin(std::process::Stdio::null())
        .spawn()
    else {
        return false;
    };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success() && path.exists(),
            // `screencapture` tells its end only by exiting, and `try_wait` cannot block with a limit.
            Ok(None) if started.elapsed() < CAPTURE_LIMIT => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// The lock in the user's temporary folder that a run holds while it captures; without it, the run captures at once.
fn capture_turn() -> Option<std::fs::File> {
    let lock = std::env::temp_dir().join(format!("{}.selftest-capture.lock", ide_product::BUNDLE_ID));
    let file = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock)
        .ok()?;
    file.lock().ok()?;
    Some(file)
}

/// Hands pending drawing to the window server now: `screencapture` reads what it shows, which otherwise lags until the
/// run loop commits Core Animation's transaction.
pub(crate) fn flush_to_screen() {
    if let Some(class) = objc2::runtime::AnyClass::get(c"CATransaction") {
        // SAFETY: `+[CATransaction flush]` takes no arguments and returns nothing.
        let _: () = unsafe { objc2::msg_send![class, flush] };
    }
    // The window server composites the committed layers out of process and tells the app nothing when it has.
    std::thread::sleep(Duration::from_millis(50));
}

fn draw_window(window: &objc2_app_kit::NSWindow, path: &std::path::Path) {
    let Some(content) = window.contentView() else { return };
    // SAFETY: The window's frame view, which draws the title bar and toolbar, outlives this call like the window.
    let view = unsafe { content.superview() }.unwrap_or(content);
    let bounds = view.bounds();
    let Some(bitmap) = view.bitmapImageRepForCachingDisplayInRect(bounds) else {
        return;
    };
    view.cacheDisplayInRect_toBitmapImageRep(bounds, &bitmap);
    // SAFETY: An empty properties dictionary is valid for PNG.
    let data = unsafe {
        bitmap.representationUsingType_properties(
            objc2_app_kit::NSBitmapImageFileType::PNG,
            &objc2_foundation::NSDictionary::new(),
        )
    };
    if let Some(data) = data {
        let _ = std::fs::write(path, data.to_vec());
    }
}

/// Writes the checks so far to `IDE_SELFTEST_REPORT`, whole or not at all.
fn write_report(scenario: &str) {
    let (checks, ending) = CHECKS.with(|record| {
        let record = record.borrow();
        let checks = record
            .checks
            .iter()
            .map(|c| {
                format!(
                    r#"{{"name": {}, "ok": {}, "detail": {}}}"#,
                    json_string(c.name),
                    c.ok,
                    json_string(&c.detail)
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let ending = match &record.ending {
            Ending::Ran => json_string("ran"),
            Ending::Skipped(why) => format!(r#"{{"skipped": {}}}"#, json_string(why)),
            Ending::GaveUp(why) => format!(r#"{{"gave_up": {}}}"#, json_string(why)),
        };
        (checks, ending)
    });
    let report = format!(
        r#"{{"scenario": {}, "appearance": "{}", "ending": {ending}, "checks": [{checks}]}}"#,
        json_string(scenario),
        appearance()
    );
    if let Some(path) = std::env::var_os("IDE_SELFTEST_REPORT") {
        let path = PathBuf::from(path);
        let partial = path.with_extension("partial");
        if let Err(error) = std::fs::write(&partial, report).and_then(|()| std::fs::rename(&partial, &path)) {
            crate::diag::report("selftest report", error);
        }
    }
}

/// `light` or `dark`, the app's appearance, with `-dictation` in a build with dictation, whose settings have a tab
/// more; the runner keeps its accepted window pictures by it.
fn appearance() -> &'static str {
    use objc2_app_kit::{NSAppearanceNameAqua, NSAppearanceNameDarkAqua};
    let dictation = cfg!(feature = "dictation");
    let Some(mtm) = MainThreadMarker::new() else {
        return if dictation { "light-dictation" } else { "light" };
    };
    // SAFETY: The appearance names are constants AppKit defines for the life of the process.
    let (aqua, dark) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
    let names = objc2_foundation::NSArray::from_slice(&[aqua, dark]);
    let best = NSApplication::sharedApplication(mtm)
        .effectiveAppearance()
        .bestMatchFromAppearancesWithNames(&names);
    match (best.as_deref() == Some(dark), dictation) {
        (true, true) => "dark-dictation",
        (true, false) => "dark",
        (false, true) => "light-dictation",
        (false, false) => "light",
    }
}

fn json_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
