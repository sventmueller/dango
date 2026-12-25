//! The `extensions` scenario (docs/phase-37.md): the settings' page of extensions lists what a gallery of the test's own
//! offers, installs a package with a theme, file icons and snippets, dresses the app in it, shows what is installed,
//! says so when the gallery cannot be reached, asks for the rights of an extension in one dialog, and takes the app's own
//! look back once the package is removed, which it then takes from a folder.

use std::io::{self, Cursor};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ide_net::{Download, Net, Offline};
use ide_ui_extensions::Shop;
use ide_ui_settings::probe::{EXTENSIONS_TAB, LOOK_TAB, page_view, select_page};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSAlertFirstButtonReturn, NSControl, NSSegmentedControl, NSTableView, NSView};
use objc2_foundation::NSIndexSet;

use super::helpers::{self, alert_texts, answer_alert_saying, wait_until};
use super::settings_general::{act, control_for};
use super::{check, finish, give_up, snapshot};
use crate::window;

const SCENARIO: &str = "extensions";
const PROJECT: &str = "extensions-project";
const FILE: &str = "src/main.rs";

const GALLERY: &str = include_str!("extensions/gallery.json");
const MANIFEST: &str = include_str!("extensions/extension.toml");
const ICONS: &str = include_str!("extensions/icons.json");
const THEMES: &str = include_str!("look/signal.json");
const LICENSE: &str = "MIT License\n\nPermission is hereby granted, free of charge, to any person.\n";
const SNIPPETS: &str = r#"{"Loop": {"prefix": "for", "body": "for ${1:x} in $2 {}"}}"#;

/// Whether the test's gallery cannot be reached.
static UNPLUGGED: AtomicBool = AtomicBool::new(false);

/// The shop of a self-test: the store in the run's home, and the scenario's own gallery or none at all.
pub(crate) fn shop(environment: fn() -> Vec<(String, String)>) -> Option<Shop> {
    let scenario = std::env::var("IDE_SELFTEST").ok()?;
    let net: Arc<dyn Net> = if scenario == SCENARIO {
        Arc::new(Served)
    } else if super::extension_languages::uses_gallery(&scenario) {
        Arc::new(ide_net::Http::new("extensions"))
    } else {
        Arc::new(Offline)
    };
    Some(Shop::reached(net, environment))
}

struct Served;

impl Net for Served {
    fn get(&self, url: &str, _accept: &str) -> io::Result<Download> {
        if UNPLUGGED.load(Ordering::Relaxed) {
            return Err(io::Error::other("unplugged"));
        }
        let body = if url.ends_with("/signal/1.2.0/download") {
            package()
        } else if url.contains("/download") {
            return Err(io::Error::other(format!("{url}: no such package")));
        } else {
            GALLERY.as_bytes().to_vec()
        };
        Ok(Download {
            length: Some(body.len() as u64),
            body: Box::new(Cursor::new(body)),
        })
    }
}

/// The files of the package.
fn files() -> [(&'static str, String); 8] {
    let disc = |colour: &str| {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="8" cy="8" r="7" fill="{colour}"/></svg>"#
        )
    };
    [
        ("extension.toml", MANIFEST.to_owned()),
        ("themes/signal.json", THEMES.to_owned()),
        ("icon_themes/signal.json", ICONS.to_owned()),
        ("icons/rust.svg", disc("#ff3b30")),
        ("icons/file.svg", disc("#34c759")),
        ("icons/folder.svg", disc("#0a84ff")),
        ("snippets/rust.json", SNIPPETS.to_owned()),
        ("LICENSE", LICENSE.to_owned()),
    ]
}

/// The package as the gallery serves it, a tar archive.
fn package() -> Vec<u8> {
    let mut tar = Vec::new();
    for (name, text) in &files() {
        tar.extend(header(name, text.len()));
        tar.extend(text.as_bytes());
        tar.resize(tar.len().next_multiple_of(512), 0);
    }
    tar.resize(tar.len() + 1024, 0);
    tar
}

/// The head of a file in a tar archive, in the ustar format.
fn header(name: &str, size: usize) -> [u8; 512] {
    let mut head = [0; 512];
    let mut put = |at: usize, text: &str| head[at..at + text.len()].copy_from_slice(text.as_bytes());
    put(0, name);
    put(100, "0000644\0");
    put(108, "0000000\0");
    put(116, "0000000\0");
    put(124, &format!("{size:011o}\0"));
    put(136, "00000000000\0");
    put(148, "        ");
    put(156, "0");
    put(257, "ustar\x0000");
    let sum: u32 = head.iter().map(|&byte| u32::from(byte)).sum();
    head[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    head
}

pub(crate) fn run() {
    let files = [(FILE, "fn main() {}\n"), ("notes.txt", "Notes\n")];
    helpers::open_project(SCENARIO, PROJECT, &files, |controller| {
        controller.tabs().open_file(&root().join(FILE));
        let Some(mtm) = MainThreadMarker::new() else { return };
        ide_ui_settings::show(window::app().settings(), mtm);
        select_page(EXTENSIONS_TAB);
        wait_until(
            || rows() == 3,
            |listed| {
                check(
                    "the page lists what the gallery offers",
                    listed,
                    format!("{:?}", texts()),
                );
                // Looking for the button makes the lines the words stand in.
                let blocked = button("Far Ahead").is_none() && says(splat_i18n::t("Braucht neuere App"));
                check("an extension for a later app cannot be installed", blocked, "");
                picture("extensions-gallery");
                install();
            },
        );
    });
}

fn root() -> PathBuf {
    helpers::root(PROJECT)
}

fn page() -> Option<Retained<NSView>> {
    page_view(EXTENSIONS_TAB)
}

fn texts() -> Vec<String> {
    page().map(|page| texts_of(&page)).unwrap_or_default()
}

fn texts_of(view: &NSView) -> Vec<String> {
    let mut texts = Vec::new();
    helpers::texts_in(view, &mut texts);
    texts
}

fn says(words: &str) -> bool {
    texts().iter().any(|text| text.contains(words))
}

fn table() -> Option<Retained<NSTableView>> {
    let page = page()?;
    table_in(&page)
}

fn table_in(view: &NSView) -> Option<Retained<NSTableView>> {
    view.subviews().iter().find_map(|view| {
        let table = view.downcast_ref::<NSTableView>().map(objc2::Message::retain);
        table.or_else(|| table_in(&view))
    })
}

fn rows() -> isize {
    table().map_or(0, |table| table.numberOfRows())
}

/// The button of the line titled `title`.
fn button(title: &str) -> Option<Retained<NSControl>> {
    let table = table()?;
    (0..table.numberOfRows()).find_map(|row| {
        let line = table.viewAtColumn_row_makeIfNecessary(0, row, true)?;
        if texts_of(&line).iter().any(|text| text == title) {
            control_for(&line, sel!(ideExtensionsAct:))
        } else {
            None
        }
    })
}

fn button_says(title: &str, words: &'static str) -> bool {
    button(title)
        .and_then(|button| button.downcast::<objc2_app_kit::NSButton>().ok())
        .is_some_and(|button| button.title().to_string() == splat_i18n::t(words))
}

fn press(title: &str) {
    if let Some(button) = button(title) {
        act(&button);
    }
}

fn picture(name: &str) {
    if let Some(window) = ide_ui_settings::probe::window() {
        snapshot(&window, name);
    }
}

fn install() {
    press("Signal");
    wait_until(
        || button_says("Signal", "Verwenden"),
        |installed| {
            check("a press installs the package", installed, format!("{:?}", texts()));
            let stock = window::app().extensions().stock();
            check(
                "its theme, file icons and snippets are there",
                stock.themes.len() == 2 && stock.icon_sets().count() == 1 && stock.snippets.len() == 1,
                format!("{} themes, {} snippet files", stock.themes.len(), stock.snippets.len()),
            );
            let (themes, icons) = (super::look::offered(2), super::look::offered(5));
            check(
                "the look offers its themes and icons at once, with none in use",
                theme().is_none()
                    && themes == [splat_i18n::t("Nativ"), "Signal Dark", "Signal Light"]
                    && icons.iter().any(|set| set == "Signal Icons"),
                format!("{themes:?}, {icons:?}"),
            );
            select_page(LOOK_TAB);
            picture("extensions-look-offers");
            select_page(EXTENSIONS_TAB);
            if let Some(table) = table() {
                table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(0), false);
            }
            check(
                "the chosen line tells of its licence",
                says("MIT"),
                format!("{:?}", texts()),
            );
            picture("extensions-installed");
            press("Signal");
            wait_until(in_use, in_use_seen);
        },
    );
}

fn theme() -> Option<String> {
    ide_ui_common::theme::current().map(|look| look.theme().name.clone())
}

fn in_use() -> bool {
    theme().is_some_and(|name| name.starts_with("Signal")) && ide_ui_icons::has_pack()
}

fn in_use_seen(used: bool) {
    check(
        "\u{201e}Verwenden\u{201c} dresses the app and opens the look",
        used && ide_ui_settings::probe::selected_page() == Some(LOOK_TAB),
        format!("{:?}, page {:?}", theme(), ide_ui_settings::probe::selected_page()),
    );
    helpers::when_drawn(root(), |root| {
        picture("extensions-look");
        // The icons come from the decoder's service one after another.
        wait_until(
            || {
                [FILE, "notes.txt"]
                    .iter()
                    .all(|file| ide_ui_icons::has_picture(&helpers::root(PROJECT).join(file)))
            },
            move |there| {
                check("the package's file icons arrive", there, "");
                helpers::when_drawn(root, |root| {
                    if let Some(window) = window::for_project(&root).and_then(|controller| controller.window()) {
                        snapshot(&window, "extensions-icons");
                    }
                    icons_chosen();
                });
            },
        );
    });
}

/// The menu of the file icons takes the package's off and puts them back.
fn icons_chosen() {
    let own = super::look::choose(5, splat_i18n::t("Standard"));
    wait_until(
        || !ide_ui_icons::has_pack(),
        move |off| {
            check(
                "\u{201e}Standard\u{201c} shows the app's own icons",
                off && own.choice.icons.is_empty(),
                format!("{own:?}"),
            );
            let theirs = super::look::choose(5, "Signal Icons");
            wait_until(ide_ui_icons::has_pack, move |on| {
                check(
                    "the package's icons chosen in the menu are back",
                    on && theirs.choice.icons == "Signal Icons",
                    format!("{theirs:?}"),
                );
                unplugged();
            });
        },
    );
}

/// The gallery is gone: the list kept from before stays, and the page says so.
fn unplugged() {
    UNPLUGGED.store(true, Ordering::Relaxed);
    select_page(EXTENSIONS_TAB);
    turn(1);
    wait_until(
        || rows() == 1,
        |only| {
            check(
                "what is installed has a list of its own",
                only,
                format!("{:?}", texts()),
            );
            picture("extensions-own");
            turn(0);
            wait_until(
                || says("zuletzt geladene"),
                |said| {
                    check(
                        "without a network the last list stays and says so",
                        said && rows() == 3,
                        format!("{:?}", texts()),
                    );
                    ask();
                },
            );
        },
    );
}

/// The question for an extension's rights, which grows while it is open and goes once nothing waits any more.
fn ask() {
    let question = splat_i18n::tf("Darf die Erweiterung „{}“ das?", &["Signal"]);
    ide_ui_lsp::probe::ask_rights("signal", &["one.example"], false);
    helpers::look_at_alert(Some(question), |_| {
        ide_ui_lsp::probe::ask_rights("signal", &["one.example", "two.example"], true);
        wait_until(
            || alert_says("two.example"),
            |grown| {
                check(
                    "one dialog lists all an extension waits for",
                    grown && alert_says("one.example"),
                    format!("{:?}", alert_texts()),
                );
                if let Some(alert) = ide_ui_settings::probe::window().and_then(|window| window.attachedSheet()) {
                    snapshot(&alert, "extensions-rights");
                }
                ide_ui_lsp::probe::ask_rights("signal", &[], false);
                wait_until(
                    || !alert_says("example"),
                    |closed| {
                        check("the dialog closes once nothing waits any more", closed, "");
                        remove();
                    },
                );
            },
        );
    });
}

fn alert_says(words: &str) -> bool {
    alert_texts().iter().any(|text| text.contains(words))
}

fn turn(segment: isize) {
    let control = page().and_then(|page| control_for(&page, sel!(ideExtensionsTab:)));
    if let Some(tabs) = control.and_then(|control| control.downcast::<NSSegmentedControl>().ok()) {
        tabs.setSelectedSegment(segment);
        act(&tabs);
    }
}

fn press_below(action: Sel) -> bool {
    let control = page().and_then(|page| control_for(&page, action));
    control.as_ref().inspect(|control| act(control)).is_some()
}

fn remove() {
    turn(1);
    wait_until(
        || rows() == 1,
        |_| {
            if let Some(table) = table() {
                table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(0), false);
            }
            let asked = answer_alert_saying(splat_i18n::tf("„{}“ entfernen?", &["Signal"]), NSAlertFirstButtonReturn);
            if !press_below(sel!(ideExtensionsRemove:)) {
                return give_up(SCENARIO, "the page offers to remove the package");
            }
            wait_until(
                move || asked.get() && rows() == 0 && !in_use(),
                |gone| {
                    check(
                        "removing it asks first and gives the app its own look back",
                        gone && theme().is_none() && !ide_ui_icons::has_pack(),
                        format!("{:?}, {} rows", theme(), rows()),
                    );
                    from_folder();
                },
            );
        },
    );
}

fn from_folder() {
    let folder = root().join("package");
    for (name, text) in files() {
        let file = folder.join(name);
        let written = file.parent().map_or(Ok(()), std::fs::create_dir_all);
        if let Err(error) = written.and_then(|()| std::fs::write(&file, text)) {
            return super::give_up_saying(SCENARIO, "the package's folder is written", error.to_string());
        }
    }
    ide_ui_extensions::probe::install_from_folder(window::app().extensions(), folder);
    wait_until(
        || rows() == 1 && button_says("Signal", "Verwenden"),
        |installed| {
            check("a package installs from a folder", installed, format!("{:?}", texts()));
            finish(SCENARIO);
        },
    );
}
