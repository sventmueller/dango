//! Getting ready, in this order: who this is, the hull, and only then the service.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use dispatch2::MainThreadBound;
use ide_core::LockRepairing;
use ide_core::main_thread::{main_after, main_soon, marker};
use ide_mac_helper::link::{Listening, Service};
use ide_mac_helper::{bundle, caller, hull, signed};
use ide_mac_sources::Helper;
use ide_mac_sources::desk::Desk;
use ide_mac_sources::messages::Files;
use ide_mac_sources::wire::{Answer, Refused, Request};
use ide_mac_sources_app::apple::Frameworks;
use ide_mac_sources_app::link::answering;
use ide_mac_sources_app::window::Chooser;
use ide_product::{SOURCES_BUNDLE_ID, SOURCES_NAME};
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

/// How long the program stays without a question; launchd starts it again for the next.
const REST: Duration = Duration::from_mins(10);

type Window = OnceLock<MainThreadBound<Retained<Chooser>>>;

pub(crate) fn run() -> std::io::Result<()> {
    let other = |why: &str| std::io::Error::other(why.to_owned());
    let mtm = marker().ok_or_else(|| other("not on the main thread"))?;
    let own = bundle::identifier();
    let variant = signed::variant(&own, SOURCES_BUNDLE_ID)
        .ok_or_else(|| other("not in its bundle"))?
        .to_owned();
    // Not `HOME`, which whoever starts a program sets as they like.
    let home = ide_core::shell_env::account_home().ok_or_else(|| other("no home folder"))?;
    ide_core::identity::set_identity(bundle::identity(SOURCES_NAME, own.clone()));
    ide_core::paths::set_home(home.clone());
    splat_i18n::install(&bundle::localized_strings());
    let data = ide_core::paths::data_dir();
    let endpoint = bundle::endpoint(&variant, &home);
    let places = hull::Places {
        home: home.clone(),
        data: data.clone(),
        bundle: bundle::path(),
        scratch: ide_process::sandbox::user_temp_dir()
            .parent()
            .map(PathBuf::from)
            .into_iter()
            .collect(),
        socket: endpoint.socket(),
        identifier: own,
        reads: ide_mac_sources_app::READS,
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
        answer: answering(awake),
    };
    let _listening =
        Listening::on(&signed::service(SOURCES_BUNDLE_ID, &variant), service).ok_or_else(|| other("no service"))?;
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
