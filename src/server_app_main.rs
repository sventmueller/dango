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
    // Before anything else, as in its hull there is nothing but the project.
    if std::env::args().nth(1).as_deref() == Some(ide_server::LIMITED_FILES) {
        if let Err(error) = ide_server::serve_limited_files() {
            eprintln!("{error}");
        }
        return;
    }
    let args: Vec<String> = std::env::args().collect();
    if let [_, command, rest @ ..] = args.as_slice()
        && command == ide_server::logins::COMMAND
    {
        let code = ide_server::logins::sign_in(rest).unwrap_or_else(|error| {
            eprintln!("{error}");
            1
        });
        std::process::exit(code);
    }
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    ide_core::identity::set_identity(identity());
    splat_i18n::install(&localized_strings());
    if let Some(home) = std::env::var_os(ide_server::HOME_VAR) {
        ide_core::paths::set_home(home.into());
    }
    let listening = match ide_server::listen(&ide_server::endpoint()) {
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
    ide_server::keep_central(&hub, &ide_server::state_file());
    ide_server::tools::start(&hub, false);
    // A self-test's server stands for one on another machine, which keeps the accounts itself.
    if std::env::var_os(ide_server::HOME_VAR).is_some() {
        ide_server::serve_alone(&hub);
    }
    ide_server::keep_connectors(&hub, &ide_server::state_file());
    ide_server::keep_automations(&hub, &ide_server::state_file());
    ide_server::keep_servers(&hub, &ide_server::state_file());
    keep_mac_sources(&hub);
    keep_mac_control(&hub);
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
    hub.set_notifier(Arc::new(Posted));
    let factory = server_factory::start(&hub, hub.notices(), mtm);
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
    app.run();
}

/// Posts the server's notices, such as those of waiting agents, as macOS notifications of the server app.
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

/// The part of this server's bundle id behind the product's own: empty for the release, `.debug` for the debug build.
fn variant() -> String {
    let own = NSBundle::mainBundle().bundleIdentifier();
    let own = own.map(|id| id.to_string()).unwrap_or_default();
    own.strip_prefix(ide_product::SERVER_BUNDLE_ID)
        .unwrap_or_default()
        .to_owned()
}

/// Lets the central workspace read the Mac's sources; a self-test's server reads artificial ones.
fn keep_mac_sources(hub: &Hub) {
    #[cfg(feature = "selftest")]
    if std::env::var_os(ide_server::HOME_VAR).is_some() {
        use ide_mac_sources::stand_in;
        match stand_in::desk(&ide_core::paths::data_dir().join("mac-sources"), Box::new(|| {})) {
            Ok(desk) => ide_server::keep_stand_in_mac_sources(hub, Arc::new(desk), stand_in::draft()),
            Err(error) => ide_core::diag::report("making up the Mac's sources", error),
        }
        return;
    }
    use ide_mac_helper::signed;
    let (id, variant) = (ide_product::SOURCES_BUNDLE_ID, variant());
    let (service, signature) = (signed::service(id, &variant), signed::requirement(id, &variant));
    let program = ide_mac_sources_app::link::Program::at(&service, &signature);
    if let Some(program) = program {
        ide_server::keep_mac_sources(hub, &ide_server::state_file(), Arc::new(program));
    }
}

/// Lets agents use other apps of the Mac; a self-test's server has artificial ones.
fn keep_mac_control(hub: &Hub) {
    #[cfg(feature = "selftest")]
    if std::env::var_os(ide_server::HOME_VAR).is_some() {
        return ide_server::keep_stand_in_mac_control(hub, Arc::new(ide_mac_control::stand_in::Mac::default()));
    }
    use ide_mac_helper::signed;
    let (id, variant) = (ide_product::CONTROL_BUNDLE_ID, variant());
    let (service, signature) = (signed::service(id, &variant), signed::requirement(id, &variant));
    if let Some(program) = ide_mac_control_app::link::Program::at(&service, &signature) {
        ide_server::keep_mac_control(hub, &ide_server::state_file(), Arc::new(program));
    }
}

/// The identity of the app this server belongs to: the release's for `app.dango.server`, the debug build's for
/// `app.dango.server.debug`, so each build's server keeps to that build's data.
fn identity() -> ide_core::identity::Identity {
    let bundle_id =
        std::env::var(ide_server::BUNDLE_ID_VAR).unwrap_or_else(|_| format!("{}{}", ide_product::BUNDLE_ID, variant()));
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

/// How long macOS may take to open the server app anew, less than the new one waits for this one's lock.
const REOPENING: std::time::Duration = std::time::Duration::from_secs(1);

/// Ends the process on the main thread; a restart first starts the server app anew, which waits for this one's lock.
fn end(ending: Ending) {
    if ending != Ending::Restart {
        std::process::exit(0);
    }
    let is_own = [ide_server::HOME_VAR, ide_server::BUNDLE_ID_VAR]
        .iter()
        .any(|name| std::env::var_os(name).is_some());
    if is_own {
        start_child();
        std::process::exit(0);
    }
    reopen();
    ide_core::main_thread::main_after(REOPENING, || std::process::exit(0));
}

/// Has macOS open the server app anew, so launchd leads the new one: only such a server may read the Mac's sources.
fn reopen() {
    let configuration = objc2_app_kit::NSWorkspaceOpenConfiguration::configuration();
    configuration.setActivates(false);
    configuration.setCreatesNewApplicationInstance(true);
    let opened = block2::RcBlock::new(
        |app: *mut objc2_app_kit::NSRunningApplication, _: *mut objc2_foundation::NSError| {
            ide_ui_common::util::guarded((), || {
                if app.is_null() {
                    ide_core::diag::report("restarting the server", "macOS did not open it");
                    start_child();
                }
                std::process::exit(0);
            })
        },
    );
    NSWorkspace::sharedWorkspace().openApplicationAtURL_configuration_completionHandler(
        &NSBundle::mainBundle().bundleURL(),
        &configuration,
        Some(&opened),
    );
}

fn start_child() {
    let started = std::env::current_exe().and_then(|program| {
        std::process::Command::new(program)
            .stdin(std::process::Stdio::null())
            .spawn()
    });
    if let Err(error) = started {
        ide_core::diag::report("restarting the server", error);
    }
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
