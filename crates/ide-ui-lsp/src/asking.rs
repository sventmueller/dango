//! The dialog in which an extension asks for rights (E551): one sheet per extension, which follows what waits.

use std::time::Duration;

use ide_extension_host::{Decision, Request, Right};
use ide_extensions::ExtensionId;
use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::build::wrapping;
use ide_ui_common::style;
use ide_ui_common::ui_size::{self, scaled};
use ide_ui_common::util::{main_after, ns};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::{NSAlert, NSAlertSecondButtonReturn, NSApplication, NSModalResponse, NSTextField, NSWindow};
use objc2_foundation::NSSize;
use splat_i18n::{t, tf};

use crate::consent::{Step, list};
use crate::held::packaged::Dialog;
use crate::servers::views_of;
use crate::state::State as LspState;
use crate::{engine, packaged};

const WIDTH: f64 = 320.0;

/// How long nothing can be allowed after the list grew, so that a click meant for what stood there before does not
/// allow more.
const READING: Duration = Duration::from_millis(800);

/// `request` names all its extension waits for now: its dialog opens, changes or closes.
pub(crate) fn asked(state: &LspState, request: Request) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let extension = request.extension.clone();
    let step = state.packaged.questions.borrow_mut().take(request);
    match step {
        Step::Nothing => {}
        Step::Open(rights) => open(state, &extension, &rights, mtm),
        Step::Change(rights, grew) => change(state, &extension, &rights, grew),
        Step::Close => {
            if let Some(dialog) = take(state, |dialog| dialog.extension == extension) {
                close(&dialog.alert);
            }
        }
    }
}

fn open(state: &LspState, extension: &ExtensionId, rights: &[Right], mtm: MainThreadMarker) {
    let Some(window) = window_for(state, extension, mtm) else {
        return answer(state, extension, None);
    };
    let name = state.packaged.catalog.borrow().name_of(extension);
    let list = wrapping(mtm, "");
    ui_size::set_font(&list, &style::body());
    list.setSelectable(true);
    list.setPreferredMaxLayoutWidth(scaled(WIDTH));
    write(&list, rights);
    let alert = Alert::new(mtm, &tf("Darf die Erweiterung „{}“ das?", &[&name]))
        .informative(t(
            "Programme, die sie lädt oder startet, laufen mit deinen Rechten und können deine Dateien lesen und ändern. Die App hat sie nicht geprüft. Die Antwort gilt für diese Erweiterung auf diesem Mac.",
        ))
        .accessory(&list)
        .button(t("Erlauben"), Role::Plain)
        .button(t("Ablehnen"), Role::Plain)
        .button(t("Nicht jetzt"), Role::CancelOnEscape);
    let number = crate::servers::next_id(state);
    state.packaged.dialogs.borrow_mut().push(Dialog {
        number,
        extension: extension.clone(),
        alert: alert.ns().retain(),
        list,
    });
    let way = state.way();
    alert.sheet(&window, move |response| {
        way.with(|state| {
            // One that closed because nothing waits any more has no answer.
            if let Some(dialog) = take(state, |dialog| dialog.number == number) {
                answer(state, &dialog.extension, decision(response));
            }
        });
    });
}

fn decision(response: NSModalResponse) -> Option<Decision> {
    if first(response) {
        Some(Decision::Allowed)
    } else {
        (response == NSAlertSecondButtonReturn).then_some(Decision::Refused)
    }
}

/// The user decided on all rights the dialog of `extension` listed, or closed it without.
fn answer(state: &LspState, extension: &ExtensionId, decision: Option<Decision>) {
    let rights = state.packaged.questions.borrow_mut().answer(extension);
    let (way, extension) = (state.way(), extension.clone());
    engine::tell(&state.packaged.engine, move |at_work, extensions| {
        let Some(decision) = decision else {
            at_work.unanswered().insert(extension.clone());
            return extensions.dismiss(&extension);
        };
        let answers: Vec<(Right, Decision)> = rights.into_iter().map(|right| (right, decision)).collect();
        if let Err(error) = extensions.decide(&extension, &answers) {
            ide_core::diag::report("keeping the rights of an extension", error);
        }
        engine::tell_rights(&way, extensions, &extension);
    });
}

fn change(state: &LspState, extension: &ExtensionId, rights: &[Right], grew: bool) {
    let dialogs = state.packaged.dialogs.borrow();
    let Some(dialog) = dialogs.iter().find(|dialog| dialog.extension == *extension) else {
        return;
    };
    write(&dialog.list, rights);
    dialog.alert.layout();
    if grew {
        let (way, number) = (state.way(), dialog.number);
        allow(&dialog.alert, false);
        main_after(READING, move || {
            way.with(|state| {
                let dialogs = state.packaged.dialogs.borrow();
                if let Some(dialog) = dialogs.iter().find(|dialog| dialog.number == number) {
                    allow(&dialog.alert, true);
                }
            });
        });
    }
}

fn allow(alert: &NSAlert, on: bool) {
    if let Some(button) = alert.buttons().firstObject() {
        button.setEnabled(on);
    }
}

fn write(field: &NSTextField, rights: &[Right]) {
    field.setStringValue(&ns(&list(rights)));
    field.setFrameSize(NSSize::new(scaled(WIDTH), field.fittingSize().height));
}

fn take(state: &LspState, which: impl Fn(&Dialog) -> bool) -> Option<Dialog> {
    let mut dialogs = state.packaged.dialogs.borrow_mut();
    let at = dialogs.iter().position(which)?;
    Some(dialogs.remove(at))
}

fn close(alert: &NSAlert) {
    let window = alert.window();
    if let Some(parent) = window.sheetParent() {
        parent.endSheet(&window);
    }
}

/// The tab in front of the window whose editor waits for `extension`, else the window in front. A sheet on a tab behind
/// others would bring that tab to the front while the user types in another.
fn window_for(state: &LspState, extension: &ExtensionId, mtm: MainThreadMarker) -> Option<Retained<NSWindow>> {
    let workspaces = state.lsp_workspaces.workspaces.borrow().clone();
    let waiting = workspaces.iter().find_map(|workspace| {
        let slots = workspace.slots.borrow();
        slots
            .iter()
            .filter(|slot| packaged::is_from(&slot.language, extension.as_str()))
            .find_map(|slot| views_of(&workspace.root, slot.id).iter().find_map(|view| view.window()))
    });
    let shown = waiting.map(|window| {
        let front = window.tabGroup().and_then(|group| group.selectedWindow());
        front.unwrap_or(window)
    });
    shown.or_else(|| {
        let app = NSApplication::sharedApplication(mtm);
        // While another app is in front, this one has neither a key nor a main window.
        let front = app
            .keyWindow()
            .or_else(|| app.mainWindow())
            .or_else(|| app.orderedWindows().iter().find(|window| window.canBecomeMainWindow()))?;
        Some(front.sheetParent().unwrap_or(front))
    })
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::ask_rights;
