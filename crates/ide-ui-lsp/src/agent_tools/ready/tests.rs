use std::time::{Duration, Instant};

use ide_agent_core::language::{Cancellation, LanguageError};
use ide_lsp::{Cancel, Language, NotFound};

use super::super::tests::{LIB, add_slot, inner, project, starting_server};
use super::*;

fn missing() -> State {
    State::Missing(NotFound {
        language: Language::Go,
        program: "gopls".into(),
        install: None,
        missing: None,
        hint: None,
        in_copy: false,
    })
}

fn waiting(folder: &Path, wanted: &[Language], cancel: &Cancellation) -> Waiting {
    Waiting {
        way: LspState::default().way(),
        folder: folder.to_path_buf(),
        wanted: wanted
            .iter()
            .map(|language| (language.clone(), folder.to_path_buf()))
            .collect(),
        cancel: cancel.clone(),
        until: Instant::now() + LIMIT,
    }
}

fn slots(state: &LspState, folder: &Path) -> Vec<Rc<Slot>> {
    workspace_or_new(state, folder).slots.borrow().clone()
}

#[test]
fn a_server_that_is_missing_answers_at_once_and_one_that_starts_after_the_limit() {
    let (_scratch, root, _) = project("agent-ready-limit", LIB);
    let state = LspState::default();
    add_slot(&state, &root, Language::Go, missing());
    add_slot(&state, &root, Language::Rust, State::Finding(Cancel::new()));
    let cancel = Cancellation::new();
    let now = Instant::now();
    let go = waiting(&root, &[Language::Go], &cancel);
    assert_eq!(go.over(&state, now).unwrap().err(), Some(LanguageError::NoServer));
    let rust = waiting(&root, &[Language::Rust, Language::Go], &cancel);
    assert!(rust.over(&state, now).is_none());
    let late = rust.over(&state, now + LIMIT + Duration::from_secs(1)).unwrap();
    assert_eq!(late.err(), Some(still_starting()));
    let slots = slots(&state, &root);
    assert!(!slots[0].hold.get().leased(now), "a missing server is looked for again");
    assert!(slots[1].hold.get().leased(now) && slots[1].timer.get());
    cancel.cancel();
    assert_eq!(rust.over(&state, now).unwrap().err(), Some(LanguageError::Cancelled));
}

#[test]
fn no_third_server_starts_while_two_start_for_agents() {
    let (_scratch, root, _) = project("agent-ready-two", LIB);
    let state = LspState::default();
    for language in [Language::Go, Language::Python] {
        add_slot(&state, &root, language, State::Finding(Cancel::new()));
    }
    let ids = slots(&state, &root)
        .iter()
        .map(|slot| (root.clone(), slot.id))
        .collect();
    *state.agent_starts.borrow_mut() = ids;
    let wanted = (Language::Rust, root.clone());
    let stood = stands(&state, &root, &wanted, Instant::now());
    assert!(matches!(stood, Stands::Starting));
    assert_eq!(slots(&state, &root).len(), 2, "it waits for its turn");
    *slots(&state, &root)[0].state.borrow_mut() = missing();
    assert_eq!(starts(&state), 1, "one that ended its start makes room");
}

#[test]
fn nothing_starts_in_an_untrusted_folder_or_for_an_unknown_language() {
    let (_scratch, root, _) = project("agent-ready-trust", LIB);
    let state = LspState::default();
    let untrusted = root.parent().unwrap().join("other");
    let wanted = (Language::Rust, untrusted.clone());
    assert!(matches!(
        stands(&state, &untrusted, &wanted, Instant::now()),
        Stands::Absent
    ));
    assert!(workspace(&state, &untrusted).is_none());
    assert_eq!(folder_of(&state, &untrusted, &untrusted.join("a.rs")), None);
    assert_eq!(folder_of(&state, &root, &root.join("src/lib.rs")), Some(root.clone()));
    assert_eq!(folder_of(&state, &root, &untrusted.join("a.rs")), None);
    let (sender, heard) = std::sync::mpsc::channel();
    file(
        &inner(&root, 1),
        &state,
        &root.join("notes.unknown-kind"),
        &Cancellation::new(),
        move |_, ready| sender.send(ready.err()).unwrap(),
    );
    assert_eq!(heard.try_recv().unwrap(), Some(LanguageError::NoServer));
}

#[test]
fn the_servers_at_work_are_the_main_ones_that_run_or_start_for_the_project() {
    let (_scratch, root, _) = project("agent-ready-work", LIB);
    let state = LspState::default();
    add_slot(&state, &root, Language::Go, missing());
    add_slot(&state, &root, Language::Ruff, State::Finding(Cancel::new()));
    add_slot(&state, &root, Language::Rust, State::Running(starting_server()));
    let rust = vec![(Language::Rust, root.clone())];
    assert_eq!(at_work(&state, &root, &root), rust);
    assert_eq!(at_work(&state, &root, &root.join("src")), rust);
    assert!(at_work(&state, &root, Path::new("/elsewhere")).is_empty());
}

#[test]
fn a_server_is_settled_once_it_paused_and_stays_so_while_it_checks() {
    let (_scratch, root, _) = project("agent-ready-settled", LIB);
    let state = LspState::default();
    add_slot(&state, &root, Language::Rust, State::Running(starting_server()));
    let slot = slots(&state, &root).remove(0);
    let work = || slot.progress.borrow_mut().insert("1".into(), Default::default());
    let start = Instant::now();
    work();
    assert!(!slot.settled(start));
    slot.progress.borrow_mut().clear();
    assert!(!slot.settled(start + Duration::from_secs(2)), "it just fell idle");
    assert!(!slot.settled(start + Duration::from_millis(2500)));
    assert!(slot.settled(start + Duration::from_secs(3)));
    work();
    assert!(slot.settled(start + Duration::from_secs(4)));
}
