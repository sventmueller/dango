use super::*;
use ide_thread::ThreadId;
use std::rc::Rc;

fn state() -> State {
    let thread = Thread::new(ThreadId::new(), "claude", std::path::Path::new("/p"));
    State::new(
        &Agent::Claude,
        Source::Idle,
        Arc::new(thread),
        crate::AgentChoice::default(),
    )
}

fn message(text: &str) -> UserMessage {
    UserMessage {
        text: text.to_string(),
        ..UserMessage::default()
    }
}

/// The app's registry as the tabs reach it.
struct Registered(std::cell::RefCell<ide_session::Registry>);

impl crate::driven::Sessions for Registered {
    fn command(&self, session: ide_session::SessionId, command: ide_session::Command) -> Option<ide_session::Reply> {
        self.0.borrow_mut().get_mut(session).map(|driver| driver.apply(command))
    }

    fn with_local_driver(&self, session: ide_session::SessionId, f: &mut dyn FnMut(&mut ide_session::Driver)) -> bool {
        self.0.borrow_mut().get_mut(session).map(f).is_some()
    }

    fn start(&self, launch: ide_session::Launch) -> Result<ide_session::SessionId, ide_session::LaunchError> {
        self.0.borrow_mut().start(launch, Box::new(ide_session::UserRule))
    }

    fn end(&self, session: ide_session::SessionId) {
        self.0.borrow_mut().remove(session);
    }

    fn intervened(&self, _: ide_session::SessionId) {}

    fn model_switched(&self, _: ide_session::SessionId, _: &str) {}

    fn answered(&self, _: ide_session::SessionId, _: &str) {}
}

/// A session of the tab's own in `sessions`; the scripted one stands in for every path.
fn own_session(sessions: &Rc<dyn crate::driven::Sessions>) -> Source {
    let launch = ide_session::Launch::new(
        ide_session::AgentPath::Scripted(ide_session::Script::new(Vec::new())),
        std::env::temp_dir(),
        Vec::new(),
        ide_session::UserChoices::default(),
    );
    let (driven, _) = crate::driven::Driven::start(sessions, launch).unwrap();
    Source::Session(driven)
}

#[test]
fn starting_again_ends_the_session_the_tab_ran_and_one_a_concurrent_start_left() {
    let wake: Arc<dyn ide_session::Wake> = Arc::new(|_: ide_session::SessionId| {});
    let registry = ide_session::Registry::new(ide_process::Supervisor::new(), wake);
    let registered = Rc::new(Registered(std::cell::RefCell::new(registry)));
    let sessions: Rc<dyn crate::driven::Sessions> = registered.clone();
    let running = || registered.0.borrow().len();
    let mut state = state();
    state.started(own_session(&sessions)).end();
    assert_eq!(running(), 1);
    state.set_problem(Some(Problem::Start("codex asks for a sign-in".into())));
    let before = state.start();
    assert!(
        before.tab_session().is_some(),
        "a retry takes the failed session off the tab"
    );
    before.end();
    assert_eq!(running(), 0);
    state.started(own_session(&sessions)).end();
    state.started(own_session(&sessions)).end();
    assert_eq!(running(), 1, "of two starts at once, one session runs");
    state.failed(Problem::NotFound).end();
    assert_eq!(running(), 0);
}

#[test]
fn model_ids_read_as_people_say_them() {
    assert_eq!(model_name("claude-opus-5-5"), "Opus 5.5");
    assert_eq!(model_name("claude-haiku-5-5[1m]"), "Haiku 5.5");
    assert_eq!(model_name("claude-sonnet-4-5-20250929"), "Sonnet 4.5");
    assert_eq!(model_name("opus"), "Opus");
}

#[test]
fn the_queue_waits_while_the_session_is_not_live() {
    let mut state = state();
    state.queue = vec![message("a"), message("b")];
    assert!(state.next_queued().is_none());
    state.remove_queued(5);
    state.remove_queued(0);
    assert_eq!(state.queue.len(), 1);
    assert_eq!(state.queue[0].text, "b");
}

#[test]
fn a_checkpoint_keys_the_message_it_was_taken_before() {
    let mut state = state();
    state.begin_send();
    assert!(state.running());
    state.delivering(&message("hi"));
    assert!(!state.running());
    assert_eq!(state.rewind.last_sent.as_ref().map(|m| m.text.as_str()), Some("hi"));
    state.sent(Some("m1".into()), None);
    assert!(state.checkpoints.is_empty() && state.turn.checkpoint.is_none());
}

#[test]
fn the_pills_name_model_effort_and_mode() {
    let mut state = state();
    assert_eq!(state.model_pill(), t("Standardmodell"));
    state.pick_model("claude-opus-5-5".into());
    state.pick_effort("high".into());
    assert_eq!(state.model_pill(), tf("{} · {}", &["Opus 5.5", t("Hoch")]));
    state.pick_mode("manual".into());
    assert_eq!(state.mode_pill(), (t("Manuell").to_string(), "hand.raised"));
    state.pick_mode("plan".into());
    assert_eq!(state.mode_pill().1, "list.bullet.clipboard");
    state.pick_mode(crate::plan_plus::PLAN_PLUS.into());
    assert_eq!(
        state.mode_pill(),
        (t("Plan+").to_string(), "list.bullet.clipboard.fill")
    );
    assert!(!state.sandbox_look().on);
}

#[test]
fn the_title_falls_back_to_the_first_message_then_to_untitled() {
    let mut state = state();
    assert_eq!(state.title("Neu"), "Neu");
    state.custom_title = Some(String::new());
    assert_eq!(state.title("Neu"), "Neu");
    state.custom_title = Some("Mine".into());
    assert_eq!(state.title("Neu"), "Mine");
}

#[test]
fn a_compaction_counts_as_work_from_the_ask_to_its_end() {
    let mut state = state();
    assert!(!state.busy());
    state.set_compact_asked(true);
    assert!(
        state.busy() && state.running() && state.compacting(),
        "asked, not yet shown"
    );
    let mut thread = Thread::new(ThreadId::new(), "claude", std::path::Path::new("/p"));
    thread.apply(ide_thread::Update::Activity(Some(ide_thread::Activity::Compacting)));
    state.absorbed(Arc::new(thread.clone()));
    assert_eq!(state.status(), Status::Idle);
    assert!(
        state.busy() && state.compacting(),
        "an idle session that compacts works"
    );
    thread.apply(ide_thread::Update::Activity(None));
    state.absorbed(Arc::new(thread));
    assert!(
        !state.busy() && !state.compacting(),
        "the ask ended with the compaction it started"
    );
}

#[test]
fn the_outbox_keeps_queue_and_unclear_prompts_and_restores_before_what_came_since() {
    let mut state = state();
    state.enqueue(message("queued"));
    state.outbox_sending(&message("flying"), Some("c1".into()), Vec::new());
    state.outbox_sending(&message("lost"), Some("c2".into()), Vec::new());
    state.outbox_unclear("c1");
    state.outbox_settled("c2");
    let saved = state.outbox(outbox::Draft::default());
    let stages: Vec<_> = (saved.pending.iter())
        .map(|p| (p.message.text.as_str(), p.command.as_deref(), p.stage))
        .collect();
    assert_eq!(
        stages,
        [
            ("flying", Some("c1"), outbox::Stage::Unclear),
            ("queued", None, outbox::Stage::Queued)
        ]
    );
    let mut after = super::tests::state();
    after.enqueue(message("typed since"));
    let (give_back, _) = after.restore_outbox(saved);
    assert!(give_back.is_empty());
    let queue: Vec<_> = after.queue().iter().map(|m| m.text.as_str()).collect();
    assert_eq!(queue, ["queued", "typed since"]);
    let unclear: Vec<_> = (after.outbox_unclear_list().into_iter())
        .map(|pending| (pending.message, pending.command))
        .collect();
    assert_eq!(unclear, [(message("flying"), Some("c1".to_string()))]);
    assert!(after.has_room(&message("one more")));
}

#[test]
fn an_answer_settles_the_prompt_it_is_for_and_not_another_that_says_the_same() {
    let mut state = state();
    state.outbox_sending(&message("continue"), Some("c1".into()), Vec::new());
    state.outbox_unclear("c1");
    state.outbox_sending(&message("continue"), Some("c2".into()), Vec::new());
    state.outbox_settled("c2");
    let left: Vec<_> = (state.outbox(outbox::Draft::default()).pending.into_iter())
        .map(|pending| (pending.command, pending.stage))
        .collect();
    assert_eq!(left, [(Some("c1".to_owned()), outbox::Stage::Unclear)]);
}

#[test]
fn a_picked_mode_is_kept_only_once_the_session_reports_it() {
    let mut state = state();
    let now = std::time::Instant::now();
    state.pick_mode("plan".into());
    state.ask(settings::Setting::Mode, "plan", "plan", now);
    assert!(!state.mode_waiting(), "a session not running takes it as it starts");
    assert!(state.take_confirmed().is_empty());
    let mut thread = (**state.thread()).clone();
    thread.apply(ide_thread::Update::Mode("plan".into()));
    state.absorbed(Arc::new(thread));
    assert_eq!(state.take_confirmed(), [(settings::Setting::Mode, "plan".to_string())]);
    assert_eq!(state.mode_pill().0, t("Plan"));
}

#[test]
fn a_session_taken_off_the_tab_leaves_no_turn_running_even_without_its_end() {
    let mut state = state();
    let mut running = (*state.thread).clone();
    running.apply(ide_thread::Update::Status(Status::Running));
    state.absorbed(Arc::new(running));
    assert!(state.running());
    let _ = state.end();
    assert!(
        !state.running(),
        "no spinner stays once the server that ran the turn stopped (F1)"
    );
    assert_eq!(state.thread().status(), Status::Idle);
}

#[test]
fn what_an_ended_session_ran_in_the_background_no_longer_counts_as_running() {
    let mut state = state();
    let mut working = (*state.thread).clone();
    let now = std::time::SystemTime::now();
    working.apply(ide_thread::Update::Subagent(ide_thread::SubagentPatch {
        status: Some(ide_thread::TaskStatus::Running),
        ..ide_thread::SubagentPatch::new("sub".to_string(), now)
    }));
    state.absorbed(Arc::new(working));
    assert!(ide_agent_host::finish::delegates(state.thread()));
    let _ = state.end();
    assert!(
        !ide_agent_host::finish::delegates(state.thread()),
        "the next restart asks nothing"
    );
}

#[test]
fn a_request_of_a_session_taken_off_the_tab_waits_no_more() {
    let mut state = state();
    let mut waiting = (*state.thread).clone();
    waiting.apply_all([
        ide_thread::Update::Put {
            lane: ide_thread::Lane::Main,
            key: Some("r1".into()),
            at: std::time::SystemTime::UNIX_EPOCH,
            entry: ide_thread::EntryKind::PlanApproval(ide_thread::PlanApproval {
                request_id: Some("r1".into()),
                tool_call: String::new(),
                plan: "Plan".into(),
                state: ide_thread::RequestState::Pending,
                answered_by: None,
            }),
        },
        ide_thread::Update::Status(Status::RequiresAction),
    ]);
    state.absorbed(Arc::new(waiting));
    assert_eq!(state.thread().pending_requests().len(), 1);
    let _ = state.end();
    assert!(
        state.thread().pending_requests().is_empty(),
        "the next session could not take an answer to it"
    );
}

/// A state whose session takes prompts, in a registry of its own.
fn with_session() -> (Rc<dyn crate::driven::Sessions>, State) {
    let wake: Arc<dyn ide_session::Wake> = Arc::new(|_: ide_session::SessionId| {});
    let registry = ide_session::Registry::new(ide_process::Supervisor::new(), wake);
    let sessions: Rc<dyn crate::driven::Sessions> = Rc::new(Registered(std::cell::RefCell::new(registry)));
    let mut state = state();
    state.started(own_session(&sessions)).end();
    (sessions, state)
}

#[test]
fn what_a_session_takes_at_its_start_waits_for_the_running_turn_only() {
    use super::restart::RestartDue;
    assert_eq!(state().restart_due(), RestartDue::Never, "the next start takes it");
    let (_sessions, mut state) = with_session();
    assert_eq!(state.restart_due(), RestartDue::Now);
    for status in [Status::Running, Status::RequiresAction] {
        state.turn.status = status;
        assert_eq!(state.restart_due(), RestartDue::AfterTurn, "{status:?}");
    }
}

#[test]
fn a_session_launched_with_trust_goes_on_as_its_folder_is_told_trusted_again() {
    use super::restart::RestartDue;
    let mut waiting = state();
    assert_eq!(waiting.trust_due(false), RestartDue::Never, "nothing runs or failed");
    waiting.set_problem(Some(crate::source::Problem::NotTrusted));
    assert_eq!(waiting.trust_due(false), RestartDue::Now, "it waited for the trust");
    let (_sessions, mut state) = with_session();
    for status in [Status::Idle, Status::Running] {
        state.turn.status = status;
        assert_eq!(state.trust_due(false), RestartDue::Never, "{status:?}");
    }
    assert_eq!(state.trust_due(true), RestartDue::AfterTurn);
    state.turn.status = Status::Idle;
    assert_eq!(state.trust_due(true), RestartDue::Now);
}

#[test]
fn messages_wait_while_the_agent_cuts_its_thread_and_go_out_once_it_is_over() {
    use crate::flow::{Route, route};
    let (_sessions, mut state) = with_session();
    state.set_reverting(true);
    assert_eq!(route(&state), Route::Queue);
    state.enqueue(message("next"));
    assert!(state.next_queued().is_none());
    state.end().end();
    assert!(!state.is_reverting(), "the session that starts next takes the queue");
}
