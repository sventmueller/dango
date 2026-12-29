//! The menu bar while the window is in front, for the shortcuts every window has.

use ide_ui_common::util::{item, submenu};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::NSMenu;
use objc2_foundation::NSString;
use splat_i18n::{t, tf};

pub(super) fn menu(mtm: MainThreadMarker) -> Retained<NSMenu> {
    let name = ide_product::SOURCES_NAME;
    let (own, _) = submenu(
        mtm,
        name,
        vec![item(mtm, &tf("{} beenden", &[name]), Some(sel!(terminate:)), "cmd+q")],
    );
    let (edit, _) = submenu(
        mtm,
        t("Bearbeiten"),
        vec![
            item(mtm, t("Ausschneiden"), Some(sel!(cut:)), "cmd+x"),
            item(mtm, t("Kopieren"), Some(sel!(copy:)), "cmd+c"),
            item(mtm, t("Einfügen"), Some(sel!(paste:)), "cmd+v"),
            item(mtm, t("Alles auswählen"), Some(sel!(selectAll:)), "cmd+a"),
        ],
    );
    let (window, _) = submenu(
        mtm,
        t("Fenster"),
        vec![item(mtm, t("Schließen"), Some(sel!(performClose:)), "cmd+w")],
    );
    let bar = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::new());
    for part in [own, edit, window] {
        bar.addItem(&part);
    }
    bar
}
