//! The self-test's hooks of `general.rs`.

use super::*;

/// Whether the General tab's switch titled `title` shows as on, once the settings window was built.
pub(crate) fn switch_on(title: &str) -> Option<bool> {
    let state = crate::host::host().state();
    let window = state.settings_window.window.borrow();
    let (_, controller) = window.as_ref()?;
    let controls = controller.ivars().controls.borrow();
    let switch = controls.switches.iter().find(|switch| switch.title == title)?;
    Some(switch.switch.state() != 0)
}
