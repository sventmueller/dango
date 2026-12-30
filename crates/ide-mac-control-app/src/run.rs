//! Getting ready, in this order: who this is, the hull, and only then the service.

use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use dispatch2::MainThreadBound;
use ide_core::LockRepairing;
use ide_core::main_thread::{main_after, main_soon, marker};
use ide_mac_control::Helper;
use ide_mac_control::wire::{Answer, Refused, Request};
use ide_mac_control_app::desk::{Desk, rights};
use ide_mac_control_app::link::answering;
use ide_mac_control_app::panel::Panel;
use ide_mac_helper::link::{Listening, Service};
use ide_mac_helper::{bundle, caller, hull, signed};
use ide_product::{CONTROL_BUNDLE_ID, CONTROL_NAME};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

/// How long the program stays without a question; launchd starts it again for the next.
const REST: Duration = Duration::from_mins(10);
/// The same while a right is missing: macOS tells a process of one only as it starts.
const REST_WITHOUT: Duration = Duration::from_secs(2);

type Shown = OnceLock<MainThreadBound<Panel>>;

pub(crate) fn run() -> std::io::Result<()> {
    let other = |why: &str| std::io::Error::other(why.to_owned());
    let mtm = marker().ok_or_else(|| other("not on the main thread"))?;
    let own = bundle::identifier();
    let variant = signed::variant(&own, CONTROL_BUNDLE_ID)
        .ok_or_else(|| other("not in its bundle"))?
        .to_owned();
    // Not `HOME`, which whoever starts a program sets as they like.
    let home = ide_core::shell_env::account_home().ok_or_else(|| other("no home folder"))?;
    ide_core::identity::set_identity(bundle::identity(CONTROL_NAME, own.clone()));
    ide_core::paths::set_home(home.clone());
    splat_i18n::install(&bundle::localized_strings());
    let endpoint = bundle::endpoint(&variant, &home);
    let places = hull::Places {
        home,
        data: ide_core::paths::data_dir(),
        bundle: bundle::path(),
        scratch: ide_process::sandbox::user_temp_dir()
            .parent()
            .map(std::path::PathBuf::from)
            .into_iter()
            .collect(),
        socket: endpoint.socket(),
        identifier: own,
        reads: ide_mac_control_app::READS,
    };
    hull::enter(&places.profile()?)?;
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let panel: Arc<Shown> = Arc::default();
    let shown = panel.clone();
    let desk = Arc::new(Desk::new(Box::new(move |working| {
        let (panel, working) = (shown.clone(), working.clone());
        main_soon(move || {
            if let (Some(mtm), Some(panel)) = (marker(), panel.get()) {
                panel.get(mtm).show(&working);
            }
        });
    })));
    let stopping: Weak<Desk> = Arc::downgrade(&desk);
    let stop = move || {
        if let Some(desk) = stopping.upgrade() {
            desk.stop();
        }
    };
    panel.get_or_init(|| MainThreadBound::new(Panel::new(mtm, stop), mtm));
    let awake = Arc::new(Awake {
        desk,
        since: Mutex::new(Instant::now()),
    });
    rest(&awake);
    let asked = variant.clone();
    let service = Service {
        requirement: signed::server(&variant),
        may: Box::new(move |pid| caller::is_the_server(pid, &caller::facts(pid, &endpoint), &asked)),
        answer: answering(awake),
    };
    let service_name = signed::service(CONTROL_BUNDLE_ID, &variant);
    let _listening = Listening::on(&service_name, service).ok_or_else(|| other("no service"))?;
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

    fn rested(&self) -> Duration {
        self.since.lock_repairing("the last question", |_| {}).elapsed()
    }
}

impl Helper for Awake {
    fn ask(&self, request: &Request) -> Result<Answer, Refused> {
        // The page of the settings asks for the rights all the time, which must not keep the program from starting anew.
        if matches!(request, Request::State {}) {
            return self.desk.ask(request);
        }
        self.touch();
        let answer = self.desk.ask(request);
        self.touch();
        answer
    }
}

/// Ends the program once nobody has asked for a while and no agent is in the middle of something.
fn rest(awake: &Arc<Awake>) {
    let awake = awake.clone();
    main_after(REST_WITHOUT, move || {
        let state = rights();
        let patience = if state.accessibility && (state.screen || awake.desk.remembers()) {
            REST
        } else {
            REST_WITHOUT
        };
        if awake.rested() >= patience && awake.desk.may_end() {
            std::process::exit(0);
        }
        rest(&awake);
    });
}
