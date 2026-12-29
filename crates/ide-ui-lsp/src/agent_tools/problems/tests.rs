use std::time::{Duration, Instant};

use ide_lsp::uri;

use super::super::tests::{LIB, add_slot, inner, project, starting_server};
use super::*;

#[test]
fn a_check_opens_the_file_and_ends_with_its_cancellation_or_its_server() {
    let (_scratch, root, real) = project("agent-problems", LIB);
    let state = LspState::default();
    let server = starting_server();
    add_slot(&state, &root, ide_lsp::Language::Rust, State::Running(server.clone()));
    let inner = inner(&root, 1);
    let cancel = Cancellation::new();
    let start = |read| Checking::start(&inner, &state, real.clone(), Some(read), cancel.clone());
    let mut checking = start(LIB).ok().unwrap();
    assert!(server.is_borrowed(&uri::from_path(&root.join("src/lib.rs"))));
    let now = Instant::now();
    assert_eq!(checking.over(&state, now), None, "its server still starts");
    let late = checking.over(&state, now + Duration::from_secs(60)).unwrap();
    assert!(late.is_err(), "nothing was checked: {late:?}");
    workspace(&state, &root).unwrap().slots.borrow_mut().clear();
    assert_eq!(checking.over(&state, now), Some(Err(LanguageError::NoServer)));
    cancel.cancel();
    assert_eq!(checking.over(&state, now), Some(Err(LanguageError::Cancelled)));
    assert_eq!(start(LIB).err(), Some(LanguageError::Cancelled));
}
