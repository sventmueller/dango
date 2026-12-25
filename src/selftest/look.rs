//! The `look` scenario: a theme colours the window, the sidebar, the editor and the terminal and leaves them again; the
//! transparency follows its sliders percent by percent, for the sidebar and for code apart, and stays off the
//! theme's limit; the settings page shows what is stored, and its menus and fields store what is chosen. It pictures each state over a white and a black window.

use std::path::PathBuf;

use ide_core::settings::Settings;
use ide_theme::{Area, Choice, Transparency};
use ide_ui_common::appearance::Wish;
use ide_ui_common::util::ns;
use ide_ui_terminal::probe::TerminalProbe as _;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSPopUpButton, NSScreen, NSSlider, NSSwitch, NSWindow, NSWindowOrderingMode,
    NSWindowStyleMask,
};

use super::{check, finish, give_up, helpers};
use crate::window::{self, WindowController};

const SCENARIO: &str = "look";
const PROJECT: &str = "look-project";
const FILE: &str = "src/orders.rs";
const CODE: &str = include_str!("look/orders.rs.txt");
/// A theme no surface has by chance: whatever stays grey in its pictures paints past the colour table.
const SIGNAL: &str = include_str!("look/signal.json");

/// The name of the window laid behind the project's.
const BEHIND: &str = "look-behind";

type Step = fn(PathBuf);

pub(crate) fn run() {
    let files = [
        (FILE, CODE),
        ("src/lib.rs", "pub mod orders;\n"),
        ("README.md", "# Orders\n\nA **small** project.\n"),
    ];
    helpers::open_project(SCENARIO, PROJECT, &files, |controller| {
        let root = helpers::root(PROJECT);
        controller.tabs().open_file(&root.join(FILE));
        let themes = ide_theme::themes(SIGNAL).unwrap_or_default();
        check(
            "the test's themes are read",
            themes.len() == 2,
            format!("{}", themes.len()),
        );
        crate::window::app().extensions().set_themes(themes);
        helpers::wait_for_editor(&root.clone(), &root.join(FILE), move |editor| {
            check("the file opens", editor.is_some(), "");
            if let Some(controller) = window::for_project(&root) {
                // Its selection has to follow the theme in the pictures.
                crate::probe::select_in_tree(&controller, &root.join("README.md"));
            }
            settled(root, |root| {
                pictured(&root, "native", 0);
                themed(root);
            });
        });
    });
}

fn wish(theme: &str, frame: u8, content: u8) -> Wish {
    Wish {
        dark: None,
        choice: Choice {
            themed: !theme.is_empty(),
            theme: theme.to_owned(),
            ..Choice::default()
        },
        transparency: Transparency { frame, content },
    }
}

/// Makes every scenario's windows as transparent as `IDE_SELFTEST_TRANSPARENCY` says in percent, for measurements.
pub(super) fn follow_variable() {
    let percent = std::env::var("IDE_SELFTEST_TRANSPARENCY")
        .ok()
        .and_then(|percent| percent.parse().ok());
    if let Some(percent) = percent {
        ide_ui_settings::store_wish(&wish("", percent, percent));
    }
}

/// Stores `wish` as the settings do, and goes on once the windows took it up.
fn dressed(wish: &Wish, then: Step, root: PathBuf) {
    let kept = ide_ui_settings::store_wish(wish);
    check("the choice is stored", kept, format!("{wish:?}"));
    settled(root, then);
}

/// Goes on once the project's window is drawn twice in a row: the terminal and the glass show a change one turn after
/// the views that hold them.
fn settled(root: PathBuf, then: impl FnOnce(PathBuf) + 'static) {
    helpers::when_drawn(root, move |root| helpers::when_drawn(root, then));
}

fn front(root: &std::path::Path) -> Option<(Retained<WindowController>, Retained<NSWindow>)> {
    let controller = window::for_project(root)?;
    let window = controller.window()?;
    Some((controller, window))
}

fn themed(root: PathBuf) {
    dressed(&wish("Signal Dark", 0, 0), themed_shown, root);
}

fn themed_shown(root: PathBuf) {
    let shown = ide_ui_common::theme::current().map(|look| look.theme().name.clone());
    let opaque = front(&root).is_some_and(|(_, window)| window.isOpaque());
    check(
        "the theme shows, and without transparency the window stays opaque",
        shown.as_deref() == Some("Signal Dark") && opaque,
        format!("{shown:?}, opaque {opaque}"),
    );
    pictured(&root, "theme", 0);
    if let Some((controller, _)) = front(&root) {
        crate::terminal::open_tab(&controller, None);
    }
    helpers::wait_for(
        || {
            let view = terminal()?;
            view.visible_lines()
                .iter()
                .any(|line| !line.trim().is_empty())
                .then_some(view)
        },
        move |view| {
            let Some(view) = view else {
                return give_up(SCENARIO, "the shell shows its prompt");
            };
            view.type_text(
                "clear; printf '\\033[31mred \\033[32mgreen \\033[34mblue \\033[0m\\033[44m own %s \\033[0m\\n' ground\r",
            );
            helpers::wait_until(
                || terminal().is_some_and(|view| view.visible_lines().iter().any(|line| line.contains("own ground"))),
                move |printed| {
                    check("the terminal shows its colours", printed, "");
                    settled(root, |root| {
                        pictured(&root, "theme-terminal", 0);
                        dressed(&wish("Signal Dark", 37, 37), translucent, root);
                    });
                },
            );
        },
    );
}

fn terminal() -> Option<Retained<ide_ui_terminal::TerminalView>> {
    ide_ui_terminal::probe::view(ide_ui_terminal::probe::latest()?.0)
}

fn translucent(root: PathBuf) {
    let opaque = front(&root).is_none_or(|(_, window)| window.isOpaque());
    let share = ide_ui_common::ground::share(Area::Content);
    check(
        "a single percent counts, and the terminal lets the desktop through",
        !opaque && (share - 0.37).abs() < 1e-9 && ide_ui_common::ground::behind_documents(),
        format!("opaque {opaque}, share {share}"),
    );
    over(&root, "terminal-37", |root| {
        if let Some((controller, _)) = front(&root) {
            controller.tabs().open_file(&root.join(FILE));
        }
        settled(root, |root| {
            over(&root, "editor-37", |root| {
                dressed(&wish("Signal Dark", 37, 0), covered, root)
            });
        });
    });
}

fn covered(root: PathBuf) {
    check(
        "code covers the desktop while the sidebar lets it through",
        !ide_ui_common::ground::behind_documents() && ide_ui_common::ground::share(Area::Frame) > 0.0,
        "",
    );
    over(&root, "covered-37", |root| {
        dressed(&wish("Signal Light", 20, 20), light, root)
    });
}

fn light(root: PathBuf) {
    over(&root, "light-20", |root| dressed(&wish("", 40, 40), native, root));
}

fn native(root: PathBuf) {
    check(
        "the system's colours are back",
        ide_ui_common::theme::current().is_none(),
        "",
    );
    over(&root, "native-40", settings);
}

/// The settings page: the slider's arrow key moves it by one percent and stores it.
fn settings(root: PathBuf) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    ide_ui_settings::show(window::app().settings(), mtm);
    ide_ui_settings::probe::select_page(ide_ui_settings::probe::LOOK_TAB);
    helpers::wait_for(slider, move |slider| {
        let Some(slider) = slider else {
            return give_up(SCENARIO, "the page shows the slider");
        };
        let before = slider.doubleValue();
        slider.setDoubleValue(before + 1.0);
        super::settings_general::act(&slider);
        let stored = Settings::load_user().get(&ide_ui_settings::keys::TRANSPARENCY);
        check(
            "the slider stands where the settings are and stores a single step",
            (before - 40.0).abs() < 1e-9 && stored.frame == 41 && stored.content == 40,
            format!("{before} became {stored:?}"),
        );
        if let Some(window) = ide_ui_settings::probe::window() {
            super::snapshot(&window, "look-settings-native");
        }
        dressed(&wish("Signal Dark", 41, 41), settings_themed, root);
    });
}

fn settings_themed(root: PathBuf) {
    if let Some(window) = ide_ui_settings::probe::window() {
        super::snapshot(&window, "look-settings-theme");
    }
    chosen_in_menus(move || {
        if let Some(window) = ide_ui_settings::probe::window() {
            window.orderOut(None);
        }
        dressed(
            &wish("", 0, 0),
            |root| {
                let opaque = front(&root).is_some_and(|(_, window)| window.isOpaque());
                check("the window is opaque again", opaque, "");
                pictured(&root, "native-again", 0);
                finish(SCENARIO);
            },
            root,
        );
    });
}

/// The page's menus in the order they stand: look, appearance, theme, light theme, dark theme, file icons.
fn menus() -> Vec<Retained<NSPopUpButton>> {
    let mut found = Vec::new();
    if let Some(page) = ide_ui_settings::probe::page_view(ide_ui_settings::probe::LOOK_TAB) {
        super::settings_general::controls(&page, &mut found);
    }
    found
        .into_iter()
        .filter_map(|control| control.downcast::<NSPopUpButton>().ok())
        .collect()
}

/// What the menu at `index` offers.
pub(super) fn offered(index: usize) -> Vec<String> {
    let menu = menus().into_iter().nth(index);
    menu.map(|menu| menu.itemTitles().iter().map(|title| title.to_string()).collect())
        .unwrap_or_default()
}

/// Chooses `title` in the menu at `index` as a click on it does, and returns what is stored then.
pub(super) fn choose(index: usize, title: &str) -> Wish {
    let menu = menus().into_iter().nth(index);
    let offered = menu.as_ref().is_some_and(|menu| {
        menu.selectItemWithTitle(&ns(title));
        menu.titleOfSelectedItem()
            .is_some_and(|chosen| chosen.to_string() == title)
    });
    check(
        "the menu offers the entry",
        offered,
        format!("{title:?} in menu {index}"),
    );
    if let Some(menu) = menu {
        super::settings_general::act(&menu);
    }
    ide_ui_settings::wish(&Settings::load_user())
}

fn shown_theme() -> Option<String> {
    ide_ui_common::theme::current().map(|look| look.theme().name.clone())
}

/// Goes on once the app shows `theme`, which it takes up a turn after it is stored.
fn shows(theme: Option<&'static str>, what: &'static str, kept: bool, then: impl FnOnce() + 'static) {
    helpers::wait_until(
        move || shown_theme().as_deref() == theme,
        move |shown| {
            check(what, kept && shown, format!("stored {kept}, shows {:?}", shown_theme()));
            then();
        },
    );
}

fn chosen_in_menus(then: impl FnOnce() + 'static) {
    let light = choose(2, "Signal Light");
    let kept = light.choice.theme == "Signal Light";
    shows(
        Some("Signal Light"),
        "a theme chosen in the menu is stored and shows",
        kept,
        move || {
            let native = choose(0, splat_i18n::t("Nativ"));
            let kept = !native.choice.themed && native.choice.theme == "Signal Light";
            shows(
                None,
                "\u{201e}Nativ\u{201c} takes the theme off and keeps its name",
                kept,
                move || themed_again(then),
            );
        },
    );
}

fn themed_again(then: impl FnOnce() + 'static) {
    for (title, dark) in [("Dunkel", Some(true)), ("Hell", Some(false)), ("Automatisch", None)] {
        let stored = choose(1, splat_i18n::t(title));
        check(
            "the appearance chosen is stored",
            stored.dark == dark,
            format!("{title}: {stored:?}"),
        );
    }
    let themed = choose(0, splat_i18n::t("Theme"));
    shows(
        Some("Signal Light"),
        "\u{201e}Theme\u{201c} brings the theme back",
        themed.choice.themed,
        move || {
            typed();
            paired(then);
        },
    );
}

/// With the switch on, the system's appearance picks one of the two themes chosen for light and dark.
fn paired(then: impl FnOnce() + 'static) {
    let mut found = Vec::new();
    if let Some(page) = ide_ui_settings::probe::page_view(ide_ui_settings::probe::LOOK_TAB) {
        super::settings_general::controls(&page, &mut found);
    }
    let follow = found
        .iter()
        .find(|control| control.downcast_ref::<NSSwitch>().is_some());
    if let Some(follow) = follow {
        super::settings_general::set_on(follow, true);
        super::settings_general::act(follow);
    }
    choose(3, "Signal Light");
    let pair = choose(4, "Signal Dark").choice;
    let dark = MainThreadMarker::new().is_some_and(ide_ui_common::appearance::is_dark);
    shows(
        Some(if dark { "Signal Dark" } else { "Signal Light" }),
        "of the pair chosen, the theme for the system's appearance shows",
        pair.follow_system && pair.light == "Signal Light" && pair.dark == "Signal Dark",
        then,
    );
}

fn typed() {
    for (typed, stored) in [("25", 25), ("no number", 25)] {
        let page = ide_ui_settings::probe::page_view(ide_ui_settings::probe::LOOK_TAB);
        let field = page.and_then(|page| super::settings_general::control_for(&page, sel!(ideLookTyped:)));
        let Some(field) = field else {
            return check("the page shows the percentage", false, "");
        };
        field.setStringValue(&ns(typed));
        super::settings_general::act(&field);
        let frame = Settings::load_user().get(&ide_ui_settings::keys::TRANSPARENCY).frame;
        check(
            "a percentage typed is stored, and what is none is put back",
            frame == stored && field.stringValue().to_string() == stored.to_string(),
            format!("{typed:?} stored {frame}, shows {}", field.stringValue()),
        );
    }
}

fn slider() -> Option<Retained<NSSlider>> {
    let page = ide_ui_settings::probe::page_view(ide_ui_settings::probe::LOOK_TAB)?;
    super::settings_general::control_for(&page, sel!(ideLookSlid:))?
        .downcast::<NSSlider>()
        .ok()
}

fn over(root: &std::path::Path, name: &'static str, then: Step) {
    let root = root.to_path_buf();
    lay_behind(&root, &NSColor::whiteColor());
    settled(root, move |root| {
        pictured(&root, name, 1);
        lay_behind(&root, &NSColor::blackColor());
        settled(root, move |root| {
            pictured(&root, name, 2);
            then(root);
        });
    });
}

/// Lays a window of `colour` right behind the project's, for the desktop that shows through.
fn lay_behind(root: &std::path::Path, colour: &NSColor) {
    let (Some((_, front)), Some(mtm)) = (front(root), MainThreadMarker::new()) else {
        return;
    };
    let frame = objc2_foundation::NSInsetRect(front.frame(), -60.0, -60.0);
    // SAFETY: releasedWhenClosed is switched off right below, so Rust's reference stays the owner.
    let behind = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: Switching it off keeps AppKit from releasing the window behind Rust's back.
    unsafe { behind.setReleasedWhenClosed(false) };
    behind.setBackgroundColor(Some(colour));
    behind.setTitle(&ns(BEHIND));
    for old in front
        .childWindows()
        .iter()
        .flatten()
        .filter(|old| old.title().to_string() == BEHIND)
    {
        front.removeChildWindow(&old);
        old.orderOut(None);
    }
    // The project's window keeps it from here on.
    // SAFETY: The window was made just now and is no parent of the project's.
    unsafe { front.addChildWindow_ordered(&behind, NSWindowOrderingMode::Below) };
}

/// Pictures the project's window with what shows through it, `behind` telling apart what lies there: a capture of the
/// window alone would leave the desktop out.
fn pictured(root: &std::path::Path, name: &str, behind: usize) {
    let (Some((_, front)), Some(mtm)) = (front(root), MainThreadMarker::new()) else {
        return;
    };
    let name = format!("look-{name}{}", ["", "-white", "-black"][behind]);
    let Some(path) = super::picture_path(&name) else { return };
    // A region of the owner's own screen is none of this test's business.
    if std::env::var_os("IDE_SELFTEST_DISPLAY").is_none() {
        return super::snapshot(&front, &name);
    }
    front.displayIfNeeded();
    super::flush_to_screen();
    let top = NSScreen::screens(mtm)
        .firstObject()
        .map_or(0.0, |s| s.frame().size.height);
    let f = front.frame();
    let area = format!(
        "{},{},{},{}",
        f.origin.x,
        top - f.origin.y - f.size.height,
        f.size.width,
        f.size.height
    );
    check("the window is pictured", super::capture(&["-R", &area], &path), name);
}
