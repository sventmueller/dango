//! The question whether an iPhone nobody on this Mac knows yet may reach the user's servers, asked once per iPhone.

use ide_ui_common::alert::{self, Alert, Role};
use ide_ui_common::util::{ns, set_action};
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSAccessibility, NSAlert, NSButton, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use super::phones::Asked;
use crate::context::AppContext;

/// Asks about `asked` as a sheet on the front window, one question at a time; without a window that is free the next
/// look asks again.
pub(super) fn ask(cx: &AppContext, asked: Asked) {
    if std::env::var_os(ide_server::HOME_VAR).is_some() || cx.iphones().asking.get() {
        return;
    }
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let front = crate::window::frontmost_in(cx, mtm).and_then(|front| front.window());
    let Some(window) = front.filter(|window| window.attachedSheet().is_none()) else {
        return;
    };
    cx.iphones().asking.set(true);
    let back = cx.back();
    show(mtm, &window, &asked.clone(), move |allowed| {
        back.with(|cx| {
            cx.iphones().asking.set(false);
            super::change(cx, |phones| phones.answer(&asked, allowed, super::seconds()));
            super::look(cx);
        });
    });
}

/// Shows the question about `asked` on `window`; `answered` gets whether the user lets it in, which takes a click.
pub(super) fn show(mtm: MainThreadMarker, window: &NSWindow, asked: &Asked, answered: impl FnOnce(bool) + 'static) {
    let mark = ide_companion::key_mark(&asked.public);
    let question = Alert::new(mtm, &tf("Darf sich „{}“ mit deinen Servern verbinden?", &[&asked.name]))
        .informative(&tf(
            "Dieses iPhone ist neu und verwendet dein iCloud-Konto. Es könnte deine Arbeitsbereiche und Terminals öffnen und Befehle ausführen. Erlaube es nur, wenn das iPhone dir gehört und unter „Server direkt“ denselben Code zeigt: {}",
            &[&mark],
        ))
        .button(t("Erlauben"), Role::Plain)
        .button(t("Nicht erlauben"), Role::CancelOnReturn);
    refuse_on_escape(mtm, question.ns());
    question.sheet(window, move |response| answered(alert::first(response)));
}

/// Has Escape click the last button of `alert` as well, which has Return already: a button answers one key only, and
/// AppKit gives Escape to none but one called Cancel.
fn refuse_on_escape(mtm: MainThreadMarker, alert: &NSAlert) {
    let (Some(refuse), Some(content)) = (alert.buttons().lastObject(), alert.window().contentView()) else {
        return;
    };
    let nowhere = NSRect::new(NSPoint::ZERO, NSSize::ZERO);
    let escape = NSButton::initWithFrame(NSButton::alloc(mtm), nowhere);
    escape.setKeyEquivalent(&ns("\u{1b}"));
    escape.setRefusesFirstResponder(true);
    escape.setAccessibilityElement(false);
    set_action(&escape, &refuse, sel!(performClick:));
    content.addSubview(&escape);
}
