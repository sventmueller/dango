//! The fields of an app the user registered at a service that takes only those it knows.

use ide_connectors::wire::OwnClient;
use ide_ui_common::build;
use ide_ui_common::util::{ns, set_label};
use objc2::rc::Retained;
use objc2_app_kit::{NSSecureTextField, NSTextField, NSView, NSWindow};
use objc2_foundation::MainThreadMarker;
use splat_i18n::t;

use ide_ui_settings::form::sheet::FIELD;

use super::fields::field;

pub(super) struct AppFields {
    /// Where the browser comes back to, which the service wants to know.
    redirect: Retained<NSTextField>,
    id: Retained<NSTextField>,
    secret: Retained<NSSecureTextField>,
}

impl AppFields {
    pub(super) fn new(mtm: MainThreadMarker) -> AppFields {
        let redirect = build::wrapping(mtm, "");
        redirect.setSelectable(true);
        redirect.setPreferredMaxLayoutWidth(FIELD);
        build::fixed_width(&redirect, FIELD);
        let secret = NSSecureTextField::new(mtm);
        secret.setPlaceholderString(Some(&ns(t("Nur wenn der Dienst eines ausgibt"))));
        set_label(&secret, Some(t("Client-Secret")));
        build::fixed_width(&secret, FIELD);
        AppFields {
            redirect,
            id: field(mtm, "", "", t("Client-ID")),
            secret,
        }
    }

    pub(super) fn redirect_view(&self) -> Retained<NSView> {
        self.redirect.clone().into_super().into_super()
    }

    pub(super) fn id_view(&self) -> Retained<NSView> {
        self.id.clone().into_super().into_super()
    }

    pub(super) fn secret_view(&self) -> Retained<NSView> {
        self.secret.clone().into_super().into_super().into_super()
    }

    pub(super) fn ask(&self, window: &NSWindow, redirect: &str) {
        self.redirect.setStringValue(&ns(redirect));
        window.makeFirstResponder(Some(&self.id));
    }

    pub(super) fn enable(&self, on: bool) {
        self.id.setEnabled(on);
        self.secret.setEnabled(on);
    }

    /// What is typed; none without an id.
    pub(super) fn typed(&self) -> Option<OwnClient> {
        let text = |field: &NSTextField| {
            let text = field.stringValue().to_string().trim().to_owned();
            (!text.is_empty()).then_some(text)
        };
        Some(OwnClient {
            id: text(&self.id)?,
            secret: text(&self.secret),
        })
    }
}
