//! The Git panel of a workspace the user does not trust: it reads no git, so every action finds no repository and
//! leaves the panel as it was, while the actions that ask the app still ask it.

use ide_ui_common::workspace_host::Workspace;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{MainThreadMarker, Message, msg_send, sel};
use objc2_app_kit::{NSMenu, NSMenuItem, NSOutlineView, NSOutlineViewDataSource, NSTableRowView, NSTextView, NSView};
use objc2_foundation::{NSNotification, NSString, NSUndoManager};

use crate::stub;

type Panel = ProtocolObject<dyn NSOutlineViewDataSource>;

/// The first outline view in `view` or below it.
fn outline_in(view: &NSView) -> Option<Retained<NSOutlineView>> {
    if let Some(outline) = view.downcast_ref::<NSOutlineView>() {
        return Some(outline.retain());
    }
    view.subviews().iter().find_map(|child| outline_in(&child))
}

/// Sends the action `action` to the panel, as a button or a menu item with `sender` would.
fn send(panel: &Panel, action: Sel, sender: Option<&AnyObject>) {
    // SAFETY: Each action the test sends is a method of the panel that takes its sender and returns nothing, so the
    // pointer `performSelector:` hands back is never read.
    let _: *mut AnyObject = unsafe { msg_send![panel, performSelector: action, withObject: sender] };
}

/// The actions of the panel's buttons, menus and keys, which find nothing to act on before git ran.
fn actions() -> Vec<Sel> {
    vec![
        sel!(ideGitStage:),
        sel!(ideGitUnstage:),
        sel!(ideGitDiscard:),
        sel!(ideGitOpen:),
        sel!(ideGitResolve:),
        sel!(ideGitContinue:),
        sel!(ideGitAbort:),
        sel!(ideGitDiff:),
        sel!(ideGitCopyHash:),
        sel!(ideGitCopyMessage:),
        sel!(ideGitBranchHere:),
        sel!(ideGitCommitPush:),
        sel!(ideGitCommitSync:),
        sel!(ideGitStash:),
        sel!(ideGitStashStaged:),
        sel!(ideGitApplyStash:),
        sel!(ideGitPopStash:),
        sel!(ideGitDropStash:),
        sel!(ideGitRowClicked:),
        sel!(ideGitRowDoubleClicked:),
        sel!(ideGitStageAll:),
        sel!(ideGitUnstageAll:),
        sel!(ideGitCommit:),
        sel!(ideGitAmend:),
        sel!(ideGitShowOutput:),
        sel!(ideGitDismissProblem:),
        sel!(ideGitFetch:),
        sel!(ideGitPull:),
        sel!(ideGitPush:),
        sel!(ideGitCancel:),
        sel!(ideGitNewBranch:),
        sel!(ideGitRetry:),
        sel!(ideGitInit:),
    ]
}

/// The branch popup's items: a new branch, a new worktree and a branch by its name.
fn branch_items(mtm: MainThreadMarker) -> Vec<Retained<NSMenuItem>> {
    let items: Vec<Retained<NSMenuItem>> = (0..3).map(|_| NSMenuItem::new(mtm)).collect();
    items[0].setTag(1);
    items[1].setTag(2);
    // SAFETY: The popup's items carry the branch's name as an NSString, which the item retains.
    unsafe { items[2].setRepresentedObject(Some(&NSString::from_str("topic"))) };
    items
}

/// The panel answers its outline view, its menu and its text view.
fn panel_feeds_its_views(mtm: MainThreadMarker, panel: &Panel, outline: &NSOutlineView) {
    let none: Option<&AnyObject> = None;
    // SAFETY: The data source and delegate methods the panel implements, with arguments of their types.
    unsafe {
        let count: isize = msg_send![panel, outlineView: outline, numberOfChildrenOfItem: none];
        assert!(count >= 0);
        let item: Retained<AnyObject> = msg_send![panel, outlineView: outline, child: 0isize, ofItem: none];
        let _: bool = msg_send![panel, outlineView: outline, isItemExpandable: &*item];
        let _: Option<Retained<NSView>> =
            msg_send![panel, outlineView: outline, viewForTableColumn: None::<&AnyObject>, item: &*item];
        let _: Option<Retained<NSTableRowView>> = msg_send![panel, outlineView: outline, rowViewForItem: &*item];
        let height: f64 = msg_send![panel, outlineView: outline, heightOfRowByItem: &*item];
        assert!(height > 0.0);
        let menu = NSMenu::new(mtm);
        let _: () = msg_send![panel, menuNeedsUpdate: &*menu];
        let note =
            NSNotification::notificationWithName_object(&NSString::from_str("NSTextDidChangeNotification"), None);
        let _: () = msg_send![panel, textDidChange: &*note];
        let _: () = msg_send![panel, outlineViewItemDidExpand: &*note];
        let _: () = msg_send![panel, outlineViewItemDidCollapse: &*note];
        let text = NSTextView::new(mtm);
        let undo: Option<Retained<NSUndoManager>> = msg_send![panel, undoManagerForTextView: &*text];
        assert!(undo.is_some(), "the commit message keeps its own undo");
    }
}

/// Only the commands that need a repository wait for one.
fn menu_items_wait_for_git(mtm: MainThreadMarker, panel: &Panel) {
    let stash = NSMenuItem::new(mtm);
    // SAFETY: An action selector the panel answers.
    unsafe { stash.setAction(Some(sel!(ideGitStash:))) };
    let plain = NSMenuItem::new(mtm);
    // SAFETY: The menu validation method the panel implements, with an item.
    let (stash_ok, plain_ok): (bool, bool) = unsafe {
        (
            msg_send![panel, validateMenuItem: &*stash],
            msg_send![panel, validateMenuItem: &*plain],
        )
    };
    assert!(!stash_ok, "nothing to stash before git ran");
    assert!(plain_ok, "an item without an action stays enabled");
}

pub(crate) fn run(mtm: MainThreadMarker) {
    let workspace = Workspace::open(stub::WORKSPACE).expect("the stub's workspace is open");
    let page = ide_ui_git::panel_view(&workspace).expect("an open workspace has a Git panel");
    assert!(
        ide_ui_git::panel_accessory(&workspace).is_some(),
        "the built panel has its title row buttons"
    );
    let outline = outline_in(&page).expect("the panel lists its rows in an outline");
    // SAFETY: A property getter of the outline view, read on the main thread while the panel that it names lives.
    let panel = unsafe { outline.dataSource() }.expect("the panel feeds its outline");
    panel_feeds_its_views(mtm, &panel, &outline);
    menu_items_wait_for_git(mtm, &panel);
    let menu_item = NSMenuItem::new(mtm);
    for action in actions() {
        send(&panel, action, None);
        send(&panel, action, Some(&menu_item));
    }
    for item in branch_items(mtm) {
        send(&panel, sel!(ideGitBranch:), Some(&item));
    }
    send(&panel, sel!(ideGitTrust:), None);
    send(&panel, sel!(ideGitRunThere:), None);
    assert_eq!(stub::heard(), ["trust", "run there"]);
    page.setHidden(true);
    page.setHidden(false);
    let state = stub::state();
    assert!(
        !ide_ui_git::has_commit(&state, &workspace),
        "an untrusted workspace's git stays unread"
    );
    assert_eq!(ide_ui_git::summary(&state, &workspace), None);
    ide_ui_git::detach(&state, &workspace);
}
