use super::*;

fn stdout(code: i32, text: &str) -> Printed<'_> {
    Printed {
        code: Some(code),
        stdout: text,
        stderr: "",
        cut: false,
    }
}

fn stderr(code: i32, text: &str) -> Printed<'_> {
    Printed {
        stderr: text,
        stdout: "",
        ..stdout(code, "")
    }
}

#[test]
fn swiftlint_names_rule_place_and_severity() {
    let recorded = r#"[
  {
    "character" : 20,
    "file" : "/abs/a.swift",
    "line" : 2,
    "reason" : "Force tries should be avoided",
    "rule_id" : "force_try",
    "severity" : "Error",
    "type" : "Force Try"
  },
  {
    "character" : null,
    "file" : "/abs/a.swift",
    "line" : 4,
    "reason" : "Files should have a single trailing newline",
    "rule_id" : "trailing_newline",
    "severity" : "Warning",
    "type" : "Trailing Newline"
  }
]"#;
    let found = Linter::SwiftLint.read(&stdout(2, recorded)).unwrap();
    assert_eq!(found.len(), 2);
    assert_eq!(
        (found[0].line, found[0].column, found[0].severity),
        (2, Some(20), Severity::Error)
    );
    assert_eq!(found[0].rule.as_deref(), Some("force_try"));
    assert_eq!((found[1].column, found[1].severity), (None, Severity::Warning));
    assert_eq!(Linter::SwiftLint.read(&stdout(0, "[\n\n]")), Ok(vec![]));
}

#[test]
fn an_excluded_file_is_no_finding_and_a_broken_configuration_a_failure() {
    let excluded = "Error: No lintable files found at paths: '/abs/a.swift'\n";
    assert_eq!(Linter::SwiftLint.read(&stderr(1, excluded)), Ok(vec![]));
    let broken = "error: Cannot parse YAML file: /abs/.swiftlint.yml:1:1\n";
    let why = Linter::SwiftLint.read(&stderr(134, broken)).unwrap_err();
    assert_eq!(why.0, broken.trim());
}

#[test]
fn phpstan_names_whole_lines_and_errors_of_the_project() {
    let recorded = r#"{"totals":{"errors":1,"file_errors":2},"files":{"/abs/a.php":{"errors":1,"messages":[{"message":"Function f() should return string but returns int.","line":2,"ignorable":true,"identifier":"return.type"}]},"/abs/T.php (in context of class App\\A)":{"errors":1,"messages":[{"message":"Undefined.","line":null,"ignorable":true}]}},"errors":["Reflection error"]}"#;
    let found = Linter::PhpStan.read(&stdout(1, recorded)).unwrap();
    assert_eq!(
        (found[0].file.as_deref(), found[0].message.as_str()),
        (None, "Reflection error")
    );
    assert_eq!(found[1].file.as_deref(), Some("/abs/T.php"));
    assert_eq!((found[2].line, found[2].rule.as_deref()), (2, Some("return.type")));
    let clean = r#"{"totals":{"errors":0,"file_errors":0},"files":[],"errors":[]}"#;
    assert_eq!(Linter::PhpStan.read(&stdout(0, clean)), Ok(vec![]));
}

#[test]
fn a_run_that_failed_says_why_and_never_counts_as_clean() {
    let invalid = "Note: Using configuration file /abs/phpstan.neon.\nInvalid configuration:\nUnexpected item 'parameters › lvl'.\n";
    assert_eq!(
        Linter::PhpStan.read(&stderr(1, invalid)),
        Err(Explained(
            "Invalid configuration: Unexpected item 'parameters › lvl'.".into()
        ))
    );
    let config = "Error: can't load config: unsupported version of the configuration\n";
    assert!(
        Linter::GolangciLint
            .read(&stderr(3, config))
            .unwrap_err()
            .0
            .contains("can't load config")
    );
    for linter in [Linter::SwiftLint, Linter::Stylelint, Linter::Markdownlint] {
        assert!(linter.read(&stderr(1, "")).is_err(), "{linter:?} said nothing");
    }
    assert!(
        Linter::Stylelint.read(&stdout(0, "")).is_err(),
        "no answer is no clean one"
    );
    let killed = Printed {
        code: None,
        ..stdout(0, "[]")
    };
    assert!(Linter::Stylelint.read(&killed).is_err());
}

#[test]
fn golangci_lint_counts_bytes_and_leaves_compiler_errors_in_the_text() {
    let recorded = r##"{"Issues":[{"FromLinter":"errcheck","Text":"Error return value of `os.Remove` is not checked","Severity":"","SourceLines":["\tos.Remove(\"x\")"],"Pos":{"Filename":"/abs/main.go","Offset":61,"Line":6,"Column":21},"ExpectNoLint":false},{"FromLinter":"typecheck","Text":": # p\n./main.go:7:10: declared and not used: b","Pos":{"Filename":"/abs/main.go","Offset":0,"Line":1,"Column":0}}],"Report":{"Linters":[{"Name":"errcheck"}]}}"##;
    let found = Linter::GolangciLint.read(&stdout(1, recorded)).unwrap();
    assert_eq!((found[0].line, found[0].column), (6, Some(21)));
    assert_eq!(found[0].severity, Severity::Warning);
    assert_eq!(found[1].file.as_deref(), Some("./main.go"));
    assert_eq!((found[1].line, found[1].column), (7, Some(10)));
    assert_eq!(
        (found[1].message.as_str(), found[1].severity),
        ("declared and not used: b", Severity::Error)
    );
    assert_eq!(Linter::GolangciLint.unit(), Unit::Bytes);
    let failed = r#"{"Issues":[],"Report":{"Error":"no such linter"}}"#;
    assert_eq!(
        Linter::GolangciLint.read(&stdout(3, failed)),
        Err(Explained("no such linter".into()))
    );
}

#[test]
fn markdownlint_is_read_from_either_of_its_programs() {
    let cli2 = "a.md:1 error MD022/blanks-around-headings Headings should be surrounded by blank lines [Expected: 1; Actual: 0; Below] [Context: \"# Title\"]\nnotes 10:30.md:3:5 error MD034/no-bare-urls Bare URL used [Context: \"http://example.com\"]\nold.md:2:1 MD009/no-trailing-spaces Trailing spaces\n";
    let found = Linter::Markdownlint.read(&stderr(1, cli2)).unwrap();
    assert_eq!((found[0].line, found[0].column), (1, None));
    assert_eq!(found[1].file.as_deref(), Some("notes 10:30.md"));
    assert_eq!((found[1].line, found[1].column), (3, Some(5)));
    assert_eq!(found[1].rule.as_deref(), Some("MD034/no-bare-urls"));
    assert_eq!(found[2].message, "Trailing spaces");

    let cli = r#"[{"fileName":"/abs/a.md","lineNumber":3,"ruleNames":["MD034","no-bare-urls"],"ruleDescription":"Bare URL used","ruleInformation":"https://example.com","errorDetail":null,"errorContext":"http://example.com","errorRange":[5,18],"fixInfo":null,"severity":"error"}]"#;
    let found = Linter::Markdownlint.read(&stderr(1, cli)).unwrap();
    assert_eq!((found[0].column, found[0].end), (Some(5), Some((3, 23))));
    let cut = Printed {
        cut: true,
        ..stderr(1, cli2)
    };
    assert!(
        Linter::Markdownlint.read(&cut).is_err(),
        "part of an output is no result"
    );
}

#[test]
fn stylelint_is_read_from_either_stream_behind_a_warning() {
    let recorded = r##"[{"source":"/abs/a.css","deprecations":[],"invalidOptionWarnings":[],"parseErrors":[],"errored":true,"warnings":[{"line":1,"column":12,"endLine":1,"endColumn":15,"rule":"color-no-invalid-hex","severity":"error","text":"Invalid hex color \"#zz\" (color-no-invalid-hex)"}]}]"##;
    let warned = format!("(node:1) [DEP0040] DeprecationWarning: punycode\n{recorded}\n");
    for printed in [stdout(2, recorded), stderr(2, &warned)] {
        let found = Linter::Stylelint.read(&printed).unwrap();
        assert_eq!(found[0].end, Some((1, 15)));
        assert_eq!(found[0].message, "Invalid hex color \"#zz\"");
    }
    assert_eq!(Linter::Stylelint.read(&stderr(0, "[]")), Ok(vec![]), "an ignored file");
    let fatal = "SyntaxError: JSON Error in /abs/.stylelintrc.json:\n";
    assert!(
        Linter::Stylelint
            .read(&stderr(1, fatal))
            .unwrap_err()
            .0
            .contains("JSON Error")
    );
}

#[test]
fn a_flood_of_findings_and_a_long_message_are_cut() {
    let one = format!(
        r#"{{"file":"/a.swift","line":1,"character":1,"reason":"{}","rule_id":"x","severity":"Warning"}}"#,
        "ä".repeat(3000)
    );
    let many = format!("[{}]", vec![one; MOST + 10].join(","));
    let found = Linter::SwiftLint.read(&stdout(2, &many)).unwrap();
    assert_eq!(found.len(), MOST);
    assert_eq!(found[0].message.chars().count(), LONGEST + 1);
}
