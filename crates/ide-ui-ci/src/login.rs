//! Signing in through the browser from the CI panel (E12): GitHub's device flow with its code in a sheet, GitLab's
//! authorization code with PKCE that comes back to a listener on the loopback address. The token goes into the
//! keychain for its host and account.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ide_ci::oauth::{self, LoginError};
use ide_ci::{Client, Forge, Kind};
use ide_core::LockIgnoringPoison;
use ide_core::settings::{Key, Settings};
use ide_ui_common::alert::{Alert, Role, first};
use objc2::MainThreadOnly;
use objc2_app_kit::{NSFont, NSPasteboard, NSPasteboardTypeString, NSTextAlignment, NSTextField, NSWorkspace};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSURL};
use splat_i18n::{t, tf};

use super::host::{State, host, with_panel};
use super::panel::CiPanel;
use super::sign_in::{Ticket, availability};
use super::{model, work};
use ide_ui_common::constant;
use ide_ui_common::scale;
use ide_ui_common::ui_size::scaled;
use ide_ui_common::util::ns;

/// OAuth apps the user registered on hosts other than github.com and gitlab.com, as `host=id`. Only the user sets
/// them, like the host rules.
pub const CI_OAUTH_CLIENTS: Key<Vec<String>> =
    Key::user("ciOAuthClients", ide_core::settings::Sharing::Shared, Vec::new);

/// Held while a login listens on the callback port: a login that took over from a stopped one waits until that one
/// has let the port go, instead of finding it taken.
static CALLBACK_PORT: Mutex<()> = Mutex::new(());

/// The OAuth app for `forge`: the product's, or the one the user named for its host.
fn client_for(forge: &Forge) -> Option<String> {
    if let Some(id) = ide_ci::product_client(forge) {
        return Some(id.to_string());
    }
    if ide_ci::is_public_host(forge) {
        return None;
    }
    Settings::load_user()
        .get(&CI_OAUTH_CLIENTS)
        .iter()
        .find_map(|entry| entry.split_once('=').filter(|(host, _)| *host == forge.host))
        .map(|(_, id)| id.trim().to_string())
        .filter(|id| !id.is_empty())
}

fn remember_client(host: &str, id: &str) {
    let mut settings = Settings::load_user();
    let mut entries: Vec<String> = settings
        .get(&CI_OAUTH_CLIENTS)
        .into_iter()
        .filter(|entry| entry.split_once('=').is_none_or(|(h, _)| h != host))
        .collect();
    entries.push(format!("{host}={id}"));
    ide_ui_common::unsaved::kept(
        "saving the OAuth app of a host",
        settings.set(&CI_OAUTH_CLIENTS, &entries),
    );
    super::host::host().settings_changed();
}

/// What a failed login says; nothing for one the user stopped.
fn message(error: &LoginError) -> Option<String> {
    Some(match error {
        LoginError::Cancelled => return None,
        LoginError::Denied => t("Die Anmeldung wurde im Browser abgelehnt.").into(),
        LoginError::Expired => t("Die Anmeldung ist abgelaufen; starte sie neu.").into(),
        LoginError::StateMismatch => {
            t("Die Antwort des Browsers gehörte zu einer anderen Anmeldung und wurde nicht angenommen.").into()
        }
        LoginError::PortInUse(port) => tf(
            "Port {} ist von einem anderen Programm belegt; über ihn kehrt der Browser zur App zurück.",
            &[&port.to_string()],
        ),
        LoginError::Refused(reason) => tf("Der Dienst hat die Anmeldung abgelehnt: {}", &[reason]),
        LoginError::Api(error) => model::problem(error),
    })
}

/// Opens `url` in the browser; the service names the device flow's page, so an address that is no web page is left
/// alone rather than handed to whichever app claims its scheme.
fn open_url(url: &str) {
    #[cfg(feature = "selftest")]
    if selftest_probe::under_selftest() {
        return selftest_probe::note(url);
    }
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return;
    }
    if let Some(url) = NSURL::URLWithString(&ns(url)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

fn copy(text: &str) {
    #[cfg(feature = "selftest")]
    if selftest_probe::under_selftest() {
        return selftest_probe::note(&format!("pasteboard:{text}"));
    }
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    pasteboard.setString_forType(&ns(text), constant!(NSPasteboardTypeString));
}

/// Waits `duration` in small steps; false once `cancel` is set.
fn wait(duration: Duration, cancel: &AtomicBool) -> bool {
    let mut left = duration;
    while !left.is_zero() {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        let step = left.min(Duration::from_millis(100));
        std::thread::sleep(step);
        left -= step;
    }
    !cancel.load(Ordering::Relaxed)
}

/// Keeps `grant` for the account it belongs to.
fn keep(forge: &Forge, client: &str, grant: &oauth::Grant) -> Result<(), LoginError> {
    let account = Client::new(forge.clone(), Some(grant.token.clone()), work::network()).account()?;
    let auth = work::auth().ok_or(LoginError::Api(ide_ci::Error::Network("no environment".into())))?;
    auth.save_grant(forge, &account, grant, client)
        .map_err(|e| LoginError::Api(ide_ci::Error::Network(e.to_string())))
}

impl CiPanel {
    /// Starts signing in through the browser, asking first for the OAuth app of a host other than the public ones.
    pub(crate) fn browser_login(&self) {
        let Some(forge) = self.read().forge.clone() else { return };
        if self.sign_in_waiting().is_waiting() {
            return;
        }
        if let Err(note) = availability(&forge) {
            self.set_problem(Some(note.to_string()));
            self.show();
            return;
        }
        match client_for(&forge) {
            Some(client) => self.start_login(forge, client),
            None => self.ask_client(forge),
        }
    }

    pub(crate) fn cancel_login(&self) {
        self.sign_in_waiting().stop();
        self.show();
    }

    /// Stops the logins that wait in other windows: only one can own the callback port and the browser's attention.
    fn stop_others(&self, state: &State) {
        for other in state.panels.live() {
            if other.id() != self.id() && other.sign_in_waiting().is_waiting() {
                other.cancel_login();
                other.set_problem(Some(
                    t("Die Anmeldung wurde beendet, weil in einem anderen Fenster eine begonnen hat.").into(),
                ));
                other.show();
            }
        }
    }

    fn ask_client(&self, forge: Forge) {
        let Some(window) = self
            .workspace()
            .and_then(ide_ui_common::workspace_host::Workspace::window)
        else {
            return;
        };
        let mtm = self.mtm();
        let informative = match forge.kind {
            Kind::GitHub => t(
                "Trag die Client-ID einer OAuth-App ein, die auf diesem Host registriert ist und den Device Flow erlaubt.",
            )
            .to_string(),
            // `availability` keeps every other service from getting here.
            _ => tf(
                "Trag die Application-ID einer Anwendung ein, die auf diesem Host registriert ist: nicht vertraulich, Bereich api, Redirect-URI {}.",
                &[&oauth::redirect_uri(oauth::CALLBACK_PORT)],
            ),
        };
        let field = NSTextField::textFieldWithString(&ns(""), mtm);
        scale::follow(&field);
        field.setFrame(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(scaled(300.0), scaled(24.0)),
        ));
        let id = self.id();
        Alert::new(mtm, &tf("OAuth-App auf {}", &[&forge.host]))
            .informative(&informative)
            .button(t("Weiter"), Role::Plain)
            .button(t("Abbrechen"), Role::Plain)
            .accessory(&field)
            .focus(&field)
            .sheet(&window, move |response| {
                let client = field.stringValue().to_string().trim().to_string();
                if first(response) && !client.is_empty() {
                    remember_client(&forge.host, &client);
                    with_panel(id, |panel| panel.start_login(forge, client));
                }
            });
    }

    fn start_login(&self, forge: Forge, client: String) {
        let state = host().state();
        self.stop_others(&state);
        let ticket = Ticket::new(state.logins.next());
        self.sign_in_waiting().begin(ticket.clone());
        self.set_problem(None);
        self.show();
        match forge.kind {
            Kind::GitHub => self.device_flow(forge, client, ticket),
            _ => self.pkce_flow(forge, client, ticket),
        }
    }

    fn device_flow(&self, forge: Forge, client: String, ticket: Ticket) {
        let (web, asked_client) = (forge.web.clone(), client.clone());
        self.ask(
            move || oauth::device_code(&*work::network(), &web, &asked_client, oauth::GITHUB_SCOPES),
            move |panel, code| match code {
                Some(Ok(code)) if panel.sign_in_waiting().is_current(&ticket) => {
                    panel.show_code(forge, client, code, ticket);
                }
                Some(Ok(_)) => {}
                Some(Err(error)) => panel.login_done(&ticket, Err(error)),
                None => panel.login_done(&ticket, Err(LoginError::Cancelled)),
            },
        );
    }

    /// The sheet with the code to type on GitHub; its button copies the code, opens the page and starts waiting.
    fn show_code(&self, forge: Forge, client: String, code: oauth::DeviceCode, ticket: Ticket) {
        let Some(window) = self
            .workspace()
            .and_then(ide_ui_common::workspace_host::Workspace::window)
        else {
            return;
        };
        self.sign_in_waiting().set_code(&code.user_code);
        self.show();
        let mtm = self.mtm();
        let shown = NSTextField::labelWithString(&ns(&code.user_code), mtm);
        shown.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(
            ide_ui_common::style::LOGIN_CODE,
            constant!(objc2_app_kit::NSFontWeightSemibold),
        )));
        shown.setSelectable(true);
        shown.setAlignment(NSTextAlignment::Center);
        scale::follow(&shown);
        shown.setFrame(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(scaled(300.0), scaled(34.0)),
        ));
        let id = self.id();
        Alert::new(mtm, &tf("Bei {} anmelden", &[&forge.host]))
            .informative(&tf(
                "Gib auf {} diesen Code ein. Danach holt die App den Token von selbst.",
                &[&code.verification_uri],
            ))
            .accessory(&shown)
            .button(&tf("Code kopieren und {} öffnen", &[&forge.host]), Role::Plain)
            .button(t("Abbrechen"), Role::Plain)
            .sheet(&window, move |response| {
                with_panel(id, |panel| {
                    if !panel.sign_in_waiting().is_current(&ticket) {
                        return;
                    }
                    if !first(response) {
                        panel.cancel_login();
                        return;
                    }
                    copy(&code.user_code);
                    open_url(&code.verification_uri);
                    panel.poll_device(forge, client, code, ticket);
                });
            });
    }

    fn poll_device(&self, forge: Forge, client: String, code: oauth::DeviceCode, ticket: Ticket) {
        let id = self.id();
        let waiting = ticket.clone();
        work::long(
            move || {
                let grant = oauth::device_token(&*work::network(), &forge.web, &client, &code, &mut |d| {
                    wait(d, &waiting.cancel)
                })?;
                keep(&forge, &client, &grant)
            },
            move |result| {
                with_panel(id, |panel| {
                    panel.login_done(&ticket, result.unwrap_or(Err(LoginError::Cancelled)))
                })
            },
        );
    }

    fn pkce_flow(&self, forge: Forge, client: String, ticket: Ticket) {
        let id = self.id();
        let page =
            t("Anmeldung abgeschlossen. Du kannst dieses Fenster schließen und zur App zurückkehren.").to_string();
        let waiting = ticket.clone();
        work::long(
            move || {
                let pkce = oauth::Pkce::new()?;
                let redirect = oauth::redirect_uri(oauth::CALLBACK_PORT);
                let code = {
                    let _port = CALLBACK_PORT.lock_ignoring_poison();
                    if waiting.stopped() {
                        return Err(LoginError::Cancelled);
                    }
                    let listener = oauth::listen(oauth::CALLBACK_PORT)?;
                    let url = pkce.authorize_url(&forge.web, &client, &redirect, oauth::GITLAB_SCOPES);
                    ide_ui_common::util::main_soon(move || open_url(&url));
                    oauth::callback_code(
                        &listener,
                        &pkce.state,
                        oauth::CALLBACK_TIMEOUT,
                        &|| waiting.stopped(),
                        &page,
                    )?
                };
                let grant = oauth::exchange_code(&*work::network(), &forge.web, &client, &code, &pkce, &redirect)?;
                keep(&forge, &client, &grant)
            },
            move |result| {
                with_panel(id, |panel| {
                    panel.login_done(&ticket, result.unwrap_or(Err(LoginError::Cancelled)))
                })
            },
        );
    }

    /// Ends the login `ticket` names; one that was stopped meanwhile only has the panel read a token it still kept.
    fn login_done(&self, ticket: &Ticket, result: Result<(), LoginError>) {
        if !self.sign_in_waiting().end(ticket) {
            if result.is_ok() {
                self.start_over();
            }
            return;
        }
        match &result {
            Ok(()) => self.set_problem(None),
            Err(error) => {
                if let Some(message) = message(error) {
                    self.set_problem(Some(message));
                }
            }
        }
        self.show();
        self.start_over();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_login_says_why_and_one_the_user_stopped_says_nothing() {
        assert_eq!(message(&LoginError::Cancelled), None);
        let said = |error: LoginError| message(&error).unwrap_or_default();
        assert_eq!(said(LoginError::Denied), t("Die Anmeldung wurde im Browser abgelehnt."));
        assert_eq!(
            said(LoginError::Expired),
            t("Die Anmeldung ist abgelaufen; starte sie neu.")
        );
        assert_eq!(
            said(LoginError::StateMismatch),
            t("Die Antwort des Browsers gehörte zu einer anderen Anmeldung und wurde nicht angenommen.")
        );
        assert!(said(LoginError::PortInUse(47819)).contains("47819"));
        assert!(said(LoginError::Refused("invalid_client".into())).ends_with("invalid_client"));
        let api = ide_ci::Error::Network("refused".into());
        assert_eq!(said(LoginError::Api(api.clone())), model::problem(&api));
    }

    #[test]
    fn a_wait_ends_early_once_its_login_is_stopped() {
        let cancel = AtomicBool::new(false);
        assert!(wait(Duration::from_millis(20), &cancel));
        cancel.store(true, Ordering::Relaxed);
        let started = std::time::Instant::now();
        assert!(!wait(Duration::from_secs(30), &cancel));
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
