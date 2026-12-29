//! The fields a mailbox needs beside its address and password: its servers, which follow the address until the user
//! changes them, the user name and the senders agents see.

use std::cell::RefCell;

use ide_ui_common::build;
use ide_ui_common::style::space;
use ide_ui_common::util::{label, ns, set_label};
use ide_ui_settings::form;
use ide_ui_settings::form::sheet::FIELD;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{NSControl, NSPopUpButton, NSStackView, NSTextField, NSView};
use splat_i18n::{t, tf};

use super::ConnectSheet;
use super::fields::field;
use crate::mailbox::{Draft, Field, Server, hint, servers};

struct ServerFields {
    view: Retained<NSStackView>,
    host: Retained<NSTextField>,
    port: Retained<NSTextField>,
    encryption: Retained<NSPopUpButton>,
}

pub(super) struct MailFields {
    imap: ServerFields,
    smtp: ServerFields,
    user: Retained<NSTextField>,
    allowed: Retained<NSTextField>,
    allowed_view: Retained<NSStackView>,
    hint: Retained<NSTextField>,
    /// The servers the address filled in last.
    filled: RefCell<[Server; 2]>,
}

impl ServerFields {
    fn new(mtm: MainThreadMarker, title: &str, example: &str) -> ServerFields {
        let host = field(mtm, "", example, title);
        let port = NSTextField::textFieldWithString(&ns(""), mtm);
        set_label(&port, Some(&format!("{title}, {}", t("Port"))));
        build::fixed_width(&port, 56.0);
        let encryption = NSPopUpButton::new(mtm);
        for name in ["TLS", "STARTTLS"] {
            encryption.addItemWithTitle(&ns(name));
        }
        set_label(&encryption, Some(&format!("{title}, {}", t("Verschlüsselung"))));
        let below = build::row(mtm, space::M, &[&label(mtm, t("Port")), &port, &encryption]);
        ServerFields {
            view: build::column(mtm, space::S, &[&host, &below]),
            host,
            port,
            encryption,
        }
    }

    fn read(&self) -> Server {
        Server {
            host: self.host.stringValue().to_string(),
            port: self.port.stringValue().to_string(),
            starttls: self.encryption.indexOfSelectedItem() == 1,
        }
    }

    fn fill(&self, server: &Server) {
        self.host.setStringValue(&ns(&server.host));
        self.port.setStringValue(&ns(&server.port));
        form::choose(&self.encryption, usize::from(server.starttls));
    }
}

impl MailFields {
    pub(super) fn new(sheet: &ConnectSheet) -> MailFields {
        let mtm = sheet.mtm();
        let allowed = field(mtm, "", "anna@example.com, @example.com", t("Erlaubte Absender"));
        let about = form::note_field(
            mtm,
            t(
                "Freiwillig. Agenten sehen dann nur Mails dieser Absender. Das ist eine Vorauswahl und kein Beweis, wer eine Mail geschickt hat: Absender lassen sich fälschen.",
            ),
            FIELD,
        );
        let fields = MailFields {
            imap: ServerFields::new(mtm, t("Empfang (IMAP)"), "imap.example.com"),
            smtp: ServerFields::new(mtm, t("Versand (SMTP)"), "smtp.example.com"),
            user: field(mtm, "", t("Wie die Adresse"), t("Benutzername")),
            allowed_view: build::column(mtm, space::S, &[&allowed, &about]),
            allowed,
            hint: form::note_field(mtm, "", FIELD),
            filled: RefCell::new(servers("")),
        };
        fields.fill(&servers(""));
        for host in [&fields.imap.host, &fields.smtp.host] {
            // SAFETY: The sheet keeps the field, and the field its delegate as a zeroing weak reference.
            unsafe { host.setDelegate(Some(sheet.as_field_delegate())) };
        }
        fields
    }

    pub(super) fn hint_view(&self) -> Retained<NSView> {
        self.hint.retain().into_super().into_super()
    }

    pub(super) fn imap_view(&self) -> Retained<NSView> {
        self.imap.view.retain().into_super()
    }

    pub(super) fn smtp_view(&self) -> Retained<NSView> {
        self.smtp.view.retain().into_super()
    }

    pub(super) fn user_view(&self) -> Retained<NSView> {
        self.user.retain().into_super().into_super()
    }

    pub(super) fn allowed_view(&self) -> Retained<NSView> {
        self.allowed_view.retain().into_super()
    }

    fn fill(&self, [imap, smtp]: &[Server; 2]) {
        self.imap.fill(imap);
        self.smtp.fill(smtp);
    }

    /// The user typed the address: its provider's servers stand in the fields, unless the user changed those.
    pub(super) fn follow(&self, address: &str) {
        let (now, next) = ([self.imap.read(), self.smtp.read()], servers(address));
        let is_own = now != *self.filled.borrow();
        if !is_own && now != next {
            self.fill(&next);
            *self.filled.borrow_mut() = next;
        }
        self.hint.setStringValue(&ns(&hint(address).unwrap_or_default()));
    }

    pub(super) fn has_hint(&self) -> bool {
        self.hint.stringValue().length() > 0
    }

    pub(super) fn draft(&self, address: String) -> Draft {
        Draft {
            address,
            imap: self.imap.read(),
            smtp: self.smtp.read(),
            user: self.user.stringValue().to_string(),
            allowed: self.allowed.stringValue().to_string(),
        }
    }

    /// The field to correct; none where it is the address.
    pub(super) fn wrong(&self, field: Field) -> Option<&NSTextField> {
        let server = match field {
            Field::Address => return None,
            Field::Imap => &self.imap,
            Field::Smtp => &self.smtp,
        };
        let has_host = server.host.stringValue().length() > 0;
        Some(if has_host { &server.port } else { &server.host })
    }

    pub(super) fn enable(&self, on: bool) {
        let controls: [&NSControl; 8] = [
            &self.imap.host,
            &self.imap.port,
            &self.imap.encryption,
            &self.smtp.host,
            &self.smtp.port,
            &self.smtp.encryption,
            &self.user,
            &self.allowed,
        ];
        for control in controls {
            control.setEnabled(on);
        }
    }
}

/// Who gets what is in the mailbox, and who the password.
pub(super) fn recipients(draft: &Draft) -> String {
    let hosts = [&draft.imap.host, &draft.smtp.host].map(|host| host.trim());
    if hosts.iter().any(|host| host.is_empty()) {
        return t("Mails gehen an den Anbieter des Agenten, der sie liest. Das Passwort geht nur an die Mailserver.")
            .to_owned();
    }
    tf(
        "Mails gehen an den Anbieter des Agenten, der sie liest. Das Passwort geht nur an {} und {}.",
        &hosts,
    )
}
