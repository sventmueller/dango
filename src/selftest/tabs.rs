//! The `tabs` scenario: preview tabs, which the user turns on (E62). A single click in the folder tree opens a file in
//! the preview tab, the next one replaces it, a double click, typing or a double click on the tab keeps it, and with
//! the setting off every file gets a tab of its own.

pub(super) mod unsaved;

use std::path::{Path, PathBuf};

use ide_core::settings::Settings;
use ide_ui_settings::keys;
use objc2::rc::Retained;
use splat_i18n::t;

use super::helpers::window_or_give_up;
use super::{check, finish, give_up, helpers, snapshot, type_into};
use crate::editor::EditorTextView;
use crate::selftest::helpers::{editor_in, editors};
use crate::window::WindowController;

const SCENARIO: &str = "tabs";
const FILES: [&str; 5] = ["a.rs", "b.rs", "c.rs", "d.rs", "e.rs"];

/// Whether the tabs hold `name`, as the preview tab when `preview`.
fn has(controller: &WindowController, name: &str, preview: bool) -> bool {
    crate::probe::tab_previews(controller)
        .iter()
        .any(|(title, is_preview, _)| title == name && *is_preview == preview)
}

fn tabs_of(controller: &WindowController) -> String {
    crate::probe::tab_previews(controller)
        .iter()
        .map(|(title, preview, _)| if *preview { format!("[{title}]") } else { title.clone() })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn run() {
    if let Err(error) = Settings::load_user().set(&keys::PREVIEW_TABS, &true) {
        check("preview tabs can be turned on", false, error.to_string());
    }
    let texts: Vec<String> = FILES
        .iter()
        .map(|name| format!("// {name}\nfn main() {{}}\n"))
        .collect();
    let files: Vec<(&str, &str)> = FILES.iter().copied().zip(texts.iter().map(String::as_str)).collect();
    helpers::open_project(SCENARIO, "tabs-project", &files, |controller| {
        let root = helpers::root("tabs-project");
        let rows = isize::try_from(FILES.len()).unwrap_or(0);
        helpers::wait_until(
            move || crate::probe::tree_rows(&controller) >= rows,
            move |_| first_preview(root),
        );
    });
}

/// Runs `then` once the window of `root` drew what changed, or at once when it is gone.
fn drawn(root: &Path, then: impl FnOnce() + 'static) {
    match helpers::window_of(root).and_then(|c| c.window()) {
        Some(window) => helpers::wait_drawn(&window, then),
        None => then(),
    }
}

fn first_preview(root: PathBuf) {
    let Some(controller) = window_or_give_up(SCENARIO, &root) else {
        return;
    };
    let before = crate::probe::tab_count(&controller);
    crate::probe::click_in_tree(&controller, &root.join("a.rs"), false);
    let spoken = crate::probe::tab_previews(&controller)
        .into_iter()
        .find(|(title, _, _)| title == "a.rs")
        .map(|(_, _, spoken)| spoken)
        .unwrap_or_default();
    check(
        "a single click opens a file in the preview tab",
        crate::probe::tab_count(&controller) == before + 1 && has(&controller, "a.rs", true),
        tabs_of(&controller),
    );
    check(
        "the preview tab's tooltip, which VoiceOver reads as its help, says that it is a preview",
        spoken
            == t(
                "Vorschau: Die nächste Datei, die du mit einem Klick öffnest, ersetzt diesen Tab. Ein Doppelklick behält ihn.",
            ),
        spoken,
    );
    drawn(&root.clone(), move || replaced(root));
}

fn replaced(root: PathBuf) {
    let Some(controller) = window_or_give_up(SCENARIO, &root) else {
        return;
    };
    if let Some(window) = controller.window() {
        snapshot(&window, "tabs-preview");
    }
    let before = crate::probe::tab_count(&controller);
    crate::probe::click_in_tree(&controller, &root.join("b.rs"), false);
    check(
        "the next single click replaces the preview",
        crate::probe::tab_count(&controller) == before
            && has(&controller, "b.rs", true)
            && !has(&controller, "a.rs", true),
        tabs_of(&controller),
    );
    crate::probe::click_in_tree(&controller, &root.join("b.rs"), true);
    check(
        "a double click in the tree keeps the tab",
        crate::probe::tab_count(&controller) == before && has(&controller, "b.rs", false),
        tabs_of(&controller),
    );
    keeping(&controller, root, |controller, root| {
        turned_off(&controller, &root);
        drawn(&root.clone(), move || {
            if let Some(window) = window_or_give_up(SCENARIO, &root).and_then(|c| c.window()) {
                snapshot(&window, "tabs-kept");
            }
            variety(root);
        });
    });
}

/// Documents of every kind show an icon before their title: files the icon of their type, the others a symbol.
fn variety(root: PathBuf) {
    let Some(controller) = window_or_give_up(SCENARIO, &root) else {
        return;
    };
    let _ = std::fs::write(root.join("site.css"), "h1 { color: red }\n");
    let _ = std::fs::write(root.join("notiz.md"), "# Notiz\n\nText.\n");
    controller.tabs().open_file(&root.join("site.css"));
    crate::browser::open_tab(&controller, None);
    let replayed = super::panels::replay_agent(&controller, "51e1f7e5-0000-4000-8000-0000000000cc");
    controller.tabs().open_file(&root.join("notiz.md"));
    let icons = crate::probe::tab_icons(&controller);
    check(
        "every tab shows a small icon before its title: files, the browser, the AI thread, the preview",
        replayed && icons.len() > 6 && icons.iter().all(|shown| *shown),
        format!("{icons:?} for {:?}", crate::probe::window_tabs(&controller)),
    );
    let listed: Vec<bool> = controller
        .tabs()
        .windows()
        .iter()
        .map(|window| !window.isExcludedFromWindowsMenu())
        .collect();
    check(
        "the Window menu and the Dock list the folder once, by the tab in front",
        listed.len() > 6
            && listed.iter().filter(|shown| **shown).count() == 1
            && controller
                .window()
                .is_some_and(|window| !window.isExcludedFromWindowsMenu()),
        format!("{listed:?}"),
    );
    plus(root);
}

/// The tab bar's "+" and ⌘T: a click opens the menu of what a tab can show below the "+", and no tab before the user
/// picks; the entry chosen opens in a new tab straight away.
fn plus(root: PathBuf) {
    let Some(controller) = window_or_give_up(SCENARIO, &root) else {
        return;
    };
    crate::probe::record_new_tab_menu(&controller);
    let before = crate::probe::tab_count(&controller);
    let clicked = crate::probe::click_plus(&controller);
    let probe = root.clone();
    let recorded = move || helpers::window_of(&probe).and_then(|c| crate::probe::new_tab_menu_recorded(&c));
    helpers::wait_for(recorded, move |shown| {
        let Some(controller) = window_or_give_up(SCENARIO, &root) else {
            return;
        };
        check(
            "a click on the tab bar's + opens the menu of new tabs below it, without a tab",
            clicked && shown == Some(true) && crate::probe::tab_count(&controller) == before,
            format!("menu {shown:?}, {}", tabs_of(&controller)),
        );
        crate::probe::open_new_tab_menu(&controller);
        let shown = crate::probe::new_tab_menu_recorded(&controller);
        check(
            "⌘T opens the same menu below the +, without a tab",
            shown == Some(true) && crate::probe::tab_count(&controller) == before,
            format!("menu {shown:?}, {}", tabs_of(&controller)),
        );
        let titles = crate::probe::plus_menu_titles(&controller);
        if let Some(&first) = crate::probe::window_tab_ids(&controller)
            .first()
            .and_then(|ids| ids.first())
        {
            controller.tabs().select(first);
        }
        crate::probe::move_front_tab(&controller, 40.0);
        let moved = crate::probe::tab_frames(&controller).first().copied();
        let chosen = crate::probe::choose_from_plus_menu(&controller, &[t("Terminal")]);
        let placed = crate::probe::tab_frames(&controller).last().copied();
        check(
            "a new tab opens where the window stands after it moved, not where the last tab stood before",
            moved.is_some() && placed == moved,
            format!("moved {moved:?}, new tab {placed:?}"),
        );
        let bar = crate::probe::window_tabs(&controller);
        check(
            "the menu offers what a tab can show, and its entry opens a new tab at the end of the tab bar straight away",
            titles == crate::probe::inspect(&controller).new_tab_items
                && chosen
                && crate::probe::tab_count(&controller) == before + 1
                && bar
                    .last()
                    .and_then(|titles| titles.first())
                    .is_some_and(|title| title.starts_with(t("Terminal"))),
            format!("{titles:?}, {bar:?}"),
        );
        let press = crate::probe::press_behind_front(&controller);
        check(
            "a press addressed to a window tab that went behind reaches the tab in front with its release, one on the tab in \
             front stays",
            press.is_some_and(|(behind, front, moved, stays)| behind != front && moved == Some(front) && stays),
            format!("{press:?}"),
        );
        every_plus_entry(&controller, &root);
        super::git::pictures(root, "tabs-icons", navigation);
    });
}

/// The UTF-16 offset of the start of line `line`, counted from 0, in the text of `lines` lines `line N`.
fn line_start(line: usize) -> usize {
    (0..line).map(|n| format!("line {n}\n").len()).sum()
}

/// Where the cursor of the editor in front is, by file name and offset.
fn front_place(controller: &WindowController) -> Option<(String, usize)> {
    let view = crate::editor::editor_of_tab(&editors(), controller, controller.tabs().selected()?)?;
    let name = view.document().path()?.file_name()?.to_string_lossy().into_owned();
    Some((name, view.selectedRange().location))
}

/// Back and forward go through the places left for another file or a far jump, from the toolbar and the Go menu.
fn navigation(root: PathBuf) {
    let Some(controller) = window_or_give_up(SCENARIO, &root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let long = root.join("long.txt");
    let other = root.join("other.txt");
    let text: String = (0..300).map(|n| format!("line {n}\n")).collect();
    let _ = std::fs::write(&long, &text);
    let _ = std::fs::write(&other, "other\n");
    let put = |path: &Path, offset: usize| {
        controller.tabs().open_file(path);
        if let Some(view) = editor_in(&controller, path) {
            if let Some(window) = view.window() {
                window.makeFirstResponder(Some(&view));
            }
            view.setSelectedRange(objc2_foundation::NSRange::new(offset, 0));
        }
    };
    put(&long, line_start(5));
    put(&long, line_start(6));
    put(&long, line_start(200));
    put(&other, 0);
    let group = controller.window().and_then(|window| {
        let toolbar = window.toolbar()?;
        toolbar
            .items()
            .iter()
            .find(|item| item.itemIdentifier().to_string() == crate::window::toolbar::NAVIGATION)
            .and_then(|item| item.downcast::<objc2_app_kit::NSToolbarItemGroup>().ok())
    });
    let enabled = |group: &Option<Retained<objc2_app_kit::NSToolbarItemGroup>>| -> Vec<bool> {
        group
            .as_ref()
            .map(|g| g.subitems().iter().map(|item| item.isEnabled()).collect())
            .unwrap_or_default()
    };
    let before = enabled(&group);
    let mut walked = Vec::new();
    for back in [true, true, false, false] {
        crate::navigation::go(&controller, back);
        walked.push(front_place(&controller));
    }
    let name = |n: &str, at: usize| Some((n.to_string(), at));
    check(
        "back and forward go through the places left for another file or a far jump, typing in between leaves none",
        walked
            == [
                name("long.txt", line_start(200)),
                name("long.txt", line_start(6)),
                name("long.txt", line_start(200)),
                name("other.txt", 0),
            ],
        format!("{walked:?}"),
    );
    check(
        "the toolbar's back is enabled once there is a place to go back to, forward only after going back",
        before == [true, false] && enabled(&group) == [true, false],
        format!("before {before:?}, after {:?}", enabled(&group)),
    );
    let mut further = Vec::new();
    for _ in 0..3 {
        crate::navigation::go(&controller, true);
        further.push(front_place(&controller));
    }
    check(
        "opening a file leaves no place at the end of its text, where the text view puts the cursor as the text arrives",
        !further.contains(&name("long.txt", text.len())),
        format!("{further:?}"),
    );
    toolbar_items(&controller);
    if let Some(window) = controller.window() {
        snapshot(&window, "tabs-toolbar");
    }
    finish(SCENARIO);
}

/// The toolbar's items stand in Tapa's order, its input field switch is greyed with an editor in front, and the agent
/// button shares a capsule with its neighbours.
fn toolbar_items(controller: &WindowController) {
    let ids: Vec<String> = controller
        .window()
        .and_then(|w| w.toolbar())
        .map(|t| t.items().iter().map(|i| i.itemIdentifier().to_string()).collect())
        .unwrap_or_default();
    let order = [
        crate::window::toolbar::NAVIGATION,
        crate::window::toolbar::BRANCH,
        "ide.quickOpen",
        "ide.activity",
        crate::window::toolbar::SPLIT,
        crate::window::toolbar::SPLIT_BELOW,
        crate::window::toolbar::FIELD,
        crate::window::toolbar::NEW_TERMINAL,
        crate::window::toolbar::NEW_AGENT,
        crate::window::toolbar::NEW_BROWSER,
    ];
    let shown: Vec<&String> = ids.iter().filter(|id| order.contains(&id.as_str())).collect();
    check(
        "the toolbar holds back and forward and the branch, then as in Tapa from the right new terminal, agent and \
         browser, the splits with the input field's switch, and Open Quickly with the activity",
        shown == order,
        format!("{ids:?}"),
    );
    let switch = controller
        .window()
        .map(|window| crate::probe::field_switch(&window))
        .unwrap_or_default();
    check(
        "with an editor in front the input field's switch is greyed",
        switch.contains("(disabled"),
        switch,
    );
    let agent_action = controller
        .window()
        .and_then(|window| window.toolbar())
        .and_then(|toolbar| {
            let id = crate::util::ns(crate::window::toolbar::NEW_AGENT);
            toolbar.items().iter().find(|item| *item.itemIdentifier() == *id)
        })
        .and_then(|item| item.action())
        .map(|action| action.name().to_string_lossy().into_owned());
    check(
        "a click on the agent button sends its action, which keeps it in one capsule with new terminal and new browser",
        agent_action.as_deref() == Some("ideNewAgent:"),
        format!("{agent_action:?}"),
    );
    let menu = controller.window().and_then(|window| crate::probe::agent_menu(&window));
    check(
        "the agent button's menu opens right below the button, not below the tab bar's +",
        menu.is_some_and(|(button, plus, at)| {
            let gap = button.origin.y - at.y;
            (0.0..=8.0).contains(&gap) && (at.x - button.origin.x).abs() < 1.0 && at.y > plus.origin.y
        }),
        format!("{menu:?}"),
    );
}

fn keeping(
    controller: &Retained<WindowController>,
    root: PathBuf,
    then: impl FnOnce(Retained<WindowController>, PathBuf) + 'static,
) {
    let before = crate::probe::tab_count(controller);
    let file: PathBuf = root.join("c.rs");
    crate::probe::click_in_tree(controller, &file, false);
    let editor = editor_in(controller, &file);
    if let Some(editor) = &editor {
        type_into(editor, "x");
    }
    check(
        "typing keeps the preview tab",
        crate::probe::tab_count(controller) == before + 1 && has(controller, "c.rs", false),
        tabs_of(controller),
    );
    let (probe, controller) = (controller.clone(), controller.clone());
    // The mark follows the key in a turn of its own.
    helpers::wait_until(
        move || edited(&probe),
        move |shown| {
            check(
                "the native tab names its document and shows its unsaved changes",
                shown,
                format!("{:?}", crate::probe::native_tabs(&controller)),
            );
            kept(&controller, &root, before, editor);
            then(controller, root);
        },
    );
}

fn edited(controller: &WindowController) -> bool {
    (crate::probe::native_tabs(controller).iter()).any(|(title, _, edited)| title == "c.rs" && *edited)
}

/// Other ways to keep a previewed file's tab, with `before` tabs open before `c.rs`, which `editor` shows.
fn kept(controller: &WindowController, root: &Path, before: usize, editor: Option<Retained<EditorTextView>>) {
    // Quitting with unsaved changes would ask what to do with them.
    if let Some(editor) = editor {
        ide_ui_editor::probe::save_view(&editor);
    }
    crate::probe::click_in_tree(controller, &root.join("d.rs"), false);
    let previewed = has(controller, "d.rs", true);
    crate::probe::click_in_tree(controller, &root.join("d.rs"), true);
    check(
        "a double click in the tree keeps the previewed file's tab",
        previewed && crate::probe::tab_count(controller) == before + 2 && has(controller, "d.rs", false),
        tabs_of(controller),
    );
    crate::probe::click_in_tree(controller, &root.join("a.rs"), false);
    controller.tabs().open_file(&root.join("a.rs"));
    check(
        "opening the previewed file for good keeps its tab",
        crate::probe::tab_count(controller) == before + 3 && has(controller, "a.rs", false),
        tabs_of(controller),
    );
}

fn turned_off(controller: &WindowController, root: &Path) {
    if let Err(error) = Settings::load_user().set(&keys::PREVIEW_TABS, &false) {
        check("preview tabs can be turned off", false, error.to_string());
        return;
    }
    let before = crate::probe::tab_count(controller);
    crate::probe::click_in_tree(controller, &root.join("e.rs"), false);
    check(
        "with preview tabs off a single click opens an ordinary tab",
        crate::probe::tab_count(controller) == before + 1 && has(controller, "e.rs", false),
        tabs_of(controller),
    );
}

/// Every entry of the "+"'s menu opens what it names, chosen in an untrusted folder, where no agent starts; the
/// agents listed are the installed ones, directly in the menu, the own agent last, a thread in a worktree below them.
fn every_plus_entry(controller: &WindowController, root: &Path) {
    crate::probe::distrust(root);
    let entries = crate::probe::plus_menu_entries(controller);
    let mut results = Vec::new();
    for (path, action, enabled) in &entries {
        if !enabled {
            results.push((path.join(" ▸ "), "disabled".to_string(), true));
            continue;
        }
        let tabs = crate::probe::tab_count(controller);
        let titles: Vec<&str> = path.iter().map(String::as_str).collect();
        let chosen = crate::probe::choose_from_plus_menu(controller, &titles);
        let (outcome, ok) = match action.as_str() {
            "ideOpenWelcome:" => {
                let front = crate::probe::front_title(controller);
                (format!("front {front:?}"), front.as_deref() == Some(t("Willkommen")))
            }
            // A work order needs a trusted folder, so the folder's window asks for the trust first.
            "ideWelcomeNewOrder:" => {
                let asked = crate::probe::has_sheet(controller);
                super::helpers::end_sheets(controller);
                (format!("asked for trust {asked}"), asked)
            }
            "ideOpenAgentSettings:" => {
                let shown = settings_shown();
                close_settings();
                (format!("settings shown {shown}"), shown)
            }
            _ => (
                format!("{tabs} → {} tabs", crate::probe::tab_count(controller)),
                crate::probe::tab_count(controller) == tabs + 1,
            ),
        };
        results.push((path.join(" ▸ "), outcome, chosen && ok));
    }
    crate::trust::trust(root);
    let failed: Vec<&(String, String, bool)> = results.iter().filter(|(_, _, ok)| !ok).collect();
    check(
        "every entry of the +'s menu opens what it names in a new tab, the welcome page or the settings, or asks for trust",
        !entries.is_empty() && failed.is_empty(),
        format!("{failed:?} of {results:?}"),
    );
    let is_agent = |(path, action, _): &(Vec<String>, String, bool)| {
        matches!(action.as_str(), "ideNewClaudeThread:" | "ideNewAcpThread:")
            || path.first().map(String::as_str) == Some(t("Eigener Agent"))
    };
    let agents: Vec<String> = entries
        .iter()
        .filter(|entry| is_agent(entry))
        .map(|(path, _, _)| path[0].clone())
        .fold(Vec::new(), |mut names, name| {
            if names.last() != Some(&name) {
                names.push(name);
            }
            names
        });
    let last_agent = entries.iter().rposition(is_agent);
    let worktree = entries
        .iter()
        .position(|(path, _, _)| path.first().map(String::as_str) == Some(t("In eigenem Worktree")));
    check(
        "the agents stand directly in the +'s menu, a thread in a worktree below them",
        entries
            .iter()
            .filter(|entry| is_agent(entry))
            .all(|(path, _, _)| path.len() == 1 || path[0] == t("Eigener Agent"))
            && last_agent
                .zip(worktree)
                .is_none_or(|(agent, worktree)| worktree > agent),
        format!("{entries:?}"),
    );
    let installed: Vec<String> = ide_ui_agent::installed(&ide_ui_agent::Agent::Claude)
        .then(|| "Claude".to_string())
        .into_iter()
        .chain(ide_ui_agent::installed_presets().into_iter().map(|(_, name)| name))
        .chain(ide_ui_agent::installed(&ide_ui_agent::Agent::Own).then(|| t("Eigener Agent").to_string()))
        .collect();
    check(
        "the menu lists only installed agents, the own agent last",
        agents == installed,
        format!("{agents:?}, installed {installed:?}"),
    );
}

fn settings_shown() -> bool {
    ide_ui_settings::probe::window().is_some_and(|window| window.isVisible())
}

fn close_settings() {
    if let Some(window) = ide_ui_settings::probe::window() {
        window.close();
    }
}
