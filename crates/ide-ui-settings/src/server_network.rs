//! The network part of the Server page (E293): whether devices may reach the server over Tailscale or an ssh tunnel
//! and in the local network as well, the addresses it listens at, the code a new device pairs with, and the paired devices, each removable.

use std::cell::{OnceCell, RefCell};

use ide_ui_common::alert::{Alert, Role};
use ide_ui_common::util::{guarded, ns, set_action};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSAlertSecondButtonReturn, NSButton, NSStackView, NSSwitch, NSTextField, NSView};
use objc2_foundation::{NSDate, NSDateFormatter, NSDateFormatterStyle, NSObjectProtocol};
use splat_i18n::{t, tf};

use super::form::{self, Row};
use crate::model::server::{DeviceView, NetworkView, RefusedView, spaced_code};

pub(crate) struct NetworkIvars {
    views: OnceCell<Views>,
    devices: RefCell<Vec<DeviceView>>,
    refused: RefCell<Vec<RefusedView>>,
}

struct Views {
    allowed: Retained<NSSwitch>,
    local: Retained<NSSwitch>,
    listening: Retained<NSTextField>,
    code: Retained<NSTextField>,
    pair: Retained<NSButton>,
    devices: Retained<NSStackView>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `NetworkSection` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEServerNetworkSection"]
    #[ivars = NetworkIvars]
    pub(crate) struct NetworkSection;

    unsafe impl NSObjectProtocol for NetworkSection {}

    impl NetworkSection {
        #[unsafe(method(ideServerAllowNetwork:))]
        fn toggle_allowed(&self, sender: Option<&AnyObject>) {
            guarded((), || crate::host::host().allow_network(form::is_on(sender)));
        }

        #[unsafe(method(ideServerAllowLocalNetwork:))]
        fn toggle_local(&self, sender: Option<&AnyObject>) {
            guarded((), || crate::host::host().allow_local_network(form::is_on(sender)));
        }

        #[unsafe(method(ideServerPair:))]
        fn pair(&self, _sender: Option<&AnyObject>) {
            guarded((), || crate::host::host().open_pairing());
        }

        #[unsafe(method(ideServerRevoke:))]
        fn revoke(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let device = row_of(sender).and_then(|index| self.ivars().devices.borrow().get(index).cloned());
                if let Some(device) = device {
                    self.confirm_revoke(&device);
                }
            });
        }

        #[unsafe(method(ideServerAllowDevice:))]
        fn allow(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let refused = row_of(sender).and_then(|index| self.ivars().refused.borrow().get(index).cloned());
                if let Some(refused) = refused {
                    crate::host::host().allow_device(refused.id());
                }
            });
        }
    }
);

impl NetworkSection {
    pub(crate) fn new(mtm: MainThreadMarker) -> Retained<NetworkSection> {
        let this = Self::alloc(mtm).set_ivars(NetworkIvars {
            views: OnceCell::new(),
            devices: RefCell::new(Vec::new()),
            refused: RefCell::new(Vec::new()),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    /// The section's headings and groups, for the page's column.
    pub(crate) fn sections(&self) -> Vec<Retained<NSView>> {
        let mtm = self.mtm();
        let views = Views {
            allowed: form::switch(mtm, self, sel!(ideServerAllowNetwork:), false),
            local: form::switch(mtm, self, sel!(ideServerAllowLocalNetwork:), false),
            listening: form::value(mtm, ""),
            code: form::value(mtm, ""),
            pair: button(mtm, t("Gerät koppeln"), self, sel!(ideServerPair:)),
            devices: form::rows_stack(mtm),
        };
        let explanation = t(
            "Für das iPhone und andere Macs, über Tailscale oder einen ssh-Tunnel. Verschlüsselt und nur für gekoppelte Geräte; ohne sie bleibt der Port zu.",
        );
        let local = t(
            "Geräte im selben WLAN oder LAN verbinden sich dann für alles direkt, auch ohne Tailscale. Der Port ist auch in fremden Netzwerken offen; hinein kommen nur gekoppelte Geräte.",
        );
        let code_line = form::line(mtm, &[&views.code, &views.pair]);
        let sections = vec![
            form::heading(mtm, t("Netzwerk")),
            form::grid(
                mtm,
                &[
                    Row::new(mtm, t("Zugang über das Netzwerk"), &views.allowed).detail(mtm, explanation),
                    Row::new(mtm, t("Auch im lokalen Netzwerk"), &views.local).detail(mtm, local),
                    Row::new(mtm, t("Erreichbar unter"), &views.listening),
                    Row::new(mtm, t("Kopplungscode"), &code_line)
                        .detail(mtm, t("Gib den Code auf dem Gerät ein, das sich koppeln soll.")),
                ],
            ),
            form::heading(mtm, t("Gekoppelte Geräte")),
            form::boxed(mtm, &views.devices).into_super(),
        ];
        let _ = self.ivars().views.set(views);
        self.reload();
        sections
    }

    /// Shows the listener and the devices as the server reported them last.
    pub(crate) fn reload(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        let network = crate::host::host().server_network();
        let connected = network.is_some();
        let network = network.unwrap_or_default();
        form::set_on(&views.allowed, network.allowed());
        views.allowed.setEnabled(network.offered());
        form::set_on(&views.local, network.local());
        views.local.setEnabled(network.can_be_local());
        views.pair.setEnabled(network.can_pair());
        let listening = match connected && !network.offered() {
            true => t("Diese Version des Servers bietet das nicht an.").to_owned(),
            false => network.addresses(),
        };
        views.listening.setStringValue(&ns(&listening));
        let code = match network.code() {
            Some((code, until)) => tf("{} · bis {}", &[&spaced_code(code), &time(*until)]),
            None => "—".to_string(),
        };
        views.code.setStringValue(&ns(&code));
        self.show_devices(&views.devices, &network);
    }

    fn show_devices(&self, group: &NSStackView, network: &NetworkView) {
        let mtm = self.mtm();
        for view in group.arrangedSubviews().iter() {
            view.removeFromSuperview();
        }
        let devices = network.devices().iter().enumerate().map(|(index, device)| {
            let remove = button(mtm, t("Entfernen"), self, sel!(ideServerRevoke:));
            remove.setTag(isize::try_from(index).unwrap_or(-1));
            let seen = match device.seen() {
                _ if device.has_lapsed() => {
                    t("Der Zugang ist abgelaufen, weil sich das Gerät lange nicht verbunden hat.").to_owned()
                }
                Some(seen) => tf("Zuletzt verbunden: {}", &[&day_and_time(seen)]),
                None => t("Noch nie verbunden").to_owned(),
            };
            Row::new(mtm, device.name(), &remove).detail(mtm, &seen)
        });
        let refused = network.refused().iter().enumerate().map(|(index, refused)| {
            let allow = button(mtm, t("Erlauben"), self, sel!(ideServerAllowDevice:));
            allow.setTag(isize::try_from(index).unwrap_or(-1));
            Row::new(mtm, refused.name(), &allow).detail(mtm, &tf("Nicht erlaubt · Code {}", &[refused.mark()]))
        });
        let mut rows: Vec<Row> = devices.chain(refused).collect();
        if rows.is_empty() {
            rows.push(Row::new(mtm, t("Keine"), &form::value(mtm, "")));
        }
        form::fill(group, &rows);
        *self.ivars().devices.borrow_mut() = network.devices().to_vec();
        *self.ivars().refused.borrow_mut() = network.refused().to_vec();
    }

    fn confirm_revoke(&self, device: &DeviceView) {
        let alert = Alert::new(self.mtm(), &tf("„{}“ entfernen?", &[device.name()]))
            .warning()
            .informative(t(
                "Das Gerät verliert seine Verbindung und muss neu gekoppelt werden, um den Server wieder zu erreichen.",
            ))
            .button(t("Abbrechen"), Role::CancelOnReturn)
            .button(t("Entfernen"), Role::Destructive);
        let id = device.id().to_string();
        let then = move |response| {
            if response == NSAlertSecondButtonReturn {
                crate::host::host().revoke_device(&id);
            }
        };
        let window = self.ivars().views.get().and_then(|views| views.allowed.window());
        match window {
            Some(window) => alert.sheet(&window, then),
            None => then(alert.run_modal()),
        }
    }
}

/// Which row the button `sender` stands in, among those of its kind.
fn row_of(sender: Option<&AnyObject>) -> Option<usize> {
    let button = sender?.downcast_ref::<NSButton>()?;
    usize::try_from(button.tag()).ok()
}

/// `seconds` since 1970 as the user's locale writes a time of day.
fn time(seconds: u64) -> String {
    written(seconds, NSDateFormatterStyle::NoStyle)
}

/// `seconds` since 1970 as the user's locale writes a day and the time of it.
fn day_and_time(seconds: u64) -> String {
    written(seconds, NSDateFormatterStyle::MediumStyle)
}

fn written(seconds: u64, day: NSDateFormatterStyle) -> String {
    #[expect(
        clippy::cast_precision_loss,
        reason = "seconds since 1970 stay far below f64's exact range"
    )]
    let date = NSDate::dateWithTimeIntervalSince1970(seconds as f64);
    NSDateFormatter::localizedStringFromDate_dateStyle_timeStyle(&date, day, NSDateFormatterStyle::ShortStyle)
        .to_string()
}

fn button(
    mtm: MainThreadMarker,
    title: &str,
    target: &NetworkSection,
    action: objc2::runtime::Sel,
) -> Retained<NSButton> {
    // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
    let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, mtm) };
    set_action(&button, target, action);
    button
}
