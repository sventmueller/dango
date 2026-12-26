//! What the self-test reads from and does with the parts of `tabs.rs`, kept out of its production code.

use super::*;
use ide_ui_common::workspace_host::WorkspaceId;
use objc2_app_kit::NSStandardKeyBindingResponding;

/// What the self-test reads from a browser tab.
pub struct Seen {
    /// The address of the page the tab shows, if any.
    pub url: Option<String>,
    pub address: String,
    pub editing: bool,
    pub inspector: bool,
    /// The heading of the native page standing in for the web page, while it shows.
    pub failure: Option<String>,
    /// Whether that page offers to accept the server's certificate.
    pub proceed: bool,
    /// The text of the notice bar, while it shows.
    pub notice: Option<String>,
}

/// Presses "Trotzdem öffnen" on the first tab of `workspace` that offers it; whether one did.
pub fn proceed(state: &State, workspace: WorkspaceId) -> bool {
    let Some(view) = tabs_of(&state.tabs, workspace)
        .into_iter()
        .find(|view| view.seen().proceed)
    else {
        return false;
    };
    view.proceed();
    true
}

/// Presses the key button of the browser tab in front of `workspace`, as the self-test's user.
pub fn fill_login(state: &State, workspace: WorkspaceId) {
    if let Some(view) = front(&state.tabs, workspace) {
        view.fill_login();
    }
}

/// Sends `action` to the browser tab in front of `workspace`, as its button does; whether there was one.
pub fn press(state: &State, workspace: WorkspaceId, action: objc2::runtime::Sel) -> bool {
    let Some(view) = front(&state.tabs, workspace) else {
        return false;
    };
    let app = objc2_app_kit::NSApplication::sharedApplication(view.mtm());
    let target: &objc2::runtime::AnyObject = &view;
    // SAFETY: Every action of the tab takes any sender, here none.
    unsafe { app.sendAction_to_from(action, Some(target), None) };
    true
}

/// The text of the address field of the browser tab in front of `workspace`.
pub fn address(state: &State, workspace: WorkspaceId) -> Option<String> {
    front(&state.tabs, workspace).map(|view| view.address_field().stringValue().to_string())
}

/// Replaces the text being edited in the address field of the tab in front of `workspace` with `text` through the
/// field editor; whether the field was being edited.
pub fn edit_address(state: &State, workspace: WorkspaceId, text: &str) -> bool {
    field_editor(state, workspace).is_some_and(|editor| {
        editor.setString(&objc2_foundation::NSString::from_str(text));
        true
    })
}

/// Hands `command`, such as `insertNewline:`, to the field editor of the address field of the tab in front of
/// `workspace`, as a key does; whether the field was being edited.
pub fn address_command(state: &State, workspace: WorkspaceId, command: objc2::runtime::Sel) -> bool {
    field_editor(state, workspace).is_some_and(|editor| {
        // SAFETY: The field editor hands the command to the field's delegate, the tab, which may leave it to the editor.
        unsafe { editor.doCommandBySelector(command) };
        true
    })
}

fn field_editor(state: &State, workspace: WorkspaceId) -> Option<Retained<objc2_app_kit::NSTextView>> {
    let field = front(&state.tabs, workspace)?.address_field();
    field.currentEditor()?.downcast::<objc2_app_kit::NSTextView>().ok()
}

/// What the self-test reads from each browser tab of `workspace`.
pub fn inspect(state: &State, workspace: WorkspaceId) -> Vec<Seen> {
    tabs_of(&state.tabs, workspace).iter().map(|view| view.seen()).collect()
}

/// Hands `done` the title, address and text of the browser tab in front of `workspace`, or says there is none.
pub fn read_front_page(state: &State, workspace: WorkspaceId, done: impl FnOnce(String) + 'static) {
    match front(&state.tabs, workspace) {
        Some(view) => view.read_page(done),
        None => done("no browser tab in front".to_string()),
    }
}

/// The WebContent processes of the browser tabs of every workspace that have a web view, each once.
pub fn web_content_pids(state: &State) -> Vec<i32> {
    let mut pids: Vec<i32> = state
        .tabs
        .tabs
        .borrow()
        .iter()
        .filter_map(Weak::load)
        .filter_map(|view| view.web_content_pid())
        .collect();
    pids.sort_unstable();
    pids.dedup();
    pids
}

/// Has each browser tab of `workspace` look into its page as one out of view for long does, letting its web view go
/// where it may.
pub fn discard_now(state: &State, workspace: WorkspaceId) {
    for view in tabs_of(&state.tabs, workspace) {
        view.discard_now();
    }
}

/// Whether each browser tab of `workspace` let its web view go.
pub fn discarded(state: &State, workspace: WorkspaceId) -> Vec<bool> {
    tabs_of(&state.tabs, workspace)
        .iter()
        .map(|view| view.is_discarded())
        .collect()
}

/// Builds the web view of each browser tab of `workspace` that let it go, as asking it for something does.
pub fn restore(state: &State, workspace: WorkspaceId) {
    for view in tabs_of(&state.tabs, workspace) {
        if view.is_discarded() {
            drop(view.web_view());
        }
    }
}
