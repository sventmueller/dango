use ide_dap::StopReason;

use super::*;

#[test]
fn a_shell_word_keeps_its_quotes() {
    assert_eq!(quote("it's here"), r"'it'\''s here'");
    assert_eq!(quote(""), "''");
}

#[test]
fn the_model_keeps_what_the_panel_needs_of_the_capabilities() {
    let caps = ide_dap::Capabilities {
        restart: true,
        conditional_breakpoints: true,
        log_points: true,
        evaluate_for_hovers: true,
        set_variable: true,
        completions: true,
        exception_filters: vec![ide_dap::ExceptionFilter {
            filter: "panic".into(),
            label: "Panics".into(),
            description: None,
            default: true,
            supports_condition: false,
        }],
        ..ide_dap::Capabilities::default()
    };
    let unknown = ide_dap::Languages {
        rust: false,
        apple: false,
        c_family: false,
    };
    assert_eq!(caps_of(&caps, None, unknown), {
        let mut caps = Caps::default()
            .with_set_variable(true)
            .with_set_expression(false)
            .with_completions(true);
        caps.restart = true;
        caps.conditions = true;
        caps.log_points = true;
        caps.hover_values = true;
        caps.exception_filters = vec![("panic".into(), "Panics".into(), true)];
        caps
    });
    let reasons = [
        StopReason::Step,
        StopReason::Breakpoint,
        StopReason::Exception,
        StopReason::Pause,
        StopReason::Entry,
        StopReason::FunctionBreakpoint,
        StopReason::DataBreakpoint,
        StopReason::Other("goto".into()),
    ];
    let words: Vec<&str> = reasons.iter().map(stop_reason).collect();
    assert_eq!(
        words,
        [
            "step",
            "breakpoint",
            "exception",
            "pause",
            "entry",
            "function breakpoint",
            "data breakpoint",
            "goto"
        ]
    );
}

#[test]
fn a_program_for_the_terminal_runs_in_place_of_the_shell_with_its_variables() {
    let env = vec![
        ("RUST_LOG".to_string(), Some("debug it's".to_string())),
        ("PAGER".to_string(), None),
    ];
    let args = vec!["/bin/prog".to_string(), "--name".to_string(), "a b".to_string()];
    assert_eq!(
        terminal_line(&env, &args),
        "export RUST_LOG='debug it'\\''s'; unset PAGER; exec '/bin/prog' '--name' 'a b'\n"
    );
    assert_eq!(terminal_line(&[], &["x".to_string()]), "exec 'x'\n");
}

#[test]
fn only_a_failed_start_or_a_crashed_adapter_ends_with_a_problem() {
    use ide_dap::EndReason;
    assert_eq!(end_problem(&EndReason::Finished), None);
    assert_eq!(end_problem(&EndReason::Stopped), None);
    assert_eq!(
        end_problem(&EndReason::Failed("no program".into())),
        Some("no program".to_string())
    );
    let crashed = EndReason::AdapterCrashed {
        ending: None,
        stderr: "  segfault\n".into(),
    };
    assert_eq!(
        end_problem(&crashed),
        Some(tf("Der Debug-Adapter ist abgestürzt. {}", &["segfault"]))
    );
}
