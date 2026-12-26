//! The editor's context menu: the text view's own entries, with the Format menu in a Markdown document or the
//! language server's formatting and code actions in code.

use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
use objc2_foundation::NSCopying;
use splat_i18n::t;

use crate::util::{ns, set_target};
use crate::view::EditorTextView;

/// Adds the format entry and the code actions to `menu`, the text view's context menu, after its cut, copy and paste.
pub(crate) fn extend(view: &EditorTextView, menu: &NSMenu) {
    navigation(view, menu);
    let format = if crate::host::style().splat_in_context_menu {
        markdown_items(view)
    } else {
        Vec::from_iter(format_item(view))
    };
    let items: Vec<Retained<NSMenuItem>> = format
        .into_iter()
        .chain(action_items(view))
        .chain(rewrite_item(view))
        .chain(view.parts().extras().iter().flat_map(|extra| extra.context_items(view)))
        .chain(crate::permalink::context_items(view))
        .chain(crate::file_history::context_items(view))
        .chain(crate::local_history::context_items(view))
        .chain(crate::encoding::context_items(view))
        .collect();
    if items.is_empty() {
        return;
    }
    let at = after_paste(menu);
    menu.insertItem_atIndex(&NSMenuItem::separatorItem(view.mtm()), at);
    for (offset, item) in (1..).zip(&items) {
        aim(item, view);
        menu.insertItem_atIndex(item, at + offset);
    }
}

/// The Format menu of a Markdown document, without shortcuts, and "In Splat öffnen".
fn markdown_items(view: &EditorTextView) -> Vec<Retained<NSMenuItem>> {
    if !crate::markdown::is_markdown(view) {
        return Vec::new();
    }
    let mut items = vec![crate::markdown::format_menu(view.mtm(), &|_| String::new())];
    if let Some(path) = view.document().path() {
        items.extend(crate::markdown::open_in_splat_item(view.cx(), view.mtm(), path));
    }
    items
}

/// Copies of the menu bar's code action items, where the language server offers code actions.
fn action_items(view: &EditorTextView) -> Vec<Retained<NSMenuItem>> {
    let Some(main) = NSApplication::sharedApplication(view.mtm()).mainMenu() else {
        return vec![];
    };
    if offered(view, &main, sel!(ideQuickFix:)).is_none() {
        return vec![];
    }
    [sel!(ideQuickFix:), sel!(ideRefactor:), sel!(ideSourceActions:)]
        .into_iter()
        .filter_map(|action| find(&main, action).map(|item| item.copy()))
        .collect()
}

/// Puts copies of the menu bar's places to go from the symbol at the top of `menu`, where a language server serves the
/// editor; those the server does not offer show greyed out.
fn navigation(view: &EditorTextView, menu: &NSMenu) {
    let Some(main) = NSApplication::sharedApplication(view.mtm()).mainMenu() else {
        return;
    };
    if offered(view, &main, sel!(ideDefinition:)).is_none() {
        return;
    }
    let actions = [
        sel!(ideDefinition:),
        sel!(ideImplementation:),
        sel!(ideTypeDefinition:),
        sel!(ideDeclaration:),
    ];
    let items: Vec<Retained<NSMenuItem>> = actions
        .into_iter()
        .filter_map(|action| find(&main, action).map(|item| item.copy()))
        .collect();
    for (at, item) in (0..).zip(&items) {
        aim(item, view);
        menu.insertItem_atIndex(item, at);
    }
    if !items.is_empty() {
        menu.insertItem_atIndex(
            &NSMenuItem::separatorItem(view.mtm()),
            isize::try_from(items.len()).unwrap_or(0),
        );
    }
}

/// A copy of the menu bar's Format menu for Markdown, or of its "Dokument formatieren" where a language server
/// formats the code; the copy keeps the shortcuts the keymap gave the original.
fn format_item(view: &EditorTextView) -> Option<Retained<NSMenuItem>> {
    let main = NSApplication::sharedApplication(view.mtm()).mainMenu()?;
    if crate::markdown::is_markdown(view) {
        let format = main.itemWithTitle(&ns(t("Format")))?;
        let copy = format.copy();
        copy.setSubmenu(Some(&format.submenu()?.copy()));
        return Some(copy);
    }
    offered(view, &main, sel!(ideFormat:)).map(|item| item.copy())
}

/// A copy of the menu bar's item that has a model rewrite the selection, where this file's text is rewritten.
fn rewrite_item(view: &EditorTextView) -> Option<Retained<NSMenuItem>> {
    let main = NSApplication::sharedApplication(view.mtm()).mainMenu()?;
    offered(view, &main, sel!(ideRewrite:)).map(|item| item.copy())
}

/// The item of the menu bar `main` for `action`, where a part offers it for `view`.
fn offered(view: &EditorTextView, main: &NSMenu, action: Sel) -> Option<Retained<NSMenuItem>> {
    let item = find(main, action)?;
    let mut answers = view
        .parts()
        .extras()
        .iter()
        .filter_map(|extra| extra.validate(view, &item));
    (answers.next() == Some(true)).then_some(item)
}

fn find(menu: &NSMenu, action: Sel) -> Option<Retained<NSMenuItem>> {
    menu.itemArray().iter().find_map(|item| {
        if item.action() == Some(action) {
            return Some(item);
        }
        item.submenu().and_then(|submenu| find(&submenu, action))
    })
}

/// Sends the actions of `item` and its submenu to `view`, which need not be the first responder when it is clicked;
/// an item with a target of its own keeps it.
fn aim(item: &NSMenuItem, view: &EditorTextView) {
    match item.submenu() {
        Some(submenu) => {
            for child in submenu.itemArray().iter() {
                aim(&child, view);
            }
        }
        None if item.action().is_some() && item.target().is_none() => set_target(item, view),
        None => {}
    }
}

/// Where the group with Paste ends, or the menu's end.
fn after_paste(menu: &NSMenu) -> isize {
    let items = menu.itemArray();
    let paste = items.iter().position(|item| item.action() == Some(sel!(paste:)));
    let end = paste.and_then(|at| {
        items
            .iter()
            .skip(at)
            .position(|item| item.isSeparatorItem())
            .map(|offset| at + offset)
    });
    isize::try_from(end.unwrap_or(items.len())).unwrap_or(menu.numberOfItems())
}
