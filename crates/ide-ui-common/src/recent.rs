//! The recent folders in a menu.

use std::path::PathBuf;

use dispatch2::MainThreadBound;
use ide_core::lane::PREVIEW;
use ide_core::main_thread::marker;
use objc2::MainThreadMarker;
use objc2::rc::Weak;
use objc2::runtime::{AnyObject, Sel};
use objc2_app_kit::NSMenu;
use objc2_foundation::NSString;

use crate::disk;
use crate::util::{item, ns, separator, set_target};

/// Adds an item for each of `folders` to the end of `menu`, which sends `action` to `target` with the folder as its
/// represented object, and a separator after them. The menu shows them all at once; those that are gone leave it once
/// the disk said so, which on a network volume may take a while (E513).
pub fn add_folders(mtm: MainThreadMarker, menu: &NSMenu, folders: Vec<PathBuf>, action: Sel, target: &AnyObject) {
    if folders.is_empty() {
        return;
    }
    for folder in &folders {
        let entry = item(mtm, &crate::panel::display_path(folder), Some(action), "");
        // SAFETY: A menu item can represent an object of any type.
        unsafe { entry.setRepresentedObject(Some(&ns(&folder.to_string_lossy()))) };
        set_target(&entry, target);
        menu.addItem(&entry);
    }
    menu.addItem(&separator(mtm));
    let menu = MainThreadBound::new(Weak::from(menu), mtm);
    disk::asked(
        &PREVIEW,
        "looking for the recent folders",
        move || folders.into_iter().filter(|folder| !folder.is_dir()).collect(),
        move |gone: Vec<PathBuf>| {
            if let Some(menu) = marker().and_then(|mtm| menu.get(mtm).load()) {
                remove_folders(&menu, &gone);
            }
        },
    );
}

/// Takes the items of the folders `gone` out of `menu`, and the separator after them with the last one.
fn remove_folders(menu: &NSMenu, gone: &[PathBuf]) {
    for folder in gone {
        let name = ns(&folder.to_string_lossy());
        let object: &AnyObject = &name;
        // SAFETY: The object is only compared with what the menu's items represent.
        let at = unsafe { menu.indexOfItemWithRepresentedObject(Some(object)) };
        if at < 0 {
            continue;
        }
        menu.removeItemAtIndex(at);
        let left = |at: isize| {
            (at >= 0 && at < menu.numberOfItems())
                .then(|| menu.itemAtIndex(at))
                .flatten()
        };
        let folder_before = left(at - 1).is_some_and(|item| {
            item.representedObject()
                .is_some_and(|object| object.downcast_ref::<NSString>().is_some())
        });
        if !folder_before && left(at).is_some_and(|item| item.isSeparatorItem()) {
            menu.removeItemAtIndex(at);
        }
    }
}
