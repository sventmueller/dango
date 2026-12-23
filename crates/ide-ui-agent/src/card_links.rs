//! Where the cards of a timeline lead: the file a tool's card names, the links of an answer, and its copy.

use std::path::Path;

use ide_thread::{Entry, EntryKind, ToolView};
use ide_ui_common::util::ns;
use ide_ui_common::workspace_host::Files;
use objc2_app_kit::{NSBeep, NSWorkspace};
use objc2_foundation::{NSArray, NSURL};

use crate::links::{self, Click};
use crate::tab::AgentTab;
use crate::tab_ref::TabRef;

/// Copies the answer `id` as markdown.
pub(crate) fn copy_entry(tab: &AgentTab, id: u64) {
    let Some(entry) = tab.entry(id) else { return };
    let EntryKind::AgentMessage(message) = &entry.kind else {
        return;
    };
    crate::actions::copy_text(&message.markdown);
}

/// The file the card of `entry` names, a Read's, an Edit's or a Write's.
fn file_of(entry: &Entry) -> Option<&Path> {
    let EntryKind::ToolCall(call) = &entry.kind else {
        return None;
    };
    match &call.view {
        ToolView::Read { path, .. } | ToolView::Edit { path, .. } | ToolView::Write { path, .. } => Some(path.as_ref()),
        _ => None,
    }
}

/// Opens the file a Read, Edit or Write card names.
pub(crate) fn open_path_of(tab: &AgentTab, id: u64) {
    let Some(path) = tab.entry(id).and_then(|entry| Some(tab.cwd().join(file_of(&entry)?))) else {
        return;
    };
    if let Some(controller) = tab.controller() {
        controller.open_file(&path);
    }
}

/// Opens the file or folder a clicked link of an answer names; `false` for an address AppKit opens.
pub(crate) fn open_link(tab: &AgentTab, address: &str) -> bool {
    if links::leaves_to_appkit(address, tab.cwd()) {
        return false;
    }
    let (back, cwd, address) = (TabRef::of(tab), tab.cwd().to_owned(), address.to_owned());
    ide_ui_common::disk::asked(
        &ide_core::lane::READS,
        "looking where a link leads",
        move || {
            let click = links::click(&address, &cwd);
            let folder = matches!(&click, Click::Path(path) if path.is_dir());
            (click, folder)
        },
        move |(click, folder)| {
            if let Some(tab) = back.get() {
                follow_link(&tab, click, folder);
            }
        },
    );
    true
}

/// Opens what a clicked link leads to, a `folder` or a file.
fn follow_link(tab: &AgentTab, click: Click, folder: bool) {
    match (click, tab.controller()) {
        // A folder's bundle would start as an app, so it is only shown.
        (Click::Path(path), _) if folder => {
            let url = NSURL::fileURLWithPath(&ns(&path.to_string_lossy()));
            NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
        }
        (Click::Path(path), Some(controller)) => controller.open_file(&path),
        _ => NSBeep(),
    }
}

#[cfg(test)]
mod tests {
    use ide_thread::{Lane, Thread, ThreadId, ToolCall, ToolKind, Update};

    use super::*;

    #[test]
    fn only_a_card_that_names_a_file_leads_to_one() {
        let mut thread = Thread::new(ThreadId::from("t"), "test", "/w");
        let mut lead = |view: Option<ToolView>| {
            let mut call = ToolCall::new("c", "Tool", ToolKind::Other);
            if let Some(view) = view {
                call.view = view;
            }
            thread.apply(Update::Put {
                lane: Lane::Main,
                key: None,
                at: std::time::UNIX_EPOCH,
                entry: EntryKind::ToolCall(call),
            });
            let entry = thread.entries(&Lane::Main).last().cloned().unwrap();
            file_of(&entry).map(Path::to_path_buf)
        };
        let write = ToolView::Write {
            path: "src/a.rs".into(),
            content: String::new(),
        };
        assert_eq!(lead(Some(write)), Some("src/a.rs".into()));
        assert_eq!(lead(None), None);
    }
}
