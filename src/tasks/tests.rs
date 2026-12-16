use super::*;

#[test]
fn each_variable_error_is_explained_with_the_variable() {
    assert_eq!(
        explain(&LineError::Control),
        t("Ein eingesetzter Wert enthält ein Steuerzeichen.")
    );
    assert_eq!(
        explain(&LineError::Variable(VariableError::Unclosed("${file".into()))),
        t("Eine Variable ist nicht geschlossen.")
    );
    assert_eq!(
        explain(&LineError::Variable(VariableError::NeedsFile("file".into()))),
        tf("{} braucht eine offene Datei.", &["${file}"])
    );
    assert_eq!(
        explain(&LineError::Variable(VariableError::Unsupported("nope".into()))),
        tf("{} kennt die App nicht.", &["${nope}"])
    );
}

#[test]
fn the_palette_names_where_each_task_was_written() {
    assert_eq!(origin_name(Origin::Project), t("Projekt"));
    assert_eq!(origin_name(Origin::Imported), "VS Code");
    assert_eq!(origin_name(Origin::Global), t("Eigene"));
}

#[test]
fn no_window_has_run_or_been_offered_a_task_yet() {
    let tasks = Tasks::default();
    assert!(tasks.offered.borrow().is_none());
    assert!(tasks.last.borrow().is_empty());
    assert!(tasks.target.get().is_none());
}
