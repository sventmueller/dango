use ide_lsp::Language;

use super::super::ready::Ready;
use super::super::tests::{LIB, inner, project, replies, starting_server};
use super::*;

#[test]
fn the_projects_symbols_come_before_better_matches_of_its_dependencies() {
    let mut found = vec![
        ("parse", true),
        ("reparse", false),
        ("Parse", false),
        ("parse_all", false),
    ];
    found.sort_by_key(|(name, dependency)| order(name, *dependency, "parse", "parse"));
    let names: Vec<&str> = found.into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["Parse", "parse_all", "reparse", "parse"]);
}

#[test]
fn an_error_shows_only_where_no_server_found_a_symbol() {
    assert!(merged(vec![Ok(Vec::new())]).is_ok_and(|found| found.is_empty()));
    let failed = merged(vec![Ok(Vec::new()), Err(ide_lsp::Error::Cancelled)]);
    assert_eq!(failed.err(), Some(LanguageError::Cancelled));
}

#[test]
fn an_empty_query_finds_nothing_and_servers_without_a_symbol_search_say_so() {
    let (_scratch, root, _) = project("agent-symbols", LIB);
    let state = LspState::default();
    let inner = inner(&root, 1);
    let (reply, heard) = replies();
    search(&inner, &state, "  ", &Cancellation::new(), reply);
    assert_eq!(heard.try_recv().unwrap(), Ok(Vec::new()));
    super::super::tests::add_slot(
        &state,
        &root,
        Language::Rust,
        crate::held::servers::State::Running(starting_server()),
    );
    let slot = crate::servers::workspace(&state, &root).unwrap().slots.borrow()[0].clone();
    for starting in [false, true] {
        let project = Project {
            folder: root.clone(),
            plan: Vec::new(),
            ready: Ready {
                servers: vec![(slot.clone(), starting_server())],
                starting,
            },
        };
        let (reply, heard) = replies();
        ask_project(inner.clone(), &state, project, "x".into(), Cancellation::new(), reply);
        let refused = heard.try_recv().unwrap().unwrap_err();
        assert_eq!(refused == still_starting(), starting, "{refused:?}");
    }
}
