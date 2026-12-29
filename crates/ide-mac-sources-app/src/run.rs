//! Getting ready, in this order: who this is, the hull, and only then the service.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use dispatch2::MainThreadBound;
use ide_core::LockRepairing;
use ide_core::identity::Identity;
use ide_core::main_thread::{main_after, main_soon, marker};
use ide_mac_sources::desk::Desk;
use ide_mac_sources::messages::Files;
use ide_mac_sources::wire::{Answer, Refused, Request};
use ide_mac_sources::{Helper, signed};
use ide_mac_sources_app::apple::Frameworks;
use ide_mac_sources_app::link::{Listening, Service};
use ide_mac_sources_app::window::Chooser;
use ide_mac_sources_app::{caller, hull};
use ide_product::{BUNDLE_ID, SOURCES_BUNDLE_ID};
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use objc2_foundation::{NSBundle, NSLocale, NSString, NSUTF8StringEncoding};

/// How long the program stays without a question; launchd starts it again for the next.
const REST: Duration = Duration::from_mins(10);

type Window = OnceLock<MainThreadBound<Retained<Chooser>>>;

pub(crate) fn run() -> std::io::Result<()> {
    let other = |why: &str| std::io::Error::other(why.to_owned());
    let mtm = marker().ok_or_else(|| other("not on the main thread"))?;
    let own = NSBundle::mainBundle()
        .bundleIdentifier()
        .map(|id| id.to_string())
        .unwrap_or_default();
    let variant = signed::variant(&own, SOURCES_BUNDLE_ID)
        .ok_or_else(|| other("not in its bundle"))?
        .to_owned();
    // Not `HOME`, which whoever starts a program sets as they like.
    let home = ide_core::shell_env::account_home().ok_or_else(|| other("no home folder"))?;
    ide_core::identity::set_identity(identity(own.clone()));
    ide_core::paths::set_home(home.clone());
    splat_i18n::install(&localized_strings());
    let data = ide_core::paths::data_dir();
    let server = identity(format!("{BUNDLE_ID}{variant}")).data_dir(&home);
    let endpoint = ide_wire::Endpoint::of_data(&server);
    let places = hull::Places {
        home: home.clone(),
        data: data.clone(),
        bundle: PathBuf::from(NSBundle::mainBundle().bundlePath().to_string()),
        scratch: ide_process::sandbox::user_temp_dir()
            .parent()
            .map(PathBuf::from)
            .into_iter()
            .collect(),
        socket: endpoint.socket(),
        identifier: own,
    };
    hull::enter(&places.profile()?)?;
    let window: Arc<Window> = Arc::default();
    let shown = window.clone();
    let desk = Arc::new(Desk::new(
        Files::of_home(&home),
        Arc::new(ide_secrets::Protected::of_app()),
        Arc::new(Frameworks),
        &data,
        Box::new(move || {
            let window = shown.clone();
            main_soon(move || {
                if let (Some(mtm), Some(window)) = (marker(), window.get()) {
                    window.get(mtm).show();
                }
            });
        }),
    ));
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    window.get_or_init(|| MainThreadBound::new(Chooser::new(mtm, desk.clone()), mtm));
    let awake = Arc::new(Awake {
        desk,
        since: Mutex::new(Instant::now()),
    });
    rest(&awake, &window);
    let asked = variant.clone();
    let service = Service {
        requirement: signed::server(&variant),
        may: Box::new(move |pid| caller::is_the_server(pid, &caller::facts(pid, &endpoint), &asked)),
        helper: awake,
    };
    let _listening = Listening::on(&signed::service(&variant), service).ok_or_else(|| other("no service"))?;
    app.run();
    Ok(())
}

/// The desk with the time of the last question.
struct Awake {
    desk: Arc<Desk>,
    since: Mutex<Instant>,
}

impl Awake {
    fn touch(&self) {
        *self.since.lock_repairing("the last question", |_| {}) = Instant::now();
    }
}

impl Helper for Awake {
    fn ask(&self, request: &Request) -> Result<Answer, Refused> {
        self.touch();
        let answer = self.desk.ask(request);
        self.touch();
        answer
    }
}

/// Ends the program once nobody has asked for a while and its window is closed.
fn rest(awake: &Arc<Awake>, window: &Arc<Window>) {
    let (awake, window) = (awake.clone(), window.clone());
    main_after(REST, move || {
        let since = awake.since.lock_repairing("the last question", |_| {}).elapsed();
        let open = marker().is_some_and(|mtm| window.get().is_some_and(|window| window.get(mtm).is_shown()));
        if since >= REST && !open {
            std::process::exit(0);
        }
        rest(&awake, &window);
    });
}

fn identity(bundle_id: String) -> Identity {
    Identity {
        name: ide_product::SOURCES_NAME.into(),
        version: ide_product::VERSION.into(),
        bundle_id,
        project_dir: ide_product::PROJECT_DIR.into(),
        previous_project_dirs: Vec::new(),
        command: ide_product::COMMAND.into(),
        url_scheme: ide_product::URL_SCHEME.into(),
    }
}

/// The texts of the app around this program, `Contents/Helpers/<name>.app` in it.
fn localized_strings() -> String {
    let own = PathBuf::from(NSBundle::mainBundle().bundlePath().to_string());
    let app = own
        .ancestors()
        .nth(3)
        .filter(|app| app.extension().is_some_and(|ext| ext == "app"));
    app.and_then(|app| NSBundle::bundleWithPath(&NSString::from_str(&app.to_string_lossy())))
        .and_then(|bundle| {
            // macOS would pick the app's localization by this program's bundle, which has few of its own.
            let language = NSBundle::preferredLocalizationsFromArray_forPreferences(
                &bundle.localizations(),
                Some(&NSLocale::preferredLanguages()),
            )
            .firstObject();
            bundle.pathForResource_ofType_inDirectory_forLocalization(
                Some(&NSString::from_str("Localizable")),
                Some(&NSString::from_str("strings")),
                None,
                language.as_deref(),
            )
        })
        .and_then(|path| NSString::stringWithContentsOfFile_encoding_error(&path, NSUTF8StringEncoding).ok())
        .map(|text| text.to_string())
        .unwrap_or_default()
}
