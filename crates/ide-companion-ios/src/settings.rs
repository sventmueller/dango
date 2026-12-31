//! The app's settings in the look of the iPhone's own: one group per subject, each row with its symbol on a coloured
//! tile, and what a group is for below it.

use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSArray, NSBundle, NSString, NSURL};
use objc2_ui_kit::{UIActivityViewController, UIColor, UIListContentConfiguration, UIViewController};
use splat_i18n::t;

use crate::appearance::{ns, tile};
use crate::hub_model::Standing;
use crate::list::{ListController, Row, Screen, Section};

/// The list of workspaces the settings were opened from, as far as they show what it knows.
pub(crate) trait AccountSource {
    /// The accounts each Mac offers, by the Mac's name.
    fn offered_accounts(&self) -> Vec<(String, ide_companion::Accounts)>;
    fn demo(&self) -> bool;
}

struct SettingsScreen(Rc<dyn AccountSource>);

impl Screen for SettingsScreen {
    fn load(&self, list: &ListController) {
        list.show(sections(list.mtm(), &self.0));
    }
}

/// The settings, to push onto a navigation controller.
pub(crate) fn controller(mtm: MainThreadMarker, source: Rc<dyn AccountSource>) -> Retained<UIViewController> {
    Retained::into_super(Retained::into_super(ListController::new(
        mtm,
        t("Einstellungen"),
        SettingsScreen(source),
    )))
}

/// The look of a row titled `title` with `symbol` on a tile of `colour` and, with `value`, that value at its end.
fn look(
    mtm: MainThreadMarker,
    symbol: &str,
    colour: Retained<UIColor>,
    title: &str,
    value: Option<&str>,
) -> Retained<UIListContentConfiguration> {
    let content = match value {
        Some(_) => UIListContentConfiguration::valueCellConfiguration(mtm),
        None => UIListContentConfiguration::cellConfiguration(mtm),
    };
    content.setText(Some(&ns(title)));
    if let Some(value) = value {
        content.setSecondaryText(Some(&ns(value)));
    }
    content.setImage(tile(symbol, colour).as_deref());
    content
}

fn open_servers(list: &ListController) {
    crate::direct::screen::open(list, crate::hub_link::forget);
}

fn sections(mtm: MainThreadMarker, source: &Rc<dyn AccountSource>) -> Vec<Section> {
    let source = Rc::clone(source);
    let accounts = Row::opening(
        look(
            mtm,
            "person.2.fill",
            UIColor::systemBlueColor(),
            t("Agentenkonten"),
            None,
        ),
        move |list| {
            let offered = source.offered_accounts();
            Some(crate::accounts::controller(list.mtm(), &offered, source.demo()))
        },
    );
    // The servers are kept in a sheet over this screen, so the row opens no screen of its own.
    let servers = Row {
        tap: Some(Rc::new(open_servers)),
        ..Row::plain(look(
            mtm,
            "network",
            UIColor::systemGreenColor(),
            t("Server direkt"),
            None,
        ))
    };
    let stored = crate::voice::key_stored();
    let key = Row::opening(
        look(
            mtm,
            "waveform",
            UIColor::systemIndigoColor(),
            t("OpenAI-Schlüssel"),
            Some(if stored {
                t("Gespeichert")
            } else {
                t("Nicht gespeichert")
            }),
        ),
        |list| {
            let changed = list.hold(|list| list.reload(false));
            Some(crate::voice::key_form(list.mtm(), changed))
        },
    );
    let log = Row {
        tap: Some(Rc::new(share_log)),
        ..Row::plain(look(
            mtm,
            "doc.text.magnifyingglass",
            UIColor::systemGrayColor(),
            t("Diagnoseprotokoll teilen"),
            None,
        ))
    };
    let version = Row::plain(look(
        mtm,
        "info",
        UIColor::systemGrayColor(),
        t("Version"),
        Some(&version()),
    ));
    vec![
        central(mtm),
        Section {
            footer: Some(
                t("Wähle, mit welchem Claude- oder Codex-Konto neue Sitzungen auf deinen Macs laufen, und sieh, wie viel jedes Abo verbraucht hat.")
                    .to_owned(),
            ),
            rows: vec![accounts],
            ..Section::default()
        },
        Section {
            footer: Some(
                t("Über Tailscale oder einen Tunnel erreicht das iPhone einen Server ohne den Umweg über iCloud.")
                    .to_owned(),
            ),
            rows: vec![servers],
            ..Section::default()
        },
        Section {
            footer: Some(
                t("Mit einem OpenAI-Schlüssel steuerst du die App per Sprache: das Mikrofon in der Liste spricht mit \
                   allen Arbeitsbereichen, das Mikrofon im Eingabefeld diktiert deine Nachricht.")
                .to_owned(),
            ),
            rows: std::iter::once(key).chain(reads_private(mtm)).collect(),
            ..Section::default()
        },
        Section {
            footer: Some(
                t("Das Protokoll nennt für jeden Befehl, wann er gesendet, angenommen oder zurückgehalten wurde, ohne seinen Inhalt.")
                    .to_owned(),
            ),
            rows: vec![log],
            ..Section::default()
        },
        Section {
            rows: vec![version],
            ..Section::default()
        },
    ]
}

/// Whether the central agent's private content is read aloud, changed by a tap.
fn reads_private(mtm: MainThreadMarker) -> Option<Row> {
    let value = if crate::voice::reads_private() {
        t("Ein")
    } else {
        t("Aus")
    };
    ide_central::speech::IS_ON.then(|| Row {
        tap: Some(Rc::new(|list: &ListController| {
            crate::voice::set_reads_private(!crate::voice::reads_private());
            list.reload(false);
        })),
        ..Row::plain(look(
            mtm,
            "speaker.wave.2.fill",
            UIColor::systemIndigoColor(),
            t("Persönliches vorlesen"),
            Some(value),
        ))
    })
}

/// Whether the app shows the central workspace, and what is missing where it does not.
fn central(mtm: MainThreadMarker) -> Section {
    let standing = crate::hub_link::with_hub(mtm, |hub| hub.standing().words());
    let (value, line) = standing.unwrap_or_else(|| Standing::default().words());
    let (title, _) = crate::hub::tab();
    let content = look(mtm, "tray.fill", UIColor::systemOrangeColor(), title, Some(value));
    let shown = crate::hub_link::with_hub(mtm, |hub| hub.held().is_some()) == Some(true);
    let row = if shown {
        Row::opening(content, |list| crate::hub::settings_page(list.mtm()))
    } else {
        Row::plain(content)
    };
    Section {
        footer: Some(line),
        rows: vec![row],
        ..Section::default()
    }
}

/// Opens the share sheet with the diagnostic log, or says there is none yet.
fn share_log(list: &ListController) {
    let mtm = list.mtm();
    let Some(path) = crate::diag::path().filter(|path| path.exists()) else {
        crate::ui_helpers::alert(list, t("Diagnoseprotokoll teilen"), t("Noch kein Eintrag."));
        return;
    };
    let url = NSURL::fileURLWithPath(&ns(&path.to_string_lossy()));
    let item: &AnyObject = &url;
    let items = NSArray::from_slice(&[item]);
    // SAFETY: the items are a file URL, which the share sheet takes.
    let sheet = unsafe {
        UIActivityViewController::initWithActivityItems_applicationActivities(
            UIActivityViewController::alloc(mtm),
            &items,
            None,
        )
    };
    if let Some(popover) = sheet.popoverPresentationController() {
        popover.setSourceView(list.view().as_deref());
    }
    list.presentViewController_animated_completion(&sheet, true, None);
}

/// The app's version with its build, as the iPhone's settings show an app's.
fn version() -> String {
    let bundle = NSBundle::mainBundle();
    let read = |key: &str| {
        bundle
            .objectForInfoDictionaryKey(&ns(key))
            .and_then(|value| value.downcast::<NSString>().ok())
            .map(|value| value.to_string())
            .unwrap_or_default()
    };
    let (version, build) = (read("CFBundleShortVersionString"), read("CFBundleVersion"));
    if build.is_empty() || build == version {
        version
    } else {
        format!("{version} ({build})")
    }
}
