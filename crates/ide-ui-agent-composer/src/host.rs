//! The app as the composer reaches it: the files of a workspace that match an `@` mention, what a prompt takes from
//! the workspace, and dictation into a composer, which not every app has.

use std::path::PathBuf;
use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSTextField, NSTextView, NSView, NSWindow};

use ide_ui_common::workspace_host::WorkspaceId;

/// A file of a workspace that matches what the user typed after `@`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// The path relative to the workspace's base path, with `/` between folders.
    pub path: String,
}

/// A microphone the app puts into a composer: its view beside the text, the button in it, which stands over the send
/// button, and the line of the status bar that says what dictation does.
pub struct Dictation {
    /// The view beside the composer's text.
    pub view: Retained<NSView>,
    /// The microphone button within `view`.
    pub button: Retained<NSView>,
    pub line: Retained<NSTextField>,
    /// What the app keeps of it, which `DictationHost::dictate_into` gets back.
    pub kept: Box<dyn std::any::Any>,
}

/// What a prompt takes from the workspace: its terminal, editor selection, files and the pages of its windows.
pub trait ContextHost {
    /// The label and recent text of the terminal in view in `workspace`, else of the one opened last.
    fn recent_output(&self, workspace: WorkspaceId) -> Option<(String, String)>;
    /// The selection of the editor in view in `workspace`, else of any of its editors that has one: its file, first
    /// and last line from 1, and text; a terminal has none.
    fn editor_selection(&self, workspace: WorkspaceId) -> Option<(PathBuf, (u32, u32), String)> {
        let _ = workspace;
        None
    }
    /// Looks for the files below the base path of `workspace` that match `query`, at most `limit`, off the main
    /// thread.
    fn query_files(&self, workspace: WorkspaceId, query: &str, limit: usize, answer: Box<dyn FnOnce(Vec<Hit>) + Send>);
    /// The windows of the tabs of `workspace`, in which `@browser` looks for a page.
    fn tab_windows(&self, workspace: WorkspaceId) -> Vec<Retained<NSWindow>> {
        let _ = workspace;
        Vec::new()
    }
}

/// A composer as a dictation into it sees it.
pub trait DictatedField {
    /// Shows a text in the composer's workspace, for a dictation whose composer closed; whether there was one.
    fn notice(&self, text: &str) -> bool;
    /// Whether the composer is still open though no window shows it, as that of a tab behind another one.
    fn is_open(&self) -> bool {
        false
    }
    /// A dictation into the composer began or ended.
    fn changed(&self) {}
    /// Sends what the composer holds, as the text of a dictation ended by `send_dictation` is in it.
    fn send(&self) {}
}

/// Dictation into a composer, which not every app has.
pub trait DictationHost {
    /// A microphone for a composer; none where the app has no dictation.
    fn dictation(&self, mtm: MainThreadMarker) -> Option<Dictation> {
        let _ = mtm;
        None
    }
    /// Has `dictation` go into the text view `text` of the composer `field`.
    fn dictate_into(&self, dictation: &Dictation, text: &NSTextView, field: Rc<dyn DictatedField>) {
        let _ = (dictation, text, field);
    }
    /// Whether a dictation into `text` records or waits for its text.
    fn is_dictating(&self, text: &NSTextView) -> bool {
        let _ = text;
        false
    }
    /// Ends a dictation into `text` and has its field send once the text is in; whether one ran.
    fn send_dictation(&self, text: &NSTextView) -> bool {
        let _ = text;
        false
    }
    /// Ends a dictation into `text` as Esc does; whether one ran.
    fn cancel_dictation(&self, text: &NSTextView) -> bool {
        let _ = text;
        false
    }
}

/// What the composer needs of the app: the workspace's files and dictation.
pub trait Host: ContextHost + DictationHost {}

impl<T: ContextHost + DictationHost + ?Sized> Host for T {}

ide_ui_common::host_slot! {
    /// Makes `host` the app the composers belong to; once, before the first composer opens.
    pub fn install(Host);
    /// The app the composers belong to.
    pub fn host() expects "the agent tabs install the composer's host before the first composer";
}
