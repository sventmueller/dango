//! The self-test's hooks of `editor.rs`.

use objc2::msg_send;

use super::*;

/// The Editor tab's switches by the setting each stores, in no particular order, as the self-test names them.
fn place(key: &str) -> Option<usize> {
    let title = match key {
        "inlayHints" => t("Inlay-Hinweise:"),
        "blameAtLineEnd" => t("Blame:"),
        "markdownPreviewBeside" => t("Markdown-Vorschau automatisch daneben öffnen"),
        _ => return None,
    };
    switches().iter().position(|switch| switch.title == title)
}

/// Whether the switch of the setting named `key` shows as on, once the settings window was built.
pub(crate) fn switch_on(key: &str) -> Option<bool> {
    let shown = crate::selftest_probe::shown()?;
    let switches = shown.built().controller.ivars().editor.ivars().shown.borrow();
    Some(switches.get(place(key)?)?.state() != 0)
}

/// Turns the switch of the setting named `key` over as a click does; whether it was there.
pub(crate) fn press(key: &str) -> bool {
    let Some(shown) = crate::selftest_probe::shown() else {
        return false;
    };
    let tab = shown.built().controller.ivars().editor.clone();
    let switch = place(key).and_then(|n| tab.ivars().shown.borrow().get(n).cloned());
    let Some(switch) = switch else { return false };
    turn(&tab, &switch);
    true
}

fn turn(tab: &EditorSettings, switch: &NSSwitch) {
    form::set_on(switch, switch.state() == 0);
    let sender: &AnyObject = switch;
    // SAFETY: `ideToggleEditorSetting:` takes the sender and returns nothing.
    let () = unsafe { msg_send![tab, ideToggleEditorSetting: sender] };
}

/// Turns every switch over and back; the titles of those that did not show what was stored each time.
pub(crate) fn wrong_switches() -> Vec<String> {
    let Some(shown) = crate::selftest_probe::shown() else {
        return vec!["no window".to_string()];
    };
    let tab = shown.built().controller.ivars().editor.clone();
    let controls = tab.ivars().shown.borrow().clone();
    let mut wrong = Vec::new();
    for (control, switch) in controls.iter().zip(switches()) {
        for _ in 0..2 {
            let before = (switch.read)(&Settings::load_user());
            turn(&tab, control);
            let stored = (switch.read)(&Settings::load_user());
            if stored == before || (control.state() != 0) != stored {
                wrong.push(switch.title.to_string());
            }
        }
    }
    wrong
}
