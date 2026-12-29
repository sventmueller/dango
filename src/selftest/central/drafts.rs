//! The tab of a draft in the `central` scenario: an entry of the conversation opens it, the user's changes are kept, it
//! is sent as it shows, and a send that failed or whose end nobody knows says so. Nothing leaves the app: the server's
//! stand-in takes it.

use std::cell::RefCell;
use std::rc::Rc;

use ide_central::wire::{ProjectRef, Said, SettingsPage};
use ide_ui_central::DraftCommand;
use ide_ui_central::probe as page;
use ide_ui_common::workspace_host::TabKind;
use objc2::rc::Retained;
use objc2_app_kit::{NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSView};
use objc2_foundation::NSSize;
use splat_i18n::t;

use super::super::helpers::wait_until;
use super::super::{check, give_up, snapshot};
use super::served::{REFUSES, SUBJECT, Served};
use super::talk::{Stage, says};
use super::{SCENARIO, id_of, served};
use crate::window::{app, workspaces};

const CHANGED: &str = "Hallo Anna,\n\ndas Angebot folgt morgen.";
const WHILE_AWAY: &str = "Hallo Anna,\n\ndas Angebot folgt am Freitag.";
const WHILE_ASKED: &str = "Hallo Anna,\n\ndas Angebot folgt am Montag.";

pub(super) type Kept = Rc<RefCell<Served>>;

/// What stands in the tab in front of the central workspace.
pub(super) fn front(at: &Stage) -> Option<Retained<NSView>> {
    crate::probe::view_in_front(&at.central)
}

pub(super) fn front_says(central: &super::Window, words: &str) -> bool {
    crate::probe::view_in_front(central).is_some_and(|view| page::words(&view).contains(words))
}

pub(super) fn has_button(at: &Stage, title: &str) -> bool {
    front(at).is_some_and(|view| page::button(&view, title).is_some())
}

/// A picture of the window in the dark.
pub(super) fn dark_picture(at: &Stage, name: &str) {
    if let Some(window) = at.window() {
        // SAFETY: The appearance's name is a constant AppKit defines for the life of the process.
        let dark = unsafe { NSAppearanceNameDarkAqua };
        window.setAppearance(NSAppearance::appearanceNamed(dark).as_deref());
        snapshot(&window, name);
        window.setAppearance(None);
    }
}

/// A picture of the window as narrow as it gets, and the first text in it that loses words without an ellipsis.
pub(super) fn narrow_picture(at: &Stage, name: &str) -> Option<String> {
    let window = at.window()?;
    let wide = window.frame();
    let least = window.contentMinSize();
    window.setContentSize(NSSize::new(least.width.max(760.0), least.height.max(560.0)));
    window.layoutIfNeeded();
    let cut = front(at).and_then(|view| page::cut_silently(&view));
    snapshot(&window, name);
    window.setFrame_display(wide, true);
    cut
}

pub(super) fn run(at: Stage) {
    let project = ProjectRef {
        workspace: id_of(&at.of.b).unwrap_or_default(),
        name: "central-b".into(),
        path: "~/central-b".into(),
    };
    let served = Served::new(&project);
    let answers = Served::answers(&served, project);
    crate::probe::stand_in_server(&app(), Some(answers));
    let entries = vec![
        Said::Drafted {
            draft: served::DRAFT.into(),
            title: SUBJECT.into(),
        },
        Said::Barred {
            text: "Der Kalender ist für die Zentrale nicht freigegeben.".into(),
            page: SettingsPage::MacSources,
        },
        Said::Barred {
            text: "„GitLab“ ist für die Zentrale ausgeschaltet.".into(),
            page: SettingsPage::Connectors,
        },
    ];
    crate::probe::stand_in_entries(&app(), entries);
    check(
        "an entry that could not be read leads to its page of the settings",
        says(&at.hub, t("Quellen des Macs einstellen …")) && says(&at.hub, t("Dienste einstellen …")),
        format!("{:?}", page::said(&at.hub)),
    );
    at.picture("central-talk-links");
    let pressed = page::press_button(&at.hub, t("Entwurf öffnen"));
    let probe = at.central.clone();
    wait_until(
        move || {
            crate::probe::kind_in_front(&probe) == Some(TabKind::Draft) && front_says(&probe, "Angebot 2027-01.pdf")
        },
        move |opened| {
            check(
                "the entry of a draft opens its tab, which says that a model wrote it",
                pressed && opened && front_says(&at.central, t("Von KI geschrieben")),
                front(&at).map(|view| page::words(&view)).unwrap_or_default(),
            );
            at.picture("central-draft");
            dark_picture(&at, "central-draft-dark");
            let _ = narrow_picture(&at, "central-draft-narrow");
            if opened {
                change(at, served)
            } else {
                give_up(SCENARIO, "the draft shows")
            }
        },
    );
}

fn change(at: Stage, served: Kept) {
    if let Some(view) = front(&at) {
        page::write_draft(&view, CHANGED);
    }
    check(
        "a draft the user changes is no longer the model's",
        !front_says(&at.central, t("Von KI geschrieben")),
        "",
    );
    let can = workspaces::draft_can(&at.central, DraftCommand::Send);
    workspaces::do_with_draft(&at.central, DraftCommand::Send);
    let probe = at.central.clone();
    wait_until(
        move || front_says(&probe, REFUSES),
        move |told| {
            let sent = served.borrow().sent.clone();
            check(
                "the command sends just what shows, once the server has it",
                can && sent == [(2, CHANGED.to_owned())],
                format!("{sent:?}"),
            );
            check(
                "a draft that was not sent says why and can be sent again",
                told && has_button(&at, t("Senden")),
                "",
            );
            at.picture("central-draft-failed");
            comes_back(at, served);
        },
    );
}

fn comes_back(at: Stage, served: Kept) {
    crate::probe::stand_in_no_server(&app());
    served.borrow_mut().change_elsewhere(WHILE_AWAY);
    crate::probe::real_overview(&app());
    let probe = at.central.clone();
    wait_until(
        move || front_says(&probe, WHILE_AWAY),
        move |read| {
            check(
                "a draft changed while the server was away shows so once it is back",
                read,
                "",
            );
            outruns_the_question(at, served);
        },
    );
}

fn outruns_the_question(at: Stage, served: Kept) {
    workspaces::do_with_draft(&at.central, DraftCommand::Discard);
    served.borrow_mut().change_elsewhere(WHILE_ASKED);
    ide_ui_central::drafts_changed();
    let probe = at.central.clone();
    wait_until(
        move || front_says(&probe, WHILE_ASKED),
        move |_| {
            let sheet = at.window().and_then(|window| window.attachedSheet());
            let content = sheet.and_then(|sheet| sheet.contentView());
            let agreed = content.is_some_and(|content| page::press_button(&content, t("Verwerfen")));
            let asked = Rc::clone(&served);
            wait_until(
                move || asked.borrow().stale == 1,
                move |refused| {
                    check(
                        "agreeing to discard a draft leaves the one that was changed since the question",
                        agreed && refused && served.borrow().draft.is_some(),
                        format!("agreed {agreed}"),
                    );
                    unclear(at, served);
                },
            );
        },
    );
}

fn unclear(at: Stage, served: Kept) {
    workspaces::do_with_draft(&at.central, DraftCommand::Send);
    check(
        "nobody changes a draft until it is known what came of sending it",
        !workspaces::draft_can(&at.central, DraftCommand::Attach),
        "",
    );
    let probe = at.central.clone();
    wait_until(
        move || !workspaces::draft_can(&probe, DraftCommand::Send) && front_says(&probe, t("Text kopieren")),
        move |came| {
            workspaces::do_with_draft(&at.central, DraftCommand::Send);
            check(
                "a draft that may have arrived offers no second send",
                came && !has_button(&at, t("Senden")) && served.borrow().sent.len() == 2,
                front(&at).map(|view| page::words(&view)).unwrap_or_default(),
            );
            at.picture("central-draft-unclear");
            if let Some(view) = front(&at) {
                page::discard_draft(&view);
            }
            let probe = at.central.clone();
            wait_until(
                move || crate::probe::kind_in_front(&probe) != Some(TabKind::Draft),
                move |closed| {
                    check(
                        "a draft thrown away closes its tab",
                        closed && served.borrow().draft.is_none(),
                        "",
                    );
                    super::plans::run(at, served);
                },
            );
        },
    );
}
