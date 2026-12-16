use std::path::Path;

use ide_lsp::Language;
use ide_lsp::lsp_types::{CodeActionDisabled, CodeActionKind, Position, Range, WorkspaceEdit};

use super::super::State;
use super::super::tests::{add_slot, at, change_of, found, inner as tools, project, replies, starting_server};
use super::*;

const LIB: &str = "fn total() -> u32 {\n    total() + 1\n}\n";

fn command(name: &str) -> Command {
    Command::new(format!("Run {name}"), name.into(), None)
}

fn action(title: &str) -> CodeAction {
    CodeAction {
        title: title.into(),
        ..CodeAction::default()
    }
}

/// The request at the call of `total` in a trusted project, with a server that never finishes starting.
fn request(name: &str) -> (ide_core::testing::Scratch, LspState, Arc<Inner>, Arc<Found>) {
    let (scratch, root, real) = project(name, LIB);
    let state = LspState::default();
    add_slot(&state, &root, Language::Rust, State::Running(starting_server()));
    let inner = tools(&root, 3);
    let found = Arc::new(found(&inner, &state, &at(&real, 2, Some("total")), LIB));
    (scratch, state, inner, found)
}

#[test]
fn an_action_reads_as_its_title_kind_edit_and_command() {
    assert_eq!(
        summary(4, &CodeActionOrCommand::Command(command("fix"))),
        agent::CodeAction {
            id: 4,
            title: "Run fix".into(),
            kind: None,
            edits: false,
            command: Some("fix".into()),
        }
    );
    let full = CodeAction {
        kind: Some(CodeActionKind::QUICKFIX),
        edit: Some(WorkspaceEdit::default()),
        command: Some(command("after")),
        ..action("Import")
    };
    assert_eq!(
        summary(5, &CodeActionOrCommand::CodeAction(full)),
        agent::CodeAction {
            id: 5,
            title: "Import".into(),
            kind: Some("quickfix".into()),
            edits: true,
            command: Some("after".into()),
        }
    );
}

#[test]
fn a_listing_keeps_the_enabled_actions_preferred_first_in_place_of_the_agents_last_one() {
    let (_scratch, state, _, found) = request("agent-actions-keep");
    let server = found.servers[0].clone();
    let offered = [
        CodeActionOrCommand::CodeAction(CodeAction {
            disabled: Some(CodeActionDisabled {
                reason: "not here".into(),
            }),
            ..action("Disabled")
        }),
        CodeActionOrCommand::CodeAction(action("Plain")),
        CodeActionOrCommand::Command(command("run")),
        CodeActionOrCommand::CodeAction(CodeAction {
            is_preferred: Some(true),
            ..action("Preferred")
        }),
    ];
    let listed = keep(
        &state,
        1,
        &found,
        offered.iter().map(|a| (server.clone(), a.clone())).collect(),
    );
    let titles: Vec<&str> = listed.iter().map(|a| a.title.as_str()).collect();
    assert_eq!(titles, ["Preferred", "Plain", "Run run"]);
    keep(&state, 2, &found, vec![(server.clone(), offered[1].clone())]);
    let again = keep(&state, 1, &found, vec![(server.clone(), offered[1].clone())]);
    let entries = state.agent_actions.entries.borrow();
    let owned = |owner| entries.iter().filter(|e| e.owner == owner).count();
    assert_eq!(
        (owned(1), owned(2)),
        (1, 1),
        "a new listing replaces only the same agent's"
    );
    assert!(again[0].id > listed[2].id, "ids are never reused");
    drop(entries);
    let many = (0..KEPT + 10).map(|_| (server.clone(), offered[1].clone())).collect();
    keep(&state, 9, &found, many);
    assert_eq!(state.agent_actions.entries.borrow().len(), KEPT, "the oldest go first");
}

#[test]
fn a_listing_asks_every_server_and_answers_once_the_last_one_did() {
    let (_scratch, root, real) = project("agent-actions-list", LIB);
    let state = LspState::default();
    add_slot(&state, &root, Language::Rust, State::Running(starting_server()));
    add_slot(&state, &root, Language::Rust, State::Running(starting_server()));
    let diagnostic = Diagnostic::new_simple(Range::new(Position::new(1, 4), Position::new(1, 9)), "unused".into());
    state.lsp_diagnostics.publish(&real, &[diagnostic]);
    let inner = tools(&root, 3);
    let found = found(&inner, &state, &at(&real, 2, Some("total")), LIB);
    assert_eq!(found.servers.len(), 2);
    let (reply, heard) = replies();
    list(&inner, &state, found, &Cancellation::new(), reply);
    assert!(
        heard.try_recv().is_err(),
        "servers that refused leave an empty listing, which is kept on the main thread"
    );
}

#[test]
fn applying_refuses_an_action_not_listed_or_offered_for_other_text() {
    let (_scratch, state, inner, found) = request("agent-actions-unknown");
    let server = found.servers[0].clone();
    let (reply, heard) = replies();
    apply(&state, &inner, 77, false, &Cancellation::new(), reply);
    assert_eq!(heard.try_recv(), Ok(Err(LanguageError::UnknownAction(77))));
    let listed = keep(
        &state,
        3,
        &found,
        vec![(server.clone(), CodeActionOrCommand::Command(command("x")))],
    );
    let (reply, heard) = replies();
    apply(
        &state,
        &tools(Path::new("/elsewhere"), 4),
        listed[0].id,
        false,
        &Cancellation::new(),
        reply,
    );
    assert_eq!(
        heard.try_recv(),
        Ok(Err(LanguageError::UnknownAction(listed[0].id))),
        "another agent's action"
    );
    server.close_borrowed(&found.uri);
    let (reply, heard) = replies();
    apply(&state, &inner, listed[0].id, false, &Cancellation::new(), reply);
    assert_eq!(heard.try_recv(), Ok(Err(LanguageError::Stale(found.real.clone()))));
}

/// Applies `offered` as listed for `found`, with `run_command` and `cancel`; the answer, if one came at once.
fn applied(
    state: &LspState,
    inner: &Arc<Inner>,
    found: &Arc<Found>,
    offered: CodeActionOrCommand,
    run_command: bool,
    cancel: &Cancellation,
) -> Option<Result<Changed, LanguageError>> {
    let listed = keep(state, inner.owner, found, vec![(found.servers[0].clone(), offered)]);
    let (reply, heard) = replies();
    apply(state, inner, listed[0].id, run_command, cancel, reply);
    heard.try_recv().ok()
}

#[test]
fn a_command_runs_only_when_the_agent_was_cleared_to_and_the_turn_goes_on() {
    let (_scratch, state, inner, found) = request("agent-actions-command");
    let run =
        |offered, run_command, cancel: &Cancellation| applied(&state, &inner, &found, offered, run_command, cancel);
    let open = Cancellation::new();
    assert_eq!(
        run(CodeActionOrCommand::Command(command("fix")), false, &open),
        Some(Ok(Changed {
            skipped: Some("fix".into()),
            ..Changed::default()
        }))
    );
    assert!(
        matches!(
            run(CodeActionOrCommand::Command(command("fix")), true, &open),
            Some(Err(LanguageError::Failed(_)))
        ),
        "the server is not running"
    );
    let cancelled = Cancellation::new();
    cancelled.cancel();
    assert_eq!(
        run(CodeActionOrCommand::Command(command("fix")), true, &cancelled),
        Some(Err(LanguageError::Cancelled))
    );
    assert_eq!(
        run(CodeActionOrCommand::CodeAction(action("Nothing")), true, &open),
        Some(Ok(Changed::default())),
        "an action without edit and command changes nothing"
    );
    assert_eq!(
        run(CodeActionOrCommand::CodeAction(action("Nothing")), true, &cancelled),
        Some(Err(LanguageError::Cancelled))
    );
}

#[test]
fn an_action_resolves_its_edit_and_applies_it_only_within_the_project() {
    let (_scratch, state, inner, found) = request("agent-actions-edit");
    let open = Cancellation::new();
    let unresolved = CodeAction {
        data: Some(serde_json::json!({"id": 1})),
        ..action("Later")
    };
    assert!(
        matches!(
            applied(
                &state,
                &inner,
                &found,
                CodeActionOrCommand::CodeAction(unresolved),
                false,
                &open
            ),
            Some(Err(LanguageError::Failed(_)))
        ),
        "the server that offered it does not run"
    );
    let outside = found.paths.root.parent().unwrap().join("elsewhere.rs");
    let reaching = CodeAction {
        edit: Some(change_of(ide_lsp::uri::from_path(&outside))),
        ..action("Reaching")
    };
    assert_eq!(
        applied(
            &state,
            &inner,
            &found,
            CodeActionOrCommand::CodeAction(reaching),
            false,
            &open
        ),
        Some(Err(LanguageError::Outside(outside)))
    );
}
