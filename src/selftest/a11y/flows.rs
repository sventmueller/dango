//! The main tasks with the keyboard alone, through key presses to the window: staging and committing from the Git
//! panel, Open Quickly, a new tab with ⌘T, the next panel, a prompt to an agent (the test agent of `ide_acp`),
//! comments on a plan (`plan`), and opening a folder with ⌘O and from the welcome tab. On the way, the sheet the
//! secrets check shows before a commit.

use std::cell::Cell;
use std::path::PathBuf;
use std::time::Duration;

use ide_process::Supervisor;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSSavePanel, NSTextField, NSView, NSWindow};

use super::super::git::sheet_ready;
use super::super::helpers::gitleaks_installed;
use super::super::helpers::{wait_until, wait_within, when_alert_shows};
use super::{end, keys, walk, window_of};
use crate::selftest::check;
use crate::window::{Panel, WindowController};
use ide_ui_git::probe as git;

pub(crate) const CREDENTIALS: &str = "credentials.txt";
/// An access key in the shape gitleaks' `aws-access-token` rule looks for; it opens nothing.
pub(crate) const FAKE_KEY: &str = "aws_access_key_id = AKIAQYLPMN5HHHFPZAM2\n";
/// A folder the welcome tab lists among the recent ones.
pub(crate) const RECENT: &str = "a11y-recent";
const MESSAGE: &str = "Commit by keyboard";
const REGISTRY: &str = include_str!("../../../crates/ide-acp/tests/fixtures/registry.json");
/// The place of Gemini in the "+" menu, played by the test agent.
const GEMINI: usize = 1;
const PROMPT: &str = "hello";

const NONE: NSEventModifierFlags = NSEventModifierFlags::empty();
const COMMAND: NSEventModifierFlags = NSEventModifierFlags::Command;
const RETURN: (&str, u16) = ("\r", 36);
const ESCAPE: (&str, u16) = ("\u{1b}", 53);
const TAB: (&str, u16) = ("\t", 48);
const SPACE: (&str, u16) = (" ", 49);
const DOWN: (&str, u16) = ("\u{f701}", 125);

/// The panel window in front of `controller`'s window, such as Open Quickly.
pub(crate) fn child_panel(controller: &WindowController) -> Option<Retained<NSWindow>> {
    let window = controller.window()?;
    let children = window.childWindows()?;
    children.iter().find(|child| child.isVisible())
}

fn class_of_focus(window: &NSWindow) -> String {
    keys::focused(window).map_or_else(|| "nothing".to_string(), |view| class_name(&view))
}

/// The class of `view`, without the subclass key-value observing puts in its place.
fn class_name(view: &NSView) -> String {
    let name = view.class().name().to_string_lossy().into_owned();
    name.strip_prefix("NSKVONotifying_")
        .map_or(name.clone(), str::to_string)
}

/// Presses Tab in `window` until the view with the focus is of `class`, at most `limit` times; whether it got there,
/// and the views the focus went through.
fn tab_to(window: &NSWindow, class: &str, limit: usize) -> (bool, String) {
    let mut seen = vec![class_of_focus(window)];
    for _ in 0..limit {
        if seen.last().is_some_and(|last| last == class) {
            break;
        }
        let _ = keys::press(window, TAB.0, TAB.1, NONE);
        let now = class_of_focus(window);
        if seen.last() != Some(&now) {
            seen.push(now);
        }
    }
    (seen.last().is_some_and(|last| last == class), seen.join(" → "))
}

/// ⌃Tab, or ⌃⇧Tab with `back`, in `window`, whose focus is in a text view of `class` that types Tab: whether the
/// focus went to another view without a tab typed, and where it went.
fn control_tab_leaves(window: &NSWindow, class: &str, back: bool) -> (bool, String) {
    let text = keys::focused(window)
        .filter(|view| class_name(view) == class)
        .and_then(|view| view.downcast::<objc2_app_kit::NSTextView>().ok());
    let Some(text) = text else {
        return (
            false,
            format!("the focus is on {}, not {class}", class_of_focus(window)),
        );
    };
    let before = text.string().to_string();
    let modifiers = if back {
        NSEventModifierFlags::Control | NSEventModifierFlags::Shift
    } else {
        NSEventModifierFlags::Control
    };
    let went = keys::press(window, TAB.0, TAB.1, modifiers);
    let typed = text.string().to_string() != before;
    let arrived = class_of_focus(window);
    (
        arrived != class && arrived != "nothing" && !typed,
        format!("to {went}, from {class} to {arrived}, tab typed {typed}"),
    )
}

/// ⌘2 puts the focus into the search field; ⌘4 shows the Git panel, Tab reaches its list, Space stages the row Down
/// selected, Tab reaches the message, and ⌘↩ commits what was typed there; `then` goes on.
pub(crate) fn commit(root: PathBuf, then: fn(PathBuf)) {
    let Some(controller) = window_of(&root) else {
        return crate::selftest::helpers::gone();
    };
    let Some(window) = controller.window() else {
        return crate::selftest::helpers::gone();
    };
    controller.sidebar().activate_panel(Panel::Files);
    let went = keys::press(&window, "2", 19, COMMAND);
    let field = keys::focused(&window).and_then(|view| view.downcast::<NSTextField>().ok());
    check(
        "⌘2 shows the search panel with the focus in its field",
        crate::probe::inspect(&controller).panel == Some(Panel::Search)
            && field.is_some_and(|field| field.isEditable()),
        format!("to {went}, focus on {}", class_of_focus(&window)),
    );
    let went = keys::press(&window, "4", 21, COMMAND);
    check(
        "⌘4 shows the Git panel with the focus in it",
        crate::probe::inspect(&controller).panel == Some(Panel::Git) && class_of_focus(&window).starts_with("IDEGit"),
        format!("to {went}, focus on {}", class_of_focus(&window)),
    );
    let (reached, path) = tab_to(&window, "IDEGitOutlineView", 40);
    check("Tab reaches the list of changes", reached, path);
    // The first row is the section of changes.
    let _ = keys::press(&window, DOWN.0, DOWN.1, NONE);
    let _ = keys::press(&window, SPACE.0, SPACE.1, NONE);
    let changes = git::seen(&controller).map_or(0, |s| s.changes.len());
    let probe = root.clone();
    wait_until(
        move || {
            window_of(&probe)
                .and_then(|c| git::seen(&c))
                .is_some_and(|s| changes > 0 && s.staged.len() == changes)
        },
        move |ok| {
            let staged = window_of(&root)
                .and_then(|c| git::seen(&c))
                .map_or(0, |s| s.staged.len());
            check(
                "Space on the section of changes stages all its files",
                ok,
                format!("{staged} of {changes} staged"),
            );
            if let Some(controller) = window_of(&root) {
                git::unstage_all(&controller);
            }
            let probe = root.clone();
            wait_until(
                move || {
                    window_of(&probe)
                        .and_then(|c| git::seen(&c))
                        .is_some_and(|s| s.staged.is_empty())
                },
                move |_| stage_one(root, then),
            );
        },
    );
}

/// Down to the first file below the section of changes, and Space stages it alone.
fn stage_one(root: PathBuf, then: fn(PathBuf)) {
    let Some(window) = window_of(&root).and_then(|c| c.window()) else {
        return crate::selftest::helpers::gone();
    };
    let selected = || {
        keys::focused(&window)
            .and_then(|view| view.downcast::<objc2_app_kit::NSTableView>().ok())
            .map_or(-1, |table| table.selectedRow())
    };
    for _ in 0..3 {
        if selected() >= 1 {
            break;
        }
        let _ = keys::press(&window, DOWN.0, DOWN.1, NONE);
    }
    let row = selected();
    let _ = keys::press(&window, SPACE.0, SPACE.1, NONE);
    let probe = root.clone();
    wait_until(
        move || {
            window_of(&probe)
                .and_then(|c| git::seen(&c))
                .is_some_and(|s| !s.staged.is_empty())
        },
        move |ok| {
            let staged = window_of(&root)
                .and_then(|c| git::seen(&c))
                .map_or(0, |s| s.staged.len());
            check(
                "Space stages the selected file alone",
                ok && staged == 1,
                format!("row {row} selected, {staged} staged"),
            );
            type_message(root, then);
        },
    );
}

fn type_message(root: PathBuf, then: fn(PathBuf)) {
    let Some(controller) = window_of(&root) else {
        return crate::selftest::helpers::gone();
    };
    let Some(window) = controller.window() else {
        return crate::selftest::helpers::gone();
    };
    let (reached, path) = tab_to(&window, "IDEGitCommitTextView", 20);
    check("Tab reaches the commit message", reached, path);
    keys::type_keys(&window, MESSAGE);
    let _ = keys::press(&window, RETURN.0, RETURN.1, COMMAND);
    let probe = root.clone();
    wait_until(
        move || {
            window_of(&probe)
                .and_then(|c| git::seen(&c))
                .is_some_and(|s| !s.busy && s.top.is_some_and(|(subject, _)| subject == MESSAGE))
        },
        move |ok| {
            let top = window_of(&root).and_then(|c| git::seen(&c)).and_then(|s| s.top);
            check("⌘↩ commits the typed message", ok, format!("{top:?}"));
            secrets(root, then);
        },
    );
}

/// A staged access key: the secrets check stops the commit with a sheet, if gitleaks is installed, and Esc cancels.
fn secrets(root: PathBuf, then: fn(PathBuf)) {
    if let Err(error) = std::fs::write(root.join(CREDENTIALS), FAKE_KEY) {
        check("the file with the access key is written", false, error.to_string());
        return then(root);
    }
    let probe = root.clone();
    let file = root.join(CREDENTIALS);
    wait_until(
        move || {
            window_of(&probe)
                .and_then(|c| git::seen(&c))
                .is_some_and(|s| s.changes.contains(&file))
        },
        move |ok| {
            let Some(controller) = window_of(&root) else {
                return crate::selftest::helpers::gone();
            };
            if !ok || !gitleaks_installed() {
                check(
                    "the secrets sheet shows before a commit",
                    true,
                    "gitleaks is not installed",
                );
                return then(root);
            }
            git::stage(&controller, &root.join(CREDENTIALS));
            let probe = root.clone();
            let file = root.join(CREDENTIALS);
            wait_until(
                move || {
                    window_of(&probe)
                        .and_then(|c| git::seen(&c))
                        .is_some_and(|s| s.staged.contains(&file))
                },
                move |_| {
                    if let Some(controller) = window_of(&root) {
                        git::commit(&controller, "Add credentials");
                    }
                    let probe = root.clone();
                    wait_until(
                        move || window_of(&probe).is_some_and(|c| sheet_ready(&c)),
                        move |ok| secrets_sheet(root, ok, then),
                    );
                },
            );
        },
    );
}

fn secrets_sheet(root: PathBuf, ok: bool, then: fn(PathBuf)) {
    check("the secrets check stops the commit with a sheet", ok, "");
    walk("the secrets sheet misses nothing");
    let Some(controller) = window_of(&root) else {
        return crate::selftest::helpers::gone();
    };
    if let Some(sheet) = controller.window().and_then(|w| w.attachedSheet()) {
        let _ = keys::press(&sheet, ESCAPE.0, ESCAPE.1, NONE);
    }
    let probe = root.clone();
    wait_until(
        move || window_of(&probe).is_some_and(|c| !crate::probe::has_sheet(&c)),
        move |ok| {
            check("Esc cancels the secrets sheet", ok, "");
            then(root);
        },
    );
}

/// The flows after the states: Open Quickly, a new tab, the next panel, a prompt, a plan, opening a folder.
pub(crate) fn start(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return crate::selftest::helpers::gone();
    };
    let Some(window) = controller.window() else {
        return crate::selftest::helpers::gone();
    };
    let went = keys::press(&window, "p", 35, COMMAND);
    let Some(panel) = child_panel(&controller) else {
        check("⌘P opens Open Quickly", false, format!("to {went}"));
        return new_tab(root);
    };
    keys::type_keys(&panel, "readme");
    let probe = root.clone();
    wait_until(
        move || {
            window_of(&probe).is_some_and(|c| {
                crate::probe::quick_open_hits(&c)
                    .first()
                    .is_some_and(|h| h == "README.md")
            })
        },
        move |ok| {
            check("typing into Open Quickly finds the file", ok, "");
            let Some(controller) = window_of(&root) else {
                return crate::selftest::helpers::gone();
            };
            if let Some(panel) = child_panel(&controller) {
                let _ = keys::press(&panel, RETURN.0, RETURN.1, NONE);
            }
            let titles = crate::probe::tab_titles(&controller);
            let selected = controller.tabs().selected();
            let opened = controller.tabs().with_key(&root.join("README.md").to_string_lossy());
            let focus = controller.window().map(|w| class_of_focus(&w)).unwrap_or_default();
            check(
                "Return opens the file with the focus in its editor",
                opened.is_some() && opened == selected && focus == "IDEEditorTextView",
                format!("{} with focus on {focus}", titles.join(", ")),
            );
            if let Some(window) = controller.window() {
                let (left, detail) = control_tab_leaves(&window, "IDEEditorTextView", false);
                check("⌃Tab leaves the editor without typing a tab", left, detail);
            }
            new_tab(root);
        },
    );
}

/// ⌘T from the keyboard opens the menu of new tabs below the tab bar's "+", which AppKit's menu then lets the arrow
/// keys walk; no tab opens before an entry is chosen.
fn new_tab(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return crate::selftest::helpers::gone();
    };
    let Some(window) = controller.window() else {
        return crate::selftest::helpers::gone();
    };
    crate::probe::record_new_tab_menu(&controller);
    let before = crate::probe::tab_count(&controller);
    let went = keys::press(&window, "t", 17, COMMAND);
    let shown = crate::probe::new_tab_menu_recorded(&controller);
    check(
        "⌘T opens the menu of new tabs below the +, without a tab",
        shown == Some(true) && crate::probe::tab_count(&controller) == before,
        format!(
            "to {went}, menu {shown:?}, {before} then {} documents",
            crate::probe::tab_count(&controller)
        ),
    );
    next_panel(root);
}

/// ⌥⌘` moves the focus to the other document of a tab that shows two.
fn next_panel(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return crate::selftest::helpers::gone();
    };
    if let Some(notes) = controller.tabs().with_key(&root.join("notes.txt").to_string_lossy()) {
        controller.tabs().select(notes);
    }
    let Some(window) = controller.window() else {
        return crate::selftest::helpers::gone();
    };
    let before = controller.tabs().selected();
    // The menu shows the shortcut in the keyboard layout's own key, as ⌥⌘< on a German one.
    let (key, modifiers) = keys::shortcut_of(&window, objc2::sel!(ideFocusNextPanel:))
        .unwrap_or(("`".into(), NSEventModifierFlags::Option | COMMAND));
    let went = keys::press(&window, &key, 0, modifiers);
    let after = controller.tabs().selected();
    let focus = class_of_focus(&window);
    check(
        "⌥⌘` moves the focus to the other document of the tab",
        before.is_some() && after.is_some() && before != after && focus != "nothing",
        format!("{key:?} to {went}, {before:?} then {after:?}, focus on {focus}"),
    );
    prompt(root);
}

/// The test agent of `ide_acp` started for this folder with its scenario `basic`.
fn test_launch(root: &std::path::Path) -> Option<ide_acp::Launch> {
    Some(ide_acp::Launch::new(
        "test",
        "Test",
        std::env::current_exe().ok()?,
        Vec::new(),
        vec![
            ("IDE_ACP_TEST_AGENT".into(), "basic".into()),
            ("PATH".into(), "/usr/bin:/bin".into()),
        ],
        root,
    ))
}

/// ⌘Esc puts the focus in the composer of the AI tab, where the prompt is typed and Return sends it.
fn prompt(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return crate::selftest::helpers::gone();
    };
    if let Ok(register) = ide_acp::Register::parse(REGISTRY) {
        ide_ui_agent::probe::set_test_register(register);
    }
    ide_ui_agent::probe::set_test_launch(test_launch(&root));
    let Some(tab) = ide_ui_agent::open_preset(&ide_ui_agent::state(), &controller, GEMINI) else {
        check("an AI tab with the test agent opens", false, "");
        return open_folder(root);
    };
    let key = tab.key;
    let live = move || {
        ide_ui_agent::all(&ide_ui_agent::state())
            .into_iter()
            .any(|t| t.key == key && ide_ui_agent::probe::tab(&t).is_live())
    };
    wait_until(live, move |ok| {
        check("the test agent's session opens", ok, "");
        let Some(controller) = window_of(&root) else {
            return crate::selftest::helpers::gone();
        };
        let Some(window) = controller.window() else {
            return crate::selftest::helpers::gone();
        };
        let went = keys::press(&window, ESCAPE.0, ESCAPE.1, COMMAND);
        let focus = class_of_focus(&window);
        check(
            "⌘Esc puts the focus in the composer",
            focus == "IDEAgentComposerText",
            format!("to {went}, focus on {focus}"),
        );
        keys::type_keys(&window, PROMPT);
        let _ = keys::press(&window, RETURN.0, RETURN.1, NONE);
        let sent = move || {
            ide_ui_agent::all(&ide_ui_agent::state()).into_iter().any(|t| {
                t.key == key
                    && t.snapshot()
                        .entries(&ide_thread::Lane::Main)
                        .iter()
                        .any(|e| matches!(&e.kind, ide_thread::EntryKind::UserMessage(m) if m.text.trim() == PROMPT))
            })
        };
        wait_until(sent, move |ok| {
            check("Return sends the typed prompt", ok, "");
            if let Some(window) = window_of(&root).and_then(|c| c.window()) {
                let composer = "IDEAgentComposerText";
                let (back, detail) = control_tab_leaves(&window, composer, true);
                let _ = keys::press(&window, TAB.0, TAB.1, NONE);
                let returned = class_of_focus(&window) == composer;
                check(
                    "⌃⇧Tab leaves the message field for the view before it, from where Tab comes back",
                    back && returned,
                    format!("{detail}; Tab comes back {returned}"),
                );
                let (on, detail) = control_tab_leaves(&window, composer, false);
                check("⌃Tab leaves the message field for the view after it", on, detail);
                let (free, detail) = tab_keys_free(&window);
                check(
                    "AppKit's items for the next and previous window tab leave ⌃Tab and ⌃⇧Tab to the focus",
                    free,
                    detail,
                );
            }
            super::plan::start(root, open_folder);
        });
    });
}

/// Whether the Window menu has items with the actions of AppKit's "Show Next Tab" and "Show Previous Tab" without ⌃Tab
/// and ⌃⇧Tab, so that AppKit, which adds its own with those keys where they are missing, leaves the keys alone.
fn tab_keys_free(window: &NSWindow) -> (bool, String) {
    let app = NSApplication::sharedApplication(MainThreadMarker::from(window));
    let items: Vec<_> = app
        .windowsMenu()
        .map(|menu| menu.itemArray().to_vec())
        .unwrap_or_default();
    let mut free = true;
    let mut found = Vec::new();
    for action in [objc2::sel!(selectNextTab:), objc2::sel!(selectPreviousTab:)] {
        let key = items
            .iter()
            .find(|item| item.action() == Some(action))
            .map(|item| item.keyEquivalent().to_string());
        free &= key.as_deref().is_some_and(|key| key != "\t");
        found.push(format!("{}: {key:?}", action.name().to_string_lossy()));
    }
    (free, found.join(", "))
}

/// ⌘O opens the panel to choose a folder; a new window's welcome tab opens a recent folder with Tab and Space.
fn open_folder(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return crate::selftest::helpers::gone();
    };
    let Some(window) = controller.window() else {
        return crate::selftest::helpers::gone();
    };
    let seen = std::rc::Rc::new(Cell::new(false));
    let saw = seen.clone();
    let wait = when_alert_shows(None, move |modal| {
        saw.set(true);
        match modal.downcast_ref::<NSSavePanel>() {
            // SAFETY: Cancelling takes any sender; none is given.
            Some(panel) => unsafe { panel.cancel(None) },
            None => {
                if let Some(mtm) = MainThreadMarker::new() {
                    NSApplication::sharedApplication(mtm).abortModal();
                }
            }
        }
    });
    let went = keys::press(&window, "o", 31, COMMAND);
    wait.stop();
    check(
        "⌘O opens the panel to choose a folder",
        seen.get(),
        format!("to {went}"),
    );
    let recent = ide_core::paths::home().join(RECENT);
    let _ = ide_core::settings::State::load_user().note_recent(&recent);
    let before = crate::probe::open_windows();
    let Some(any) = before.first() else {
        return crate::selftest::helpers::gone();
    };
    let Some(any_window) = any.window() else {
        return crate::selftest::helpers::gone();
    };
    let went = keys::press(&any_window, "n", 45, NSEventModifierFlags::Shift | COMMAND);
    let opened = crate::probe::open_windows()
        .into_iter()
        .find(|w| !before.iter().any(|b| std::ptr::eq(&**b, &**w)));
    let Some(window) = opened.and_then(|c| c.window()) else {
        check("⇧⌘N opens a new window", false, format!("to {went}"));
        return wind_down();
    };
    welcome(root, &window, recent);
}

fn welcome(root: PathBuf, window: &NSWindow, recent: PathBuf) {
    let wanted = crate::app::display_path(&recent);
    let mut reached = false;
    let mut seen = Vec::new();
    for _ in 0..30 {
        let title = keys::focused(window)
            .and_then(|v| v.downcast::<objc2_app_kit::NSButton>().ok())
            .map(|b| b.title().to_string());
        if title.as_deref() == Some(wanted.as_str()) {
            reached = true;
            break;
        }
        seen.push(title.unwrap_or_else(|| class_of_focus(window)));
        let _ = keys::press(window, TAB.0, TAB.1, NONE);
    }
    seen.dedup();
    let mut path = seen.join(" → ");
    if !reached && let Some(button) = button_titled(window, &wanted) {
        // AppKit lets Tab reach buttons only with the Mac's full keyboard access, which a selftest cannot switch on.
        let loop_views = keys::key_view_loop(window, &[]);
        reached = keys::linked(&button, &loop_views) && window.makeFirstResponder(Some(&button));
        path = format!("full keyboard access is off on this Mac; the key view loop links it: {reached}");
    }
    check("Tab reaches a recent folder on the welcome tab", reached, path);
    if reached {
        let _ = keys::press(window, SPACE.0, SPACE.1, NONE);
    }
    let probe = recent.clone();
    wait_until(
        move || super::super::helpers::window_of(&probe).is_some(),
        move |ok| {
            check("Space opens the recent folder", ok, "");
            close_all(root);
        },
    );
}

fn button_titled(window: &NSWindow, title: &str) -> Option<Retained<NSView>> {
    fn find(view: &NSView, title: &str) -> Option<Retained<NSView>> {
        if let Some(button) = view.downcast_ref::<objc2_app_kit::NSButton>()
            && button.title().to_string() == title
        {
            return Some(view.retain());
        }
        view.subviews().iter().find_map(|sub| find(&sub, title))
    }
    let content = window.contentView()?;
    find(&content, title)
}

/// Closes every tab, then every window, and ends once their processes did.
fn close_all(root: PathBuf) {
    if let Some(controller) = window_of(&root) {
        for id in controller.tabs().ids() {
            controller.tabs().close(id);
        }
    }
    let closed = move || super::super::helpers::window_of(&root).is_none_or(|c| c.tabs().ids().is_empty());
    wait_until(closed, |_| {
        for controller in crate::probe::open_windows() {
            if let Some(window) = controller.window() {
                window.performClose(None);
            }
        }
        wind_down();
    });
}

/// How long the windows' processes may take to end once they closed.
const WIND_DOWN: Duration = Duration::from_secs(10);

fn wind_down() {
    wait_within(
        WIND_DOWN,
        || Supervisor::global().running().is_empty(),
        |ended| {
            let left: Vec<String> = Supervisor::global()
                .running()
                .iter()
                .map(|process| format!("{:?} {}", process.kind, process.label))
                .collect();
            check("closing the windows ends their processes", ended, left.join(", "));
            end();
        },
    );
}
