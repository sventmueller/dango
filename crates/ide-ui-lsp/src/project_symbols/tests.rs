use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use ide_lsp::Cancel;
use ide_process::Supervisor;

use super::*;
use crate::held::servers::{Follow, Slot};
use crate::servers::next_id;
use ide_lsp::agent::Hold;

/// Hears of servers without doing anything.
struct Deaf;

impl Follow for Deaf {
    fn loading(&self, _extension: ide_extensions::ExtensionId, _server: String, _status: ide_extension_host::Status) {}

    fn asked(&self, _request: ide_extension_host::Request) {}

    fn taught(
        &self,
        _folder: PathBuf,
        _server: std::sync::Arc<ide_lsp::PackagedServer>,
        _extra: Option<crate::held::packaged::Extra>,
    ) {
    }

    fn stopped(&self, _extension: ide_extensions::ExtensionId) {}

    fn reported(&self, _folder: PathBuf, _id: u64, _event: ide_lsp::Event) {}

    fn found(&self, _folder: &Path, _id: u64, _found: Result<ide_lsp::ServerConfig, crate::held::servers::Absent>) {}
}

fn planned(language: Language, root: &str) -> Planned {
    Planned {
        language,
        root: PathBuf::from(root),
        seeds: vec![],
    }
}

fn lease_with(plan: Plan) -> Lease {
    Lease {
        plan,
        follower: std::sync::Arc::new(Deaf),
        queue: VecDeque::new(),
        starting: vec![],
        slots: vec![],
        last: Instant::now(),
        generation: 0,
        tickets: vec![],
        waiting: 0,
        found: vec![],
        query: String::new(),
        prefer: None,
        answer: None,
        seeded: vec![],
        seeding: vec![],
    }
}

fn put(state: &LspState, folder: &Path, lease: Lease) {
    state
        .server_leases
        .leases
        .borrow_mut()
        .insert(folder.to_path_buf(), lease);
}

fn with_lease<T>(state: &LspState, folder: &Path, f: impl FnOnce(&mut Lease) -> T) -> T {
    let mut leases = state.server_leases.leases.borrow_mut();
    f(leases.get_mut(folder).unwrap())
}

fn add_slot(state: &LspState, folder: &Path, language: Language, root: &str, server: State) -> Rc<Slot> {
    let slot = Rc::new(Slot {
        id: next_id(state),
        language,
        root: PathBuf::from(root),
        state: RefCell::new(server),
        progress: RefCell::new(BTreeMap::new()),
        settling: Cell::default(),
        #[cfg(feature = "selftest")]
        progress_at: Cell::new(None),
        message: RefCell::new(None),
        hold: Cell::new(Hold::default()),
        timer: Cell::new(false),
    });
    workspace_or_new(state, folder).slots.borrow_mut().push(slot.clone());
    slot
}

/// Every answer the search hands its listener, as the number of symbols, whether it indexes and whether untrusted.
type Heard = Rc<RefCell<Vec<(usize, bool, bool)>>>;

fn listen(state: &LspState, folder: &Path) -> Heard {
    let heard: Heard = Rc::default();
    let into = heard.clone();
    with_lease(state, folder, |lease| {
        lease.answer = Some(Rc::new(move |answer: SymbolAnswer| {
            into.borrow_mut()
                .push((answer.symbols.len(), answer.indexing, answer.untrusted));
        }));
    });
    heard
}

fn sleeping_server() -> Server {
    let mut config = ide_lsp::ServerConfig::new("stub", Path::new("/bin/sleep"), &std::env::temp_dir(), vec![]);
    config.args = vec!["30".into()];
    config.restart.max_restarts = 0;
    config.stop_grace = std::time::Duration::from_millis(100);
    Server::start(&Supervisor::new(), config, |_| {}).unwrap()
}

#[test]
fn a_server_that_already_runs_for_an_editor_is_taken_instead_of_started() {
    let plan = [planned(Language::Go, "/p"), planned(Language::TypeScript, "/p/web")];
    let running = [
        (7, Language::Go, PathBuf::from("/p")),
        (8, Language::TypeScript, PathBuf::from("/p")),
    ];
    assert_eq!(
        needed(&plan, &running),
        (vec![7], vec![(Language::TypeScript, PathBuf::from("/p/web"))])
    );
}

#[test]
fn renewing_takes_running_slots_queues_missing_servers_and_leases_them_once() {
    let state = LspState::default();
    let folder = Path::new("/p");
    let go = add_slot(&state, folder, Language::Go, "/p", State::Failed("x".into()));
    let mut lease = lease_with(Plan::Ready(vec![
        planned(Language::Go, "/p"),
        planned(Language::TypeScript, "/p/web"),
    ]));
    lease.slots = vec![999];
    put(&state, folder, lease);
    let now = Instant::now();
    renew(&state, folder, now);
    renew(&state, folder, now);
    with_lease(&state, folder, |lease| {
        assert_eq!(lease.slots, vec![go.id], "the slot that is gone is dropped");
        assert_eq!(
            lease.queue,
            VecDeque::from([(Language::TypeScript, PathBuf::from("/p/web"))])
        );
    });
    assert!(go.hold.get().leased(now));
    assert!(go.timer.get(), "a look at the slot's end is pending");
}

#[test]
fn renewing_waits_for_the_survey_and_ignores_a_folder_without_search() {
    let state = LspState::default();
    let folder = Path::new("/p");
    renew(&state, folder, Instant::now());
    add_slot(&state, folder, Language::Go, "/p", State::Finding(Cancel::new()));
    put(&state, folder, lease_with(Plan::Surveying));
    renew(&state, folder, Instant::now());
    with_lease(&state, folder, |lease| {
        assert!(lease.slots.is_empty());
        assert!(lease.queue.is_empty());
    });
}

#[test]
fn pumping_forgets_slots_that_are_gone_or_done_starting() {
    let state = LspState::default();
    let folder = Path::new("/p");
    let finding = add_slot(&state, folder, Language::Go, "/p", State::Finding(Cancel::new()));
    let failed = add_slot(&state, folder, Language::Rust, "/p", State::Failed("x".into()));
    let mut lease = lease_with(Plan::Ready(vec![]));
    lease.starting = vec![finding.id, failed.id, 77];
    lease.slots = vec![finding.id, failed.id, 77];
    put(&state, folder, lease);
    pump(&state, folder);
    with_lease(&state, folder, |lease| {
        assert_eq!(lease.starting, vec![finding.id]);
        assert_eq!(lease.slots, vec![finding.id, failed.id]);
    });
    pump(&state, Path::new("/elsewhere"));
}

#[test]
fn a_slot_is_starting_until_it_runs_or_gives_up() {
    assert!(starting(&State::Finding(Cancel::new())));
    assert!(!starting(&State::Failed("x".into())));
    assert!(!starting(&State::Installing(ide_lsp::VTSLS)));
    let missing = ide_lsp::NotFound {
        language: Language::Go,
        program: "gopls".into(),
        install: None,
        missing: None,
        hint: None,
        in_copy: false,
    };
    assert!(!starting(&State::Missing(missing)));
    let server = sleeping_server();
    assert!(starting(&State::Running(server.clone())), "it has not answered yet");
    server.stop();
}

#[test]
fn the_search_indexes_while_surveying_queuing_seeding_or_finding_servers() {
    let state = LspState::default();
    let folder = Path::new("/p");
    let mut lease = lease_with(Plan::Surveying);
    assert!(indexing(&state, &lease, folder));
    lease.plan = Plan::Ready(vec![]);
    assert!(!indexing(&state, &lease, folder));
    lease.queue.push_back((Language::Go, PathBuf::from("/p")));
    assert!(indexing(&state, &lease, folder));
    lease.queue.clear();
    lease.seeding.push(3);
    assert!(indexing(&state, &lease, folder));
    lease.seeding.clear();
    let failed = add_slot(&state, folder, Language::Go, "/p", State::Failed("x".into()));
    lease.slots.push(failed.id);
    assert!(!indexing(&state, &lease, folder));
    let finding = add_slot(&state, folder, Language::Rust, "/p", State::Finding(Cancel::new()));
    lease.slots.push(finding.id);
    assert!(indexing(&state, &lease, folder));
}

#[test]
fn without_a_query_the_search_answers_at_once() {
    let state = LspState::default();
    let folder = Path::new("/p");
    put(&state, folder, lease_with(Plan::Surveying));
    let heard = listen(&state, folder);
    ask(&state, folder);
    assert_eq!(*heard.borrow(), vec![(0, true, false)], "the survey still runs");
    surveyed(&state, folder, vec![]);
    assert_eq!(heard.borrow().last(), Some(&(0, false, false)));
    with_lease(&state, folder, |lease| assert!(matches!(lease.plan, Plan::Ready(_))));
}

#[test]
fn a_query_without_running_servers_waits_for_no_answer() {
    let state = LspState::default();
    let folder = Path::new("/p");
    let failed = add_slot(&state, folder, Language::Go, "/p", State::Failed("x".into()));
    let mut lease = lease_with(Plan::Ready(vec![planned(Language::Go, "/p")]));
    lease.query = "main".into();
    lease.waiting = 4;
    lease.slots = vec![failed.id];
    put(&state, folder, lease);
    let heard = listen(&state, folder);
    ask(&state, folder);
    with_lease(&state, folder, |lease| {
        assert_eq!(lease.waiting, 0);
        assert!(lease.tickets.is_empty());
        assert!(lease.seeding.is_empty());
    });
    assert_eq!(*heard.borrow(), vec![(0, false, false)]);
}

#[test]
fn asking_for_a_folder_without_search_hands_nothing_to_anyone() {
    let state = LspState::default();
    ask(&state, Path::new("/nowhere"));
    deliver(&state, Path::new("/nowhere"));
    let_go(&state.server_leases, Path::new("/nowhere"), false);
    forget(&state.server_leases, Path::new("/nowhere"));
}

#[test]
fn files_opened_for_the_search_are_kept_while_it_listens_and_closed_when_it_ends() {
    let state = LspState::default();
    let folder = Path::new("/p");
    let server = sleeping_server();
    let mut lease = lease_with(Plan::Ready(vec![]));
    lease.seeding = vec![5];
    put(&state, folder, lease);
    let heard = listen(&state, folder);
    let opened = |slot| Opened {
        slot,
        server: server.clone(),
        paths: vec![],
    };
    ask_after(&state, folder, Some(opened(5)));
    with_lease(&state, folder, |lease| {
        assert!(lease.seeding.is_empty());
        assert_eq!(lease.seeded.len(), 1);
    });
    assert_eq!(heard.borrow().len(), 1);
    let_go(&state.server_leases, folder, false);
    with_lease(&state, folder, |lease| {
        assert!(lease.answer.is_none());
        assert!(lease.seeded.is_empty());
    });
    ask_after(&state, folder, Some(opened(6)));
    with_lease(&state, folder, |lease| {
        assert!(
            lease.seeded.is_empty(),
            "files opened after the search ended close at once"
        );
    });
    assert_eq!(heard.borrow().len(), 1, "nobody listens any more");
    forget(&state.server_leases, folder);
    assert!(state.server_leases.leases.borrow().get(folder).is_none());
    server.stop();
}

#[test]
fn only_the_planned_server_of_a_language_and_root_gets_seeds() {
    let seeds = vec![(PathBuf::from("/p/web/index.ts"), "typescript".to_string())];
    let plan = Plan::Ready(vec![Planned {
        language: Language::TypeScript,
        root: PathBuf::from("/p/web"),
        seeds: seeds.clone(),
    }]);
    assert_eq!(planned_seeds(&plan, &Language::TypeScript, Path::new("/p/web")), seeds);
    assert!(planned_seeds(&plan, &Language::TypeScript, Path::new("/p")).is_empty());
    assert!(planned_seeds(&plan, &Language::Go, Path::new("/p/web")).is_empty());
    assert!(planned_seeds(&Plan::Surveying, &Language::TypeScript, Path::new("/p/web")).is_empty());
}
