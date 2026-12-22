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
use crate::list::{ListController, Row, Screen, Section};
use crate::workspaces::WorkspacesController;

struct SettingsScreen;

impl Screen for SettingsScreen {
    fn load(&self, list: &ListController) {
        list.show(sections(list.mtm()));
    }
}

/// The settings, to push onto a navigation controller.
pub(crate) fn controller(mtm: MainThreadMarker) -> Retained<UIViewController> {
    Retained::into_super(Retained::into_super(ListController::new(
        mtm,
        t("Einstellungen"),
        SettingsScreen,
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

fn sections(mtm: MainThreadMarker) -> Vec<Section> {
    let accounts = Row::opening(
        look(
            mtm,
            "person.2.fill",
            UIColor::systemBlueColor(),
            t("Agentenkonten"),
            None,
        ),
        |list| {
            let root = list.navigationController()?.viewControllers().firstObject()?;
            let workspaces = root.downcast_ref::<WorkspacesController>();
            let offered = workspaces.map(|w| w.offered_accounts()).unwrap_or_default();
            let demo = workspaces.is_some_and(|w| w.demo());
            Some(crate::accounts::controller(list.mtm(), &offered, demo))
        },
    );
    // The servers are kept in a sheet over this screen, so the row opens no screen of its own.
    let servers = Row {
        tap: Some(Rc::new(|list: &ListController| crate::direct::screen::open(list))),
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
            rows: vec![key],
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

/// Opens the share sheet with the diagnostic log (E422), or says there is none yet.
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
