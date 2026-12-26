//! The command palette (E229): the menu bar's commands that work in the window right now, each with its shortcut and
//! where it sits in the menus, run through its menu item so the palette never does what the menu would not. The
//! palette hands back only an entry's tag, so the tag holds the window's number and the item's place in the menus.

use std::rc::Rc;

use ide_terminal_config::Chord;
use ide_ui_terminal::palette::{self, Entry};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, Message, msg_send, sel};
use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSMenu, NSMenuItem, NSWindow};
use splat_i18n::t;

use crate::util::item;

/// How many menus deep below the menu bar the palette looks.
const LEVELS: usize = 4;
const INDEX_BITS: usize = 8;
const WINDOW_BITS: usize = 32;

pub(crate) fn menu_item(mtm: MainThreadMarker, key: &str) -> Retained<NSMenuItem> {
    item(mtm, t("Befehlspalette …"), Some(sel!(ideCommandPalette:)), key)
}

/// Opens the palette over `over`, the content of `window`'s tab, with the commands that work in the window, or closes
/// the one open there; `terminals` keeps the open palette.
pub(crate) fn open(terminals: &Rc<ide_ui_terminal::State>, window: &NSWindow, over: &objc2_app_kit::NSView) {
    let Ok(number) = u32::try_from(window.windowNumber()) else {
        return;
    };
    let app = NSApplication::sharedApplication(MainThreadMarker::from(window));
    let Some(bar) = app.mainMenu() else { return };
    let mut walk = Walk {
        window,
        number,
        services: app.servicesMenu(),
        entries: Vec::new(),
    };
    walk.menu(&bar, &[], &[]);
    palette::open_over(terminals, over, walk.entries, run);
}

/// The menu bar's walk, which collects the entries.
struct Walk<'a> {
    window: &'a NSWindow,
    number: u32,
    services: Option<Retained<NSMenu>>,
    entries: Vec<Entry>,
}

impl Walk<'_> {
    /// Collects the commands of `menu`, which lies at `path` and is titled `trail` from the menu bar down.
    fn menu(&mut self, menu: &NSMenu, path: &[usize], trail: &[String]) {
        for (index, item) in menu.itemArray().iter().enumerate() {
            if item.isSeparatorItem() || item.isHidden() || item.view().is_some() {
                continue;
            }
            let title = item.title().to_string();
            if title.is_empty() {
                continue;
            }
            let path = [path, &[index]].concat();
            if let Some(submenu) = item.submenu() {
                let services = self.services.as_deref().is_some_and(|s| std::ptr::eq(s, &*submenu));
                if !services && path.len() < LEVELS {
                    self.menu(&submenu, &path, &[trail, &[title]].concat());
                }
                continue;
            }
            if item.action().is_some_and(listed)
                && enabled_target(menu, &item, self.window).is_some()
                && let Some(tag) = encode(self.number, &path)
            {
                let shortcut = shortcut(&item.keyEquivalent().to_string(), item.keyEquivalentModifierMask());
                let place = trail.join(" ▸ ");
                self.entries.push(Entry {
                    title,
                    hidden: trail.join(" "),
                    shortcut: [place, shortcut]
                        .into_iter()
                        .filter(|part| !part.is_empty())
                        .collect::<Vec<_>>()
                        .join("   "),
                    tag,
                });
            }
        }
    }
}

/// Whether an item with `action` belongs in the palette: not the palette itself, nor the lists that grow with the
/// open windows and recent folders.
fn listed(action: Sel) -> bool {
    ![
        sel!(ideCommandPalette:),
        sel!(makeKeyAndOrderFront:),
        sel!(ideOpenRecent:),
        sel!(ideClearRecent:),
    ]
    .contains(&action)
}

/// Runs the item the entry tagged `tag` stands for, in the window it was found in.
fn run(tag: usize) {
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let Some((number, path)) = decode(tag) else { return };
    let app = NSApplication::sharedApplication(mtm);
    let Some(window) = app.windowWithWindowNumber(number) else {
        return;
    };
    let Some((&index, parents)) = path.split_last() else {
        return;
    };
    let mut menu = app.mainMenu();
    for &parent in parents {
        menu = menu
            .and_then(|menu| menu.itemAtIndex(isize::try_from(parent).ok()?))
            .and_then(|item| item.submenu());
    }
    let Some(menu) = menu else { return };
    let Ok(index) = isize::try_from(index) else { return };
    let Some(item) = menu.itemAtIndex(index) else { return };
    let (Some(action), Some(target)) = (item.action(), enabled_target(&menu, &item, &window)) else {
        return;
    };
    if app.keyWindow().is_some_and(|key| std::ptr::eq(&*key, &*window)) {
        menu.performActionForItemAtIndex(index);
    } else {
        // A self-test's app is never the active one, so it has no key window the menu could send to.
        let sender: &AnyObject = item.as_ref();
        // SAFETY: The target answers the action, which takes the sender, the item, as AppKit requires of menu items.
        unsafe { app.sendAction_to_from(action, Some(&target), Some(sender)) };
    }
}

/// Whom `item` of `menu` sends its action to with `window` as the key window, if the menu enables it then: its
/// target, else the first along the window's responder chain, its delegate, the application and its delegate that
/// answers the action, asked as AppKit asks before it shows the menu.
fn enabled_target(menu: &NSMenu, item: &NSMenuItem, window: &NSWindow) -> Option<Retained<AnyObject>> {
    let action = item.action()?;
    let target = item.target().or_else(|| chain_target(window, action))?;
    let enabled = if !menu.autoenablesItems() {
        item.isEnabled()
    } else if target.class().responds_to(sel!(validateMenuItem:)) {
        // SAFETY: An object that answers `validateMenuItem:` takes a menu item and returns a BOOL.
        unsafe { msg_send![&*target, validateMenuItem: item] }
    } else if target.class().responds_to(sel!(validateUserInterfaceItem:)) {
        // SAFETY: An object that answers `validateUserInterfaceItem:` takes a menu item and returns a BOOL.
        unsafe { msg_send![&*target, validateUserInterfaceItem: item] }
    } else {
        true
    };
    enabled.then_some(target)
}

/// The first object that answers `action` for `window` as the key window.
fn chain_target(window: &NSWindow, action: Sel) -> Option<Retained<AnyObject>> {
    let mut next = window.firstResponder();
    while let Some(responder) = next {
        if ide_ui_common::util::responds(responder.as_ref(), action) {
            let object: &AnyObject = responder.as_ref();
            return Some(object.retain());
        }
        // SAFETY: A responder's next one is a responder or nil.
        next = unsafe { responder.nextResponder() };
    }
    let app = NSApplication::sharedApplication(MainThreadMarker::from(window));
    let application: &AnyObject = app.as_ref();
    [
        window.delegate().map(Retained::<AnyObject>::from),
        Some(application.retain()),
        app.delegate().map(Retained::<AnyObject>::from),
    ]
    .into_iter()
    .flatten()
    .find(|other| ide_ui_common::util::responds(other, action))
}

fn encode(window: u32, path: &[usize]) -> Option<usize> {
    if path.len() > LEVELS {
        return None;
    }
    let mut tag = u64::from(window);
    for (level, index) in path.iter().enumerate() {
        let step = u64::try_from(index + 1).ok().filter(|step| *step < 1 << INDEX_BITS)?;
        tag |= step << (WINDOW_BITS + INDEX_BITS * level);
    }
    usize::try_from(tag).ok()
}

fn decode(tag: usize) -> Option<(isize, Vec<usize>)> {
    let tag = u64::try_from(tag).ok()?;
    let window = isize::try_from(tag & u64::from(u32::MAX)).ok()?;
    let mut rest = tag >> WINDOW_BITS;
    let mut path = Vec::new();
    while rest != 0 {
        path.push(usize::try_from(rest & ((1 << INDEX_BITS) - 1)).ok()?.checked_sub(1)?);
        rest >>= INDEX_BITS;
    }
    Some((window, path))
}

/// The key equivalent `equivalent` with the modifiers `mask` as the palette writes shortcuts, such as `⇧⌘P`; empty
/// for none.
fn shortcut(equivalent: &str, mask: NSEventModifierFlags) -> String {
    let mut chars = equivalent.chars();
    let (Some(key), None) = (chars.next(), chars.next()) else {
        return String::new();
    };
    palette::glyphs(&Chord {
        ctrl: mask.contains(NSEventModifierFlags::Control),
        alt: mask.contains(NSEventModifierFlags::Option),
        // AppKit reads an upper-case key equivalent as one with ⇧.
        shift: mask.contains(NSEventModifierFlags::Shift) || key.is_uppercase(),
        cmd: mask.contains(NSEventModifierFlags::Command),
        key: key_name(key),
    })
}

/// The name a chord gives the key AppKit writes as `key` in a key equivalent.
fn key_name(key: char) -> String {
    let named = [
        ('\r', "enter"),
        ('\t', "tab"),
        (' ', "space"),
        ('\u{1b}', "escape"),
        ('\u{8}', "backspace"),
        ('\u{7f}', "backspace"),
    ];
    if let Some((_, name)) = named.iter().find(|(c, _)| *c == key) {
        return (*name).to_string();
    }
    let code = u32::from(key);
    let function = [
        (objc2_app_kit::NSUpArrowFunctionKey, "up"),
        (objc2_app_kit::NSDownArrowFunctionKey, "down"),
        (objc2_app_kit::NSLeftArrowFunctionKey, "left"),
        (objc2_app_kit::NSRightArrowFunctionKey, "right"),
        (objc2_app_kit::NSDeleteFunctionKey, "delete"),
        (objc2_app_kit::NSHomeFunctionKey, "home"),
        (objc2_app_kit::NSEndFunctionKey, "end"),
        (objc2_app_kit::NSPageUpFunctionKey, "pageup"),
        (objc2_app_kit::NSPageDownFunctionKey, "pagedown"),
    ];
    if let Some((_, name)) = function.iter().find(|(c, _)| *c == code) {
        return (*name).to_string();
    }
    if (objc2_app_kit::NSF1FunctionKey..=objc2_app_kit::NSF19FunctionKey).contains(&code) {
        return format!("f{}", code - objc2_app_kit::NSF1FunctionKey + 1);
    }
    key.to_lowercase().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_finds_its_window_and_item_again() {
        let tag = encode(0xdead_beef, &[3, 0, 254]).expect("fits");
        assert_eq!(decode(tag), Some((0xdead_beef, vec![3, 0, 254])));
        assert_eq!(encode(1, &[255]), None, "an index past a byte");
        assert_eq!(encode(1, &[0; LEVELS + 1]), None, "too deep");
    }

    #[test]
    fn shortcuts_read_as_the_menus_write_them() {
        let command = NSEventModifierFlags::Command;
        assert_eq!(shortcut("p", command | NSEventModifierFlags::Shift), "⇧⌘P");
        assert_eq!(shortcut("P", command), "⇧⌘P");
        assert_eq!(shortcut("`", NSEventModifierFlags::Control), "⌃`");
        assert_eq!(shortcut("\r", command | NSEventModifierFlags::Shift), "⇧⌘↩");
        let f6 = char::from_u32(objc2_app_kit::NSF1FunctionKey + 5).expect("a function key");
        assert_eq!(shortcut(&f6.to_string(), NSEventModifierFlags::empty()), "F6");
        let left = char::from_u32(objc2_app_kit::NSLeftArrowFunctionKey).expect("an arrow");
        assert_eq!(
            shortcut(&left.to_string(), command | NSEventModifierFlags::Option),
            "⌥⌘←"
        );
        assert_eq!(shortcut("", command), "");
    }
}
