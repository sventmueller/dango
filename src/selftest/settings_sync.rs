//! The `settings-sync` scenario (B28, E112–E114) in a folder the scenario picks in place of iCloud Drive's: turning the
//! sync on writes this Mac's file, another Mac's newer change arrives through the file presenter and reaches the
//! editors, a shortcut syncs into `keybindings.json`, the open settings window shows such a change, a local change goes
//! out with a clock above everybody's, and a file of a newer app version pauses the sync with a note.

use std::time::Duration;

use ide_core::settings::{Settings, keys};
use ide_settings_sync::{Clock, DeviceFile, Entry};
use serde_json::json;

use super::helpers::wait_within;
use super::{check, finish, give_up_saying};
use crate::settings_sync::{self, SyncStatus};

const SCENARIO: &str = "settings-sync";

fn other(device: &str, schema: u64, entries: &[(&str, serde_json::Value, u64)]) -> DeviceFile {
    let mut file = DeviceFile::empty(device, schema);
    for (name, value, counter) in entries {
        file.entries.insert(
            (*name).to_string(),
            Entry {
                value: Some(value.clone()),
                clock: Clock {
                    counter: *counter,
                    wall: 1,
                },
            },
        );
    }
    file
}

fn own() -> Option<DeviceFile> {
    let (folder, device) = crate::probe::sync_folder_and_device();
    let bytes = std::fs::read(folder.join(format!("{device}.json"))).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub(crate) fn run() {
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return;
    };
    let folder = ide_core::paths::data_dir().join("sync-folder");
    if let Err(error) = std::fs::create_dir_all(&folder) {
        return give_up_saying(SCENARIO, "the sync folder is made", error.to_string());
    }
    let mut settings = Settings::load_user();
    let _ = settings.set(&keys::FONT_SIZE, &13.0);
    settings_sync::use_folder(&crate::window::app(), mtm, &folder);
    settings_sync::set_enabled(&crate::window::app(), mtm, true);
    wait_within(
        Duration::from_secs(15),
        || own().is_some_and(|f| f.entries.contains_key("fontSize")),
        move |written| {
            let own = own();
            check(
                "turning it on writes this Mac's file with its shared settings at clock 0, not its per-Mac ones",
                written
                    && own.as_ref().is_some_and(|f| {
                        f.entries["fontSize"].clock == Clock::default() && !f.entries.contains_key("settingsSync")
                    }),
                format!("{own:?}"),
            );
            arrives(folder);
        },
    );
}

fn arrives(folder: std::path::PathBuf) {
    let file = other(
        "zz-other-mac",
        Settings::schema_version(),
        &[
            ("minimap", json!(true), 3),
            ("keybinding:view.wrap", json!("ctrl+alt+cmd+w"), 3),
        ],
    );
    let bytes = serde_json::to_vec(&file).unwrap_or_default();
    if let Err(error) = std::fs::write(folder.join("zz-other-mac.json"), bytes) {
        return give_up_saying(SCENARIO, "another Mac's file is written", error.to_string());
    }
    let seen = || {
        let minimap = Settings::load_user().get(&ide_ui_editor::keys::MINIMAP);
        let shortcuts = std::fs::read_to_string(ide_keymap::Keymap::user_path()).unwrap_or_default();
        let shown = objc2::MainThreadMarker::new().is_some_and(|mtm| {
            crate::window::AppContext::get(mtm).keymap().borrow().key("view.wrap") == Some("ctrl+alt+cmd+w")
        });
        (minimap, shortcuts, shown)
    };
    wait_within(
        Duration::from_secs(15),
        move || {
            let (minimap, shortcuts, shown) = seen();
            arrives_ok(minimap, &shortcuts, shown)
        },
        move |arrived| {
            let (minimap, shortcuts, shown) = seen();
            check(
                "another Mac's newer change arrives on its own, the shortcut too, and the menus take it",
                arrived,
                format!("minimap {minimap}, keybindings {shortcuts:?}, menu {shown}"),
            );
            shows_in_window(folder);
        },
    );
}

/// Another Mac's change shows in the settings window while it is open, not only once it opens again (B130).
fn shows_in_window(folder: std::path::PathBuf) {
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return;
    };
    ide_ui_settings::show(crate::window::app().settings(), mtm);
    let title = splat_i18n::t("Markdown-Vorschau automatisch daneben öffnen");
    let wanted = !Settings::load_user().get(&ide_ui_settings::keys::MARKDOWN_PREVIEW);
    let shown_before = ide_ui_settings::probe::general_switch(title);
    let file = other(
        "zz-third-mac",
        Settings::schema_version(),
        &[("markdownPreviewBeside", json!(wanted), 5)],
    );
    let bytes = serde_json::to_vec(&file).unwrap_or_default();
    if let Err(error) = std::fs::write(folder.join("zz-third-mac.json"), bytes) {
        return give_up_saying(SCENARIO, "a third Mac's file is written", error.to_string());
    }
    wait_within(
        Duration::from_secs(15),
        move || ide_ui_settings::probe::general_switch(title) == Some(wanted),
        move |shown| {
            check(
                "another Mac's change shows in the open settings window without opening it again",
                shown_before == Some(!wanted) && shown,
                format!(
                    "before {shown_before:?}, now {:?}, wanted {wanted}",
                    ide_ui_settings::probe::general_switch(title)
                ),
            );
            if let Some(window) = ide_ui_settings::probe::window() {
                window.orderOut(None);
            }
            goes_out(folder);
        },
    );
}

fn arrives_ok(arrived: bool, shortcuts: &str, shown: bool) -> bool {
    arrived && shortcuts.contains("ctrl+alt+cmd+w") && shown
}

fn goes_out(folder: std::path::PathBuf) {
    let mut settings = Settings::load_user();
    let _ = settings.set(&ide_ui_editor::keys::SHOW_WHITESPACE, &true);
    wait_within(
        Duration::from_secs(15),
        || {
            own().is_some_and(|f| {
                f.entries
                    .get("showWhitespace")
                    .is_some_and(|e| e.value == Some(json!(true)))
            })
        },
        move |sent| {
            let counter = own().and_then(|f| f.entries.get("showWhitespace").map(|e| e.clock.counter));
            check(
                "a local change goes out with a clock above every one seen",
                sent && counter.is_some_and(|c| c > 3),
                format!("{counter:?}"),
            );
            paused(folder);
        },
    );
}

fn paused(folder: std::path::PathBuf) {
    let file = other(
        "zz-newer-mac",
        Settings::schema_version() + 1,
        &[("fontSize", json!(30), 99)],
    );
    let _ = std::fs::write(
        folder.join("zz-newer-mac.json"),
        serde_json::to_vec(&file).unwrap_or_default(),
    );
    wait_within(
        Duration::from_secs(15),
        || {
            objc2::MainThreadMarker::new()
                .is_some_and(|mtm| settings_sync::status(&crate::window::AppContext::get(mtm)) == SyncStatus::Paused)
        },
        |is_paused| {
            let size = Settings::load_user().get(&keys::FONT_SIZE);
            check(
                "a file of a newer version is left out and pauses the sync",
                is_paused && (size - 13.0).abs() < f64::EPSILON,
                format!("paused {is_paused}, font size {size}"),
            );
            if let Some(mtm) = objc2::MainThreadMarker::new() {
                settings_sync::set_enabled(&crate::window::AppContext::get(mtm), mtm, false);
            }
            finish(SCENARIO);
        },
    );
}
