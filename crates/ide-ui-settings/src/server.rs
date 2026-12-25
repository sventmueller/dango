//! The Server page of the settings (E295): how the app's server runs, whether it starts when the user logs in, and
//! the buttons that show its log, restart it and quit it.

use std::cell::{Cell, OnceCell};

use ide_ui_common::alert::{Alert, Role};
use ide_ui_common::paint;
use ide_ui_common::util::{Observation, activate, guarded, ns, observe, set_action};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSAlertSecondButtonReturn, NSButton, NSSwitch, NSTextField, NSView};
use objc2_foundation::{NSDate, NSDateFormatter, NSDateFormatterStyle, NSObjectProtocol, NSString};
use splat_i18n::{t, tf};

use super::form::{self, Row};
use crate::model::server::ServerView;
use crate::server_network::NetworkSection;

/// The notification `server_link` in the app posts when the server's state changed.
const CHANGED: &str = "IDEServerChanged";

pub(crate) struct ServerIvars {
    views: OnceCell<Views>,
    observation: OnceCell<Observation>,
    network: Retained<NetworkSection>,
    /// Whether the server starts at login, once macOS said so.
    at_login: Cell<Option<bool>>,
    /// Counts the questions about it, as only the answer to the last one holds.
    login_asked: Cell<u64>,
}

struct Views {
    started: Retained<NSTextField>,
    version: Retained<NSTextField>,
    clients: Retained<NSTextField>,
    offline: Retained<NSTextField>,
    login: Retained<NSSwitch>,
    problem: Retained<NSTextField>,
    restart: Retained<NSButton>,
    quit: Retained<NSButton>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `ServerSettings` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEServerSettings"]
    #[ivars = ServerIvars]
    pub(crate) struct ServerSettings;

    unsafe impl NSObjectProtocol for ServerSettings {}

    impl ServerSettings {
        #[unsafe(method(ideServerStartsAtLogin:))]
        fn toggle_login(&self, sender: Option<&AnyObject>) {
            guarded((), || self.set_login(form::is_on(sender)));
        }

        #[unsafe(method(ideServerLog:))]
        fn show_log(&self, _sender: Option<&AnyObject>) {
            guarded((), || crate::host::host().show_server_log());
        }

        #[unsafe(method(ideServerRestart:))]
        fn restart(&self, _sender: Option<&AnyObject>) {
            guarded((), || crate::host::host().restart_server());
        }

        #[unsafe(method(ideServerQuit:))]
        fn quit(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let alert = Alert::new(self.mtm(), &tf("{} Server beenden?", &[ide_product::NAME]))
                    .warning()
                    .informative(t("Laufende Terminals, Agenten und Aufträge enden mit ihm."))
                    .button(t("Abbrechen"), Role::CancelOnReturn)
                    .button(t("Beenden"), Role::Destructive);
                self.ask(alert, |sure| {
                    if sure {
                        crate::host::host().quit_server();
                    }
                });
            });
        }
    }
);

impl ServerSettings {
    pub(crate) fn new(mtm: MainThreadMarker) -> Retained<ServerSettings> {
        let this = Self::alloc(mtm).set_ivars(ServerIvars {
            views: OnceCell::new(),
            observation: OnceCell::new(),
            network: NetworkSection::new(mtm),
            at_login: Cell::new(None),
            login_asked: Cell::new(0),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let this: Retained<ServerSettings> = unsafe { msg_send![super(this), init] };
        let weak = Weak::new(&*this);
        let observation = observe(mtm, &NSString::from_str(CHANGED), None, move |_| {
            if let Some(this) = weak.load() {
                this.reload();
            }
        });
        let _ = this.ivars().observation.set(observation);
        this
    }

    /// Shows the server as it is now and whether it starts at login.
    pub(crate) fn reload(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        let host = crate::host::host();
        let server = host.server();
        if let Some(server) = &server {
            views.started.setStringValue(&ns(&started(server)));
            views.version.setStringValue(&ns(server.version()));
            views.clients.setStringValue(&ns(&server.connections()));
        }
        let connected = server.is_some();
        for value in [&views.started, &views.version, &views.clients] {
            form::show(value, connected);
        }
        if !connected {
            let offline = host
                .server_failure()
                .map_or_else(|| t("Nicht verbunden").to_string(), |why| why.0);
            views.offline.setStringValue(&ns(&offline));
        }
        form::show(&views.offline, !connected);
        views.restart.setEnabled(connected);
        views.quit.setEnabled(connected);
        self.show_login();
        self.ask_login();
        self.ivars().network.reload();
    }

    /// Shows whether the server starts at login as macOS said last; until it did, the switch waits.
    fn show_login(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        let known = self.ivars().at_login.get();
        views.login.setEnabled(known.is_some());
        form::set_on(&views.login, known == Some(true));
    }

    fn ask_login(&self) {
        let asked = self.ivars().login_asked.get() + 1;
        self.ivars().login_asked.set(asked);
        let weak = Weak::new(self);
        crate::host::host().ask_server_starts_at_login(
            self.mtm(),
            Box::new(move |on| {
                if let Some(this) = weak.load()
                    && this.ivars().login_asked.get() == asked
                {
                    this.ivars().at_login.set(Some(on));
                    this.show_login();
                }
            }),
        );
    }

    /// Lets the server start at login or no longer; turning it off asks first, since macOS then ends the server.
    fn set_login(&self, on: bool) {
        // A switch set back after a refused login item can report "off" although nothing was registered to end.
        if Some(on) == self.ivars().at_login.get() {
            self.reload();
            return;
        }
        if on {
            self.store_login(true);
            return;
        }
        let alert = Alert::new(self.mtm(), t("Server jetzt beenden?"))
            .warning()
            .informative(t(
                "Schaltest du die Option aus, beendet macOS den laufenden Server und die Arbeit, die er hält.",
            ))
            .button(t("Abbrechen"), Role::CancelOnReturn)
            .button(t("Ausschalten"), Role::Destructive);
        let weak = Weak::new(self);
        self.ask(alert, move |sure| {
            let Some(this) = weak.load() else { return };
            if sure {
                this.store_login(false);
            } else {
                this.reload();
            }
        });
    }

    fn store_login(&self, on: bool) {
        let result = crate::host::host().set_server_starts_at_login(on);
        if let Some(views) = self.ivars().views.get() {
            let problem = result.err().map(|why| why.0).unwrap_or_default();
            views.problem.setStringValue(&ns(&problem));
            form::show(&views.problem, !problem.is_empty());
        }
        self.reload();
    }

    /// Shows `alert`, whose second button goes on, as a sheet on the settings window; `then` hears whether it was
    /// chosen.
    fn ask(&self, alert: Alert, then: impl FnOnce(bool) + 'static) {
        let window = self.ivars().views.get().and_then(|views| views.login.window());
        match window {
            Some(window) => alert.sheet(&window, move |response| then(response == NSAlertSecondButtonReturn)),
            None => then(alert.run_modal() == NSAlertSecondButtonReturn),
        }
    }

    pub(crate) fn view(&self) -> Retained<NSView> {
        let mtm = self.mtm();
        let login = form::switch(mtm, self, sel!(ideServerStartsAtLogin:), false);
        let problem = form::note_field(mtm, "", form::TEXT);
        problem.setTextColor(Some(&paint::red()));
        problem.setHidden(true);
        let views = Views {
            started: form::value(mtm, ""),
            version: form::value(mtm, ""),
            clients: form::value(mtm, ""),
            offline: form::value(mtm, t("Nicht verbunden")),
            login,
            problem,
            restart: button(mtm, t("Neu starten"), self, sel!(ideServerRestart:)),
            quit: button(mtm, t("Beenden"), self, sel!(ideServerQuit:)),
        };
        let log = button(mtm, t("Protokoll anzeigen"), self, sel!(ideServerLog:));
        let explanation = tf(
            "Der Server läuft dann auch, ohne dass {} geöffnet wurde, etwa für das iPhone.",
            &[ide_product::NAME],
        );
        let mut sections = vec![
            form::heading(mtm, t("Zustand")),
            form::grid(
                mtm,
                &[
                    Row::new(mtm, t("Server"), &views.offline),
                    Row::new(mtm, t("Läuft seit"), &views.started),
                    Row::new(mtm, t("Version"), &views.version),
                    Row::new(mtm, t("Verbindungen"), &views.clients),
                ],
            ),
            form::heading(mtm, t("Start")),
            form::grid(
                mtm,
                &[
                    Row::new(mtm, t("Beim Anmelden starten"), &views.login).detail(mtm, &explanation),
                    Row::under(&views.problem),
                ],
            ),
            trailing(mtm, &form::line(mtm, &[&log, &views.restart, &views.quit])),
        ];
        sections.extend(self.ivars().network.sections());
        let _ = self.ivars().views.set(views);
        self.reload();
        form::page(mtm, &form::stack(mtm, &sections))
    }
}

/// When `server` started, as the user's locale writes a date and time.
fn started(server: &ServerView) -> String {
    #[expect(
        clippy::cast_precision_loss,
        reason = "seconds since 1970 stay far below f64's exact range"
    )]
    let date = NSDate::dateWithTimeIntervalSince1970(server.started() as f64);
    NSDateFormatter::localizedStringFromDate_dateStyle_timeStyle(
        &date,
        NSDateFormatterStyle::MediumStyle,
        NSDateFormatterStyle::ShortStyle,
    )
    .to_string()
}

fn button(
    mtm: MainThreadMarker,
    title: &str,
    target: &ServerSettings,
    action: objc2::runtime::Sel,
) -> Retained<NSButton> {
    // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
    let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, mtm) };
    set_action(&button, target, action);
    button
}

/// `content` at the trailing edge of a view as wide as the page's groups.
fn trailing(mtm: MainThreadMarker, content: &NSView) -> Retained<NSView> {
    let holder = NSView::new(mtm);
    holder.addSubview(content);
    content.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate([
        holder.widthAnchor().constraintEqualToConstant(form::WIDTH),
        content
            .trailingAnchor()
            .constraintEqualToAnchor(&holder.trailingAnchor()),
        content.topAnchor().constraintEqualToAnchor(&holder.topAnchor()),
        content.bottomAnchor().constraintEqualToAnchor(&holder.bottomAnchor()),
    ]);
    holder
}
