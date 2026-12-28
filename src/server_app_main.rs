//! The server app (docs/phase-22.md, E287, E288): `Contents/Library/LoginItems/<name> Server.app` runs the hub of
//! `ide-server` behind a menu bar item and without a Dock icon, so the work it holds outlives the app; only its menu
//! ends it.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use dispatch2::MainThreadBound;
use ide_server::{Ending, Hub};
use ide_ui_server::{Host, MenuBar};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSWorkspace};
use objc2_foundation::{NSBundle, NSString, NSURL};
use splat_i18n::{t, tf};

#[path = "server_app/bridge.rs"]
mod bridge;
#[path = "server_app/cloud.rs"]
mod cloud;
#[path = "server_factory.rs"]
mod server_factory;

/// The texts of the app around the server app, whose bundle has none of its own.
fn localized_strings() -> String {
    Server::app_bundle()
        .and_then(|app| NSBundle::bundleWithPath(&NSString::from_str(&app.to_string_lossy())))
        .and_then(|bundle| {
            // macOS would pick the app's localization by the server bundle's, which declares none, so English.
            let language = NSBundle::preferredLocalizationsFromArray_forPreferences(
                &bundle.localizations(),
                Some(&objc2_foundation::NSLocale::preferredLanguages()),
            )
            .firstObject();
            bundle.pathForResource_ofType_inDirectory_forLocalization(
                Some(&NSString::from_str("Localizable")),
                Some(&NSString::from_str("strings")),
                None,
                language.as_deref(),
            )
        })
        .and_then(|path| {
            NSString::stringWithContentsOfFile_encoding_error(&path, objc2_foundation::NSUTF8StringEncoding).ok()
        })
        .map(|text| text.to_string())
        .unwrap_or_default()
}

fn main() {
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    ide_core::identity::set_identity(identity());
    splat_i18n::install(&localized_strings());
    if let Some(home) = std::env::var_os(ide_server::HOME_VAR) {
        ide_core::paths::set_home(home.into());
    }
    let listening = match ide_server::endpoint().listen() {
        Ok(listening) => listening,
        // Another server of this data folder runs; this one has nothing to do.
        Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => return,
        Err(error) => {
            ide_core::diag::report("server", format!("cannot listen: {error}"));
            return;
        }
    };
    // Only the server that holds the socket's lock gets here, so the folder is its own; the app keeps another.
    ide_server::keep_data_private();
    ide_server::end_what_a_crash_left();
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let hub = Hub::new(ide_product::VERSION, |ending| {
        ide_core::main_thread::main_soon(move || end(ending));
    });
    hub.keep_tabs(ide_server::state_file());
    ide_server::tools::start(&hub, false);
    // A self-test's server stands for one on another machine, which keeps the accounts itself.
    if std::env::var_os(ide_server::HOME_VAR).is_some() {
        ide_server::serve_alone(&hub);
    }
    ide_server::keep_automations(&hub, &ide_server::state_file());
    let icloud = cloud::ServerCloud::new();
    let pushes = icloud.register(mtm);
    if icloud.cloud().is_some() {
        let reported = icloud.clone();
        hub.report_cloud(move || reported.status().info());
    }
    let slot = bridge::start(&hub, &icloud);
    if slot.is_none() {
        bridge::name_only(&hub);
    }
    let factory = server_factory::start(&hub, Arc::new(Posted), mtm);
    let host = Rc::new(Server {
        hub: Arc::clone(&hub),
        menu: RefCell::new(None),
        _icloud: icloud,
        _pushes: pushes,
        _slot: slot,
        factory,
    });
    let menu = MenuBar::new(mtm, host.clone());
    *host.menu.borrow_mut() = Some(menu);
    ide_server::end_when_idle_in_selftests(&hub);
    watch_clients(&hub, &host, mtm);
    if let Err(error) = ide_server::serve(listening, Arc::clone(&hub)) {
        ide_core::diag::report("server", format!("cannot serve: {error}"));
        return;
    }
    hub.network().start(&hub);
    hub.set_notifier(Arc::new(Posted));
    app.run();
}

/// Posts the server's notices of finished and waiting agents as macOS notifications of the server app.
struct Posted;

impl ide_agent_host::notify::Notifier for Posted {
    fn post(&self, notice: &ide_agent_host::notify::Notice) {
        let message = ide_ui_common::notify::Message {
            title: notice.title.clone(),
            subtitle: String::new(),
            body: notice.body.clone(),
        };
        let key = notice.key.clone();
        ide_core::main_thread::main_soon(move || ide_ui_common::notify::post(&key, &message));
    }
}

/// The identity of the app this server belongs to: the release's for `app.dango.server`, the debug build's for
/// `app.dango.server.debug`, so each build's server keeps to that build's data.
fn identity() -> ide_core::identity::Identity {
    let own = NSBundle::mainBundle()
        .bundleIdentifier()
        .map(|id| id.to_string())
        .unwrap_or_default();
    let variant = own.strip_prefix(ide_product::SERVER_BUNDLE_ID).unwrap_or_default();
    let bundle_id =
        std::env::var(ide_server::BUNDLE_ID_VAR).unwrap_or_else(|_| format!("{}{variant}", ide_product::BUNDLE_ID));
    ide_core::identity::Identity {
        name: ide_product::NAME.into(),
        version: ide_product::VERSION.into(),
        bundle_id,
        project_dir: ide_product::PROJECT_DIR.into(),
        previous_project_dirs: ide_product::PREVIOUS_PROJECT_DIRS
            .iter()
            .map(|dir| (*dir).to_string())
            .collect(),
        command: ide_product::COMMAND.into(),
        url_scheme: ide_product::URL_SCHEME.into(),
    }
}

/// Ends the process on the main thread; a restart first starts the server app anew, which waits for this one's lock.
fn end(ending: Ending) {
    if ending == Ending::Restart
        && let Ok(program) = std::env::current_exe()
    {
        let started = std::process::Command::new(program)
            .stdin(std::process::Stdio::null())
            .spawn();
        if let Err(error) = started {
            ide_core::diag::report("restarting the server", error);
        }
    }
    std::process::exit(0);
}

fn watch_clients(hub: &Arc<Hub>, host: &Rc<Server>, mtm: MainThreadMarker) {
    let server = Arc::new(MainThreadBound::new(Rc::downgrade(host), mtm));
    hub.on_clients(move || {
        let server = Arc::clone(&server);
        ide_core::main_thread::main_soon(move || {
            let Some(mtm) = ide_core::main_thread::marker() else {
                return;
            };
            if let Some(server) = server.get(mtm).upgrade()
                && let Some(menu) = server.menu.borrow().as_ref()
            {
                menu.refresh();
            }
        });
    });
}

struct Server {
    hub: Arc<Hub>,
    menu: RefCell<Option<MenuBar>>,
    _icloud: cloud::ServerCloud,
    _pushes: Option<objc2::rc::Retained<cloud::PushDelegate>>,
    /// Keeps the instance prefix the iPhone bridge writes under.
    _slot: Option<ide_cloud::InstanceSlot>,
    factory: Rc<ide_server::factory::runtime::ServerFactory>,
}

impl Server {
    /// The app this server lies in, around `Contents/Library/LoginItems/<name> Server.app`.
    fn app_bundle() -> Option<PathBuf> {
        let own = PathBuf::from(NSBundle::mainBundle().bundlePath().to_string());
        own.ancestors()
            .nth(4)
            .filter(|app| app.extension().is_some_and(|ext| ext == "app"))
            .map(PathBuf::from)
    }

    fn open(url: &NSURL) {
        let _ = NSWorkspace::sharedWorkspace().openURL(url);
    }
}

impl Host for Server {
    fn app_name(&self) -> String {
        ide_product::NAME.to_string()
    }

    fn state(&self) -> String {
        let clients = self.hub.clients().len();
        match clients {
            0 => t("Läuft, kein Fenster verbunden").to_string(),
            1 => t("Läuft, 1 Verbindung").to_string(),
            n => tf("Läuft, {} Verbindungen", &[&n.to_string()]),
        }
    }

    fn open_app(&self) {
        if let Some(app) = Server::app_bundle() {
            Server::open(&NSURL::fileURLWithPath(&NSString::from_str(&app.to_string_lossy())));
        }
    }

    fn open_settings(&self) {
        let scheme = ide_core::identity::identity().url_scheme.clone();
        let (Some(app), Some(url)) = (
            Server::app_bundle(),
            NSURL::URLWithString(&NSString::from_str(&format!("{scheme}://settings/server"))),
        ) else {
            return;
        };
        let app = NSURL::fileURLWithPath(&NSString::from_str(&app.to_string_lossy()));
        // The URL goes to this server's own app, whatever build claims the scheme in Launch Services.
        NSWorkspace::sharedWorkspace().openURLs_withApplicationAtURL_configuration_completionHandler(
            &objc2_foundation::NSArray::from_retained_slice(&[url]),
            &app,
            &objc2_app_kit::NSWorkspaceOpenConfiguration::configuration(),
            None,
        );
    }

    fn running(&self) -> ide_ui_server::Running {
        let mut running = self.hub.running_work();
        running.add(Some(self.factory.running()));
        ide_ui_server::Running {
            names: running.names,
            unknown: running.unknown,
        }
    }

    fn restart(&self) {
        self.factory.quit();
        self.hub.end(Ending::Restart);
    }

    fn quit(&self) {
        self.factory.quit();
        self.hub.end(Ending::Quit);
    }
}
