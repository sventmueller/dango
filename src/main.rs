//! The app on AppKit: its windows with their editors, panels and tabs, and the start that installs the hosts of the
//! feature crates.
//!
//! Its modules stand in layers, and each names only those before it; `cargo xtask structure` refuses a cycle:
//! 1. `util`, `project`, `environment` and other leaves, which know no app state; `state`, what each part keeps, and
//!    `context`, which holds it all and is generic over the windows.
//! 2. `trust`, `defer`, `agent_accounts`: services over the context.
//! 3. `window`: the windows, and `AppContext`, the context with them. What a window needs of a later layer it asks
//!    through the traits of `window::beyond`.
//! 4. `app_host` and the parts of the app over the windows. The connection comes first, `server_agents` and
//!    `server_link`, then `leitstand`, the panels, `terminal`, `server_tabs`, `companion`, `session`,
//!    `server_workspaces`, `servers`; the connection tells them of itself through `state::servers::HearsServer`.
//! 5. `menu`, `settings_sync`, `data_watch`, `settings`.
//! 6. `host`: answers those traits and the `Host` of every UI crate from the parts.
//! 7. `app`, the delegate that installs the hosts, launches and quits, and this file.

mod about;
mod activity;
mod agent_accounts;
mod agent_tab;
mod app;
mod app_host;
mod automation;
mod browser;
mod central;
mod ci_panel;
mod ci_rules;
mod command_line;
mod companion;
mod companion_probe;
mod connectors;
mod containers_panel;
mod context;
mod data_watch;
mod debug;
mod defer;
mod diag;
#[cfg(feature = "dictation")]
mod dictation;
mod editor;
mod environment;
mod feedback;
mod handed;
mod health;
mod helper_program;
mod host;
mod identity;
mod leitstand;
mod leitstand_ui;
mod linked_servers;
mod look;
mod mac_control;
mod mac_sources;
mod markdown;
mod mcp;
mod memory;
mod menu;
mod navigation;
mod palette;
mod preview;
#[cfg(feature = "selftest")]
mod probe;
mod problems;
mod problems_view;
mod project;
mod quit;
mod remote;
#[cfg(feature = "selftest")]
mod selftest;
mod server_agents;
mod server_link;
mod server_tabs;
mod server_terminal;
mod server_workspaces;
mod servers;
mod session;
mod settings;
mod settings_sync;
mod site_preview;
mod state;
mod tasks;
mod terminal;
mod terminal_views;
mod tests_panel;
mod trust;
mod unchecked;
mod updates;
mod util;
mod window;
mod worktrees;

use objc2::MainThreadMarker;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use objc2_foundation::NSBundle;
use splat_i18n as i18n;

pub(crate) use ide_ui_icons as file_icon;

#[global_allocator]
static ALLOCATOR: ide_core::memory::Allocator = ide_core::memory::Allocator;

fn main() {
    // A remote workspace's stand-ins start the app this way to run an agent program there, its terminals to run their
    // shell there, and ssh as the askpass helper with its question as the only argument.
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some(ide_remote::stand_in::MODE) => std::process::exit(ide_remote::stand_in::run(&args[2..])),
        Some(ide_remote::stand_in::TERMINAL_MODE) => std::process::exit(ide_remote::stand_in::run_terminal(&args[2..])),
        Some(server_terminal::ATTACH_MODE) => std::process::exit(server_terminal::attach(&args[2..])),
        Some(prompt) if std::env::var_os(ide_remote::askpass::SOCKET_VAR).is_some() => {
            std::process::exit(ide_remote::askpass::helper(prompt))
        }
        _ => {}
    }
    let bundle_id = NSBundle::mainBundle().bundleIdentifier().map(|id| id.to_string());
    ide_core::identity::set_identity(identity::of_app(bundle_id));
    // The self-test's ACP agent is this program, started by the self-test with this variable instead of a window.
    #[cfg(feature = "selftest")]
    if let Ok(scenario) = std::env::var("IDE_ACP_TEST_AGENT") {
        ide_acp::test_agent::run(std::io::stdin().lock(), std::io::stdout().lock(), &scenario);
        return;
    }
    // The self-test's Codex app-server is this program too, started with this variable.
    #[cfg(feature = "selftest")]
    if std::env::var_os("IDE_CODEX_TEST_SERVER").is_some() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        std::process::exit(ide_codex::test_server::main(&args));
    }
    // The self-test's OpenCode server is this program too, started with this variable.
    #[cfg(feature = "selftest")]
    if std::env::var_os("IDE_OPENCODE_TEST_SERVER").is_some() {
        let scenario = std::env::var(ide_opencode::test_server::SCENARIO_VARIABLE).unwrap_or_else(|_| "basic".into());
        if std::env::args().any(|a| a == "--version") {
            println!("{}", ide_opencode::test_server::version(&scenario));
            return;
        }
        let log = std::env::var_os(ide_opencode::test_server::LOG_VARIABLE).map(std::path::PathBuf::from);
        ide_opencode::test_server::run(std::io::stdin(), std::io::stdout().lock(), &scenario, log);
        return;
    }
    agent_accounts::settle_default();
    i18n::install(&app::localized_strings());
    ide_core::diag::install(Box::new(|what, detail| diag::report(what, detail)));
    #[cfg(feature = "selftest")]
    selftest::prepare();
    terminal::install();
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info.location().map_or_else(String::new, ToString::to_string);
        let message = ide_core::panic::for_log(ide_core::panic::message(info.payload()));
        diag::report("panic", ide_health::unclean_exit::panic_detail(&location, &message));
        report(info);
    }));
    #[expect(clippy::expect_used, reason = "macOS runs main on the main thread")]
    let mtm = MainThreadMarker::new().expect("the app starts on the main thread");
    preview::start(mtm);
    #[cfg(feature = "selftest")]
    selftest::application::install(mtm);
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    let delegate = app::AppDelegate::new(mtm, after_launch);
    health::watch_main_thread(&delegate.context(), stall_threshold());
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    #[cfg(feature = "dictation")]
    ide_ui_dictation::prepare();
    menu::install(&app, &delegate.context(), ProtocolObject::from_ref(&*delegate), mtm);
    ide_process::leftovers::record(
        ide_process::Supervisor::global(),
        &ide_core::paths::data_dir().join("processes"),
    )
    .keep();
    environment::start();
    companion_probe::start();
    app.run();
}

#[cfg(feature = "selftest")]
use selftest::after_launch;

/// Nothing waits for the end of the launch outside the self-test.
#[cfg(not(feature = "selftest"))]
fn after_launch(_mtm: MainThreadMarker) {}

/// The main thread step from which the stall detector reports.
fn stall_threshold() -> std::time::Duration {
    #[cfg(feature = "selftest")]
    if std::env::var_os("IDE_SELFTEST_HOME").is_some() {
        return selftest::stall_threshold();
    }
    ide_ui_common::util::stall::STALL
}
