//! Signing in through the browser from the CI panel (E12): GitHub's device flow with its code in a sheet, GitLab's
//! authorization code with PKCE that comes back to a listener on the loopback address. The token goes into the
//! keychain for its host and account.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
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

use super::panel::{CiPanel, with_panel};
use super::{model, work};
use ide_ui_common::constant;
use ide_ui_common::util::ns;

/// OAuth apps the user registered on hosts other than github.com and gitlab.com, as `host=id`. Only the user sets
/// them, like the host rules.
pub const CI_OAUTH_CLIENTS: Key<Vec<String>> =
    Key::user("ciOAuthClients", ide_core::settings::Sharing::Shared, Vec::new);

/// The sign-in through the browser of one panel, of which one waits at a time.
#[derive(Default)]
pub(crate) struct SignIn {
    waiting: RefCell<Option<Login>>,
}

struct Login {
    ticket: Ticket,
    /// The code the user types on GitHub; `None` for GitLab.
    code: Option<String>,
}

impl SignIn {
    pub(crate) fn is_waiting(&self) -> bool {
        self.waiting.borrow().is_some()
    }

    /// The code to type while a login waits, if it has one.
    pub(crate) fn code(&self) -> Option<Option<String>> {
        self.waiting.borrow().as_ref().map(|login| login.code.clone())
    }

    fn begin(&self, ticket: Ticket) {
        *self.waiting.borrow_mut() = Some(Login { ticket, code: None });
    }

    /// Whether `ticket` names the login that waits now.
    fn is_current(&self, ticket: &Ticket) -> bool {
        let waiting = self.waiting.borrow();
        waiting
            .as_ref()
            .is_some_and(|login| login.ticket.serial == ticket.serial)
    }

    fn set_code(&self, code: &str) {
        if let Some(login) = self.waiting.borrow_mut().as_mut() {
            login.code = Some(code.to_string());
        }
    }

    /// Stops the login that waits, so its worker lets go.
    fn stop(&self) {
        if let Some(login) = self.waiting.take() {
            login.ticket.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Ends the login `ticket` names; false for one that was stopped meanwhile.
    fn end(&self, ticket: &Ticket) -> bool {
        let current = self.is_current(ticket);
        if current {
            self.waiting.take();
        }
        current
    }
}

/// Names one login, so what an earlier, stopped one finds later changes nothing, and stops it.
#[derive(Clone)]
struct Ticket {
    serial: u64,
    cancel: Arc<AtomicBool>,
}

impl Ticket {
    fn new(state: &crate::State) -> Ticket {
        Ticket {
            serial: state.logins.next(),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// Held while a login listens on the callback port: a login that took over from a stopped one waits until that one
/// has let the port go, instead of finding it taken.
static CALLBACK_PORT: Mutex<()> = Mutex::new(());

/// Whether the browser login can start for `forge`; else the note that says why not.
pub(crate) fn availability(forge: &Forge) -> Result<(), &'static str> {
    let unregistered = ide_ci::is_public_host(forge) && ide_ci::product_client(forge).is_none();
    if unregistered || !ide_ci::signs_in_by_browser(forge) {
        return Err(t("Browser-Anmeldung noch nicht eingerichtet"));
    }
    Ok(())
}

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
    crate::host::host().settings_changed();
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
    fn stop_others(&self, state: &crate::State) {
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
        field.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(300.0, 24.0)));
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
        let Some(state) = self.shared() else { return };
        self.stop_others(&state);
        let ticket = Ticket::new(&state);
        self.sign_in_waiting().begin(ticket.clone());
        self.set_problem(None);
        self.show();
        match forge.kind {
            Kind::GitHub => self.device_flow(forge, client, ticket),
            _ => self.pkce_flow(forge, client, ticket),
        }
    }

    fn device_flow(&self, forge: Forge, client: String, ticket: Ticket) {
        let id = self.id();
        let (web, asked_client) = (forge.web.clone(), client.clone());
        work::run(
            move || oauth::device_code(&*work::network(), &web, &asked_client, oauth::GITHUB_SCOPES),
            move |code| {
                with_panel(id, |panel| match code {
                    Some(Ok(code)) if panel.sign_in_waiting().is_current(&ticket) => {
                        panel.show_code(forge, client, code, ticket)
                    }
                    Some(Ok(_)) => {}
                    Some(Err(error)) => panel.login_done(&ticket, Err(error)),
                    None => panel.login_done(&ticket, Err(LoginError::Cancelled)),
                });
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
        shown.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(300.0, 34.0)));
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
                self.refresh(true);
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
        self.refresh(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_browser_login_waits_for_the_products_apps_on_the_public_hosts_only() {
        let forge = |url: &str, rules: &[ide_ci::HostRule]| ide_ci::candidates(url, rules).remove(0);
        for url in ["git@github.com:a/b.git", "https://gitlab.com/a/b.git"] {
            assert_eq!(
                availability(&forge(url, &[])),
                Err(t("Browser-Anmeldung noch nicht eingerichtet")),
                "{url}"
            );
        }
        let rules = [ide_ci::HostRule::parse("git.example.com=gitlab").unwrap()];
        assert_eq!(availability(&forge("https://git.example.com/a/b.git", &rules)), Ok(()));
        assert!(availability(&forge("https://codeberg.org/a/b.git", &[])).is_err());
    }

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
    fn a_stopped_login_ends_nothing_when_its_answer_comes_late() {
        let ticket = |serial| Ticket {
            serial,
            cancel: Arc::new(AtomicBool::new(false)),
        };
        let sign_in = SignIn::default();
        let first = ticket(1);
        sign_in.begin(first.clone());
        sign_in.set_code("AB-12");
        assert_eq!(sign_in.code(), Some(Some("AB-12".into())));
        sign_in.stop();
        assert!(first.stopped() && !sign_in.is_waiting());
        let second = ticket(2);
        sign_in.begin(second.clone());
        assert!(!sign_in.end(&first), "the late answer of the stopped one");
        assert!(sign_in.is_current(&second) && sign_in.code() == Some(None));
        assert!(sign_in.end(&second) && !sign_in.is_waiting());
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
