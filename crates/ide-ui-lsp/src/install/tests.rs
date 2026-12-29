use std::cell::RefCell;
use std::rc::Rc;

use ide_lsp::{Cancel, NotFound, Server, Status};
use ide_process::Supervisor;
use splat_i18n::tf;

use super::*;
use crate::asked::install;
use crate::held::status;
use crate::servers::workspace_or_new;
use crate::standing::slot_status;

const TAPLO: Install = Install::Tool(Tool::Taplo);

fn slot_of(language: Language, state: State) -> Slot {
    Slot {
        id: 1,
        language,
        root: std::env::temp_dir(),
        state: RefCell::new(state),
        progress: RefCell::default(),
        settling: std::cell::Cell::default(),
        #[cfg(feature = "selftest")]
        progress_at: std::cell::Cell::new(None),
        message: RefCell::new(None),
        hold: std::cell::Cell::new(ide_lsp::agent::Hold::default()),
        timer: std::cell::Cell::new(false),
    }
}

fn slot(state: State) -> Slot {
    slot_of(Language::Go, state)
}

fn missing_taplo() -> State {
    State::Missing(NotFound {
        language: Language::Toml,
        program: "taplo".into(),
        install: Some(TAPLO),
        missing: None,
        hint: None,
        in_copy: false,
    })
}

#[test]
fn the_status_bar_offers_what_fits_where_the_server_stands() {
    let state = LspState::default();
    let finding = slot_status(&state, &slot(State::Finding(Cancel::new())));
    assert_eq!(
        finding,
        (tf("Suche Sprachserver für {} …", &["Go"]), status::Action::None)
    );
    let installing = slot(State::Installing(TAPLO));
    state
        .installs
        .borrow_mut()
        .begin(TAPLO, Path::new("/p"), Trigger::Opened);
    state.installs.borrow_mut().progressed(
        TAPLO,
        Progress::Bytes {
            done: 1,
            total: Some(2),
        },
    );
    assert_eq!(
        slot_status(&state, &installing),
        (
            tf("Installation: lade herunter … {} %", &["50"]),
            status::Action::Cancel
        )
    );
    let failed = slot_status(&state, &slot(State::Failed("no disk".into())));
    assert_eq!(failed, ("no disk".to_string(), status::Action::Retry));
    let failed = slot_status(&state, &slot(State::InstallFailed(TAPLO, "offline".into())));
    assert_eq!(
        failed,
        (
            tf("Installation fehlgeschlagen: {}", &["offline"]),
            status::Action::Retry
        )
    );
}

#[test]
fn every_window_that_waits_for_a_tool_follows_its_one_installation() {
    let state = LspState::default();
    for folder in ["/a", "/b"] {
        let workspace = workspace_or_new(&state, Path::new(folder));
        let slot = Rc::new(slot_of(Language::Toml, missing_taplo()));
        workspace.slots.borrow_mut().push(slot);
    }
    let other = Rc::new(slot(State::Installing(ide_lsp::VTSLS)));
    workspace_or_new(&state, Path::new("/b"))
        .slots
        .borrow_mut()
        .push(other.clone());
    let follow_all = |standing: &Standing| {
        slots(&state)
            .iter()
            .filter(|(_, slot)| follow(slot, TAPLO, standing))
            .count()
    };
    assert_eq!(follow_all(&Standing::Running(None)), 2);
    let waiting = |check: fn(&State) -> bool| {
        slots(&state)
            .iter()
            .filter(|(_, slot)| check(&slot.state.borrow()))
            .count()
    };
    assert_eq!(waiting(|state| matches!(state, State::Installing(TAPLO))), 2);
    assert_eq!(follow_all(&Standing::Failed("offline".into())), 2);
    assert_eq!(
        waiting(|state| matches!(state, State::InstallFailed(TAPLO, why) if why == "offline")),
        2
    );
    assert!(matches!(&*other.state.borrow(), State::Installing(own) if *own == ide_lsp::VTSLS));
}

#[test]
fn only_a_missing_server_the_app_can_install_is_installed() {
    let uninstallable = slot(State::Missing(NotFound {
        language: Language::Swift,
        program: "sourcekit-lsp".into(),
        install: None,
        missing: None,
        hint: Some("xcode-select --install"),
        in_copy: false,
    }));
    let state = LspState::default();
    assert_eq!(
        slot_status(&state, &uninstallable),
        (
            tf(
                "{} fehlt – installieren mit „{}“",
                &["sourcekit-lsp", "xcode-select --install"]
            ),
            status::Action::None
        )
    );
    install(&state, None, &uninstallable);
    assert!(
        matches!(&*uninstallable.state.borrow(), State::Missing(_)),
        "nothing to install"
    );
    let failed = slot(State::Failed("no disk".into()));
    install(&state, None, &failed);
    assert!(matches!(&*failed.state.borrow(), State::Failed(_)));
    assert_eq!(missing(&failed), None);
}

fn server(program: &str, args: &[&str]) -> Server {
    let mut config = ide_lsp::ServerConfig::new("stub", Path::new(program), &std::env::temp_dir(), vec![]);
    config.args = args.iter().map(ToString::to_string).collect();
    config.restart.max_restarts = 0;
    config.stop_grace = std::time::Duration::from_millis(100);
    Server::start(&Supervisor::new(), config, |_| {}).unwrap()
}

#[test]
fn a_server_that_did_not_answer_yet_starts_and_one_that_crashed_can_be_restarted() {
    let state = LspState::default();
    let wait = std::time::Duration::from_secs(10);
    let silent = server("/bin/sleep", &["30"]);
    let starting = slot(State::Running(silent.clone()));
    assert_eq!(
        slot_status(&state, &starting),
        (tf("{} startet …", &["stub"]), status::Action::None)
    );
    silent.stop();
    assert!(silent.wait_for(wait, |s| s == Status::Stopped));
    assert_eq!(
        slot_status(&state, &starting),
        (tf("{} ist beendet", &["stub"]), status::Action::Restart)
    );
    let crashing = server("/usr/bin/false", &[]);
    assert!(crashing.wait_for(wait, |s| s == Status::Failed));
    let failed = slot_status(&state, &slot(State::Running(crashing)));
    assert_eq!(
        failed,
        (tf("{} ist wiederholt abgestürzt", &["stub"]), status::Action::Restart)
    );
}
