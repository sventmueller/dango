//! The sheet that asks where a remote workspace works (Tapa's E25): the host, from `~/.ssh/config` or typed, the port
//! and user where they differ from ssh's own, an optional password for the keychain, and the folder there.

use std::rc::Rc;

use dispatch2::MainThreadBound;
use ide_core::main_soon;
use ide_remote::Target;
use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::ui_size::scaled;
use ide_ui_common::util::ns;
use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::{NSComboBox, NSSecureTextField, NSTextField, NSView, NSWindow};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize};
use splat_i18n::t;

use crate::host::windows_host;
use crate::workspace::Shared;

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;

const FIELD_WIDTH: f64 = 320.0;
const FIELD_HEIGHT: f64 = 24.0;
const GAP: f64 = 8.0;

#[cfg(feature = "selftest")]
pub(crate) type Asking = (Retained<objc2_app_kit::NSAlert>, Vec<Retained<NSTextField>>);

/// Asks for a remote workspace's machine in a sheet of `window`, filled with `current`; `done` gets the target and the
/// password typed, which may be empty. A host, port or user ssh would misread asks again.
pub(crate) fn ask(
    window: &NSWindow,
    current: Option<&Target>,
    shared: &Rc<Shared>,
    done: impl FnOnce(Target, String) + 'static,
) {
    let mtm = window.mtm();
    let fields = fields(mtm, current);
    let stack = stack(mtm, &fields);
    let (heading, action) = if current.is_some() {
        (t("Verbindung bearbeiten"), t("Sichern"))
    } else {
        (t("Entfernter Arbeitsbereich"), t("Verbinden"))
    };
    let alert = Alert::new(mtm, heading)
        .informative(t(
            "Terminals und Agenten laufen auf dem Rechner, den ssh so erreicht; die Dateien liest eine Kopie auf diesem Mac. Git und andere Programme des Projekts laufen dort, sobald du es erlaubst.",
        ))
        .accessory(&stack)
        .button(action, Role::Plain)
        .button(t("Abbrechen"), Role::CancelOnEscape);
    alert.ns().layout();
    let alert = alert.focus(&fields[0]);
    let shared = shared.clone();
    #[cfg(feature = "selftest")]
    {
        *shared.sheet.borrow_mut() = Some((objc2::Message::retain(alert.ns()), fields.clone()));
    }
    let window = objc2::Message::retain(window);
    let edited = current.is_some();
    let port_before = current.and_then(|target| target.port);
    alert.sheet(&window.clone(), move |response| {
        #[cfg(feature = "selftest")]
        shared.sheet.borrow_mut().take();
        if !first(response) {
            return;
        }
        let text = |index: usize| fields[index].stringValue().to_string().trim().to_string();
        let port = port_of(&text(1));
        let target = Target {
            host: text(0),
            port: port.unwrap_or(port_before),
            user: Some(text(2)).filter(|user| !user.is_empty()),
            folder: text(4),
        };
        let password = fields[3].stringValue().to_string();
        let why = if !target.is_valid() {
            Refused::Machine
        } else if port.is_none() {
            Refused::Port
        } else {
            done(target, password);
            return;
        };
        refuse(&window, why, edited.then_some(target), shared, done);
    });
}

/// The port typed as `text`, none given where it is empty; `None` where it is no port.
fn port_of(text: &str) -> Option<Option<u16>> {
    if text.is_empty() {
        return Some(None);
    }
    text.parse().ok().filter(|port| *port > 0).map(Some)
}

/// What of the entries cannot be taken.
#[derive(Clone, Copy)]
enum Refused {
    Machine,
    Port,
}

/// Says why the entries cannot be taken, then asks again, filled with `again` where an edit is refused.
fn refuse(
    window: &NSWindow,
    why: Refused,
    again: Option<Target>,
    shared: Rc<Shared>,
    done: impl FnOnce(Target, String) + 'static,
) {
    let (heading, detail) = match why {
        Refused::Machine => (
            t("Host oder Benutzer ungültig"),
            t(
                "Beide dürfen nicht leer sein, nicht mit einem Bindestrich beginnen und keine Leerzeichen oder @ enthalten.",
            ),
        ),
        Refused::Port => (
            t("Port ungültig"),
            t("Ein Port ist eine Zahl von 1 bis 65535. Bleibt er leer, gilt der von ssh."),
        ),
    };
    Alert::new(window.mtm(), heading)
        .warning()
        .informative(detail)
        .button(t("OK"), Role::Plain)
        .sheet(window, move |_| {
            // A sheet cannot show before the one before it has gone.
            let Some(mtm) = objc2::MainThreadMarker::new() else {
                return;
            };
            let again = MainThreadBound::new((again, shared, done), mtm);
            main_soon(move || {
                let Some(mtm) = objc2::MainThreadMarker::new() else {
                    return;
                };
                let (again, shared, done) = again.into_inner(mtm);
                if let Some(window) = windows_host().front_window() {
                    ask(&window, again.as_ref(), &shared, done);
                }
            });
        });
}

/// The fields for host, port, user, password and folder, filled with `current`.
fn fields(mtm: objc2::MainThreadMarker, current: Option<&Target>) -> Vec<Retained<NSTextField>> {
    let frame = || {
        NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(scaled(FIELD_WIDTH), scaled(FIELD_HEIGHT)),
        )
    };
    let host = NSComboBox::initWithFrame(NSComboBox::alloc(mtm), frame());
    let hosts: Vec<Retained<objc2::runtime::AnyObject>> = crate::host::ssh_host()
        .ssh_hosts()
        .iter()
        .map(|host| ns(host).into())
        .collect();
    // SAFETY: The items are strings, which the combo box shows and completes from.
    unsafe { host.addItemsWithObjectValues(&NSArray::from_retained_slice(&hosts)) };
    host.setCompletes(true);
    host.setItemHeight(scaled(host.itemHeight()));
    let host: Retained<NSTextField> = host.into_super();
    let port = NSTextField::initWithFrame(NSTextField::alloc(mtm), frame());
    let user = NSTextField::initWithFrame(NSTextField::alloc(mtm), frame());
    let password: Retained<NSTextField> =
        NSSecureTextField::initWithFrame(NSSecureTextField::alloc(mtm), frame()).into_super();
    let folder = NSTextField::initWithFrame(NSTextField::alloc(mtm), frame());
    let fields = vec![host, port, user, password, folder];
    let placeholders = [
        t("Host, aus ~/.ssh/config oder eine Adresse"),
        t("Port (leer: wie ssh)"),
        t("Benutzer (leer: wie ssh)"),
        if current.is_some() {
            t("Passwort (leer: unverändert)")
        } else {
            t("Passwort (optional, im Schlüsselbund)")
        },
        t("Ordner dort (leer: Home-Ordner)"),
    ];
    for (field, placeholder) in fields.iter().zip(placeholders) {
        field.setPlaceholderString(Some(&ns(placeholder)));
        ide_ui_common::util::set_label(field, Some(placeholder));
    }
    if let Some(current) = current {
        fields[0].setStringValue(&ns(&current.host));
        fields[1].setStringValue(&ns(&current.port.map(|port| port.to_string()).unwrap_or_default()));
        fields[2].setStringValue(&ns(current.user.as_deref().unwrap_or_default()));
        fields[4].setStringValue(&ns(&current.folder));
    }
    fields
}

/// `fields` below each other in one view, Tab stepping from one to the next.
fn stack(mtm: objc2::MainThreadMarker, fields: &[Retained<NSTextField>]) -> Retained<NSView> {
    let count = fields.len() as f64;
    let (row, gap) = (scaled(FIELD_HEIGHT), scaled(GAP));
    let height = count * row + (count - 1.0) * gap;
    let stack = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(scaled(FIELD_WIDTH), height)),
    );
    for (index, field) in fields.iter().enumerate() {
        field.setFrameOrigin(NSPoint::new(
            0.0,
            height - (index as f64 + 1.0) * row - index as f64 * gap,
        ));
        stack.addSubview(field);
    }
    ide_ui_common::scale::follow(&stack);
    for pair in fields.windows(2) {
        // SAFETY: Both fields live in the same accessory view, which keeps them for as long as the sheet shows.
        unsafe { pair[0].setNextKeyView(Some(&pair[1])) };
    }
    stack
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_is_empty_or_a_number_ssh_takes() {
        assert_eq!(port_of(""), Some(None));
        assert_eq!(port_of("22222"), Some(Some(22222)));
        for none in ["22222x", "70000", "0", "-1", "ssh"] {
            assert_eq!(port_of(none), None, "{none}");
        }
    }
}
