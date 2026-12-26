use std::path::{Path, PathBuf};

use super::*;
use crate::TestId;

const LCOV: &str = "TN:
SF:src/lib.rs
FN:3,add
FNDA:2,add
DA:3,2
DA:4,2,checksum
DA:7,0
DA:0,4
DA:x,1
LF:3
LH:2
end_of_record
SF:/elsewhere/gen.rs
DA:1,0
DA:1,5
DA:2,0
end_of_record
DA:9,9
";

const GO: &str = "mode: set
example.com/m/calc/calc.go:3.24,5.2 1 1
example.com/m/calc/calc.go:5.2,7.12 1 0
example.com/m/calc/calc.go:9.1,9.20 1 0
/abs/vendored.go:1.1,2.1 1 3
example.com/m/calc/broken.go:9.1,4.1 1 1
example.com/m/calc/huge.go:1.1,999999.1 1 1
not a block
";

fn root() -> PathBuf {
    PathBuf::from("/project")
}

#[test]
fn lcov_counts_each_files_lines_with_a_line_run_anywhere_counting_as_run() {
    let report = lcov(LCOV, &root());
    let lib = report.get(Path::new("/project/src/lib.rs")).expect("the relative file");
    assert_eq!((lib.at(3), lib.at(4), lib.at(7)), (Some(true), Some(true), Some(false)));
    assert_eq!(lib.at(5), None, "a line the report does not count");
    assert_eq!(lib.at(0), None);
    assert_eq!((lib.covered(), lib.uncovered()), (2, 1));
    let generated = report.get(Path::new("/elsewhere/gen.rs")).expect("the absolute file");
    assert_eq!(generated.at(1), Some(true), "a second record that ran it wins");
    assert_eq!(generated.at(2), Some(false));
    assert_eq!(report.files().len(), 2, "a count outside a record belongs to no file");
}

#[test]
fn a_share_is_of_the_counted_lines() {
    let report = lcov(LCOV, &root());
    let lib = report.get(Path::new("/project/src/lib.rs")).unwrap();
    let percent = lib.percent().unwrap();
    assert!((percent - 200.0 / 3.0).abs() < 1e-9, "{percent}");
    assert_eq!(Lines::default().percent(), None);
}

#[test]
fn counts_past_64_bits_and_as_floats_read_as_run() {
    assert_eq!(ran("18446744073709551616"), Some(true));
    assert_eq!(ran("000"), Some(false));
    assert_eq!(ran("1.5e3"), Some(true));
    assert_eq!(ran("-1"), Some(false));
    assert_eq!(ran("NaN"), None);
    assert_eq!(ran(""), None);
}

#[test]
fn a_go_profile_names_files_by_import_path_below_the_module() {
    let report = go_profile(GO, &root(), Some("example.com/m"));
    let calc = report
        .get(Path::new("/project/calc/calc.go"))
        .expect("the module's file");
    assert_eq!(calc.at(3), Some(true));
    assert_eq!(calc.at(5), Some(true), "the line two blocks share ran in one of them");
    assert_eq!(calc.at(6), Some(false));
    assert_eq!(calc.at(9), Some(false));
    assert!(
        report
            .get(Path::new("/abs/vendored.go"))
            .is_some_and(|f| f.at(2) == Some(true))
    );
    assert!(
        report.get(Path::new("/project/calc/broken.go")).is_none(),
        "a block that ends before it starts"
    );
    assert!(
        report.get(Path::new("/project/calc/huge.go")).is_none(),
        "a block longer than any function"
    );
}

#[test]
fn reports_of_several_tools_merge_into_one() {
    let mut all = lcov(LCOV, &root());
    all.merge(lcov("SF:src/lib.rs\nDA:7,1\nDA:8,0\nend_of_record\n", &root()));
    let lib = all.get(Path::new("/project/src/lib.rs")).unwrap();
    assert_eq!((lib.at(7), lib.at(8)), (Some(true), Some(false)));
    let go = read(
        &Format::Go { module: None },
        "mode: count\nm/a.go:1.1,1.9 1 0\n",
        &root(),
    );
    assert!(go.get(Path::new("/project/m/a.go")).is_some());
}

fn scratch() -> PathBuf {
    PathBuf::from("/tmp/dango-tests-1")
}

fn plan(tool: Tool, scope: &Scope) -> Plan {
    tool.coverage(&root(), scope, &scratch(), Some("/bin"))
        .unwrap_or_else(|why| panic!("{tool:?}: {why:?}"))
}

#[test]
fn every_report_goes_into_the_scratch_folder_and_is_emptied_before_the_run() {
    for tool in [Tool::Go, Tool::Pytest, Tool::Vitest, Tool::Jest] {
        let plan = plan(tool, &Scope::All);
        assert!(plan.report.starts_with(scratch().join("coverage")), "{tool:?}");
        assert!(
            plan.command.files.contains(&(plan.report.clone(), String::new())),
            "{tool:?}"
        );
        assert!(
            plan.command.files.iter().all(|(file, _)| file.starts_with(scratch())),
            "{tool:?} writes only into the scratch folder"
        );
        let named = plan
            .command
            .args
            .iter()
            .any(|arg| arg.contains(&*scratch().to_string_lossy()));
        assert!(named, "{tool:?} is told where the report goes: {:?}", plan.command.args);
    }
}

#[test]
fn each_tool_runs_with_its_coverage_options() {
    let go = plan(Tool::Go, &Scope::All);
    assert_eq!(
        go.command.args[..2],
        [
            "test".to_string(),
            "-coverprofile=/tmp/dango-tests-1/coverage/go.out".into()
        ]
    );
    assert!(matches!(go.format, Format::Go { module: None }));

    let pytest = plan(Tool::Pytest, &Scope::All);
    assert!(pytest.command.args.contains(&"--cov=/project".to_string()));
    assert!(
        pytest
            .command
            .args
            .contains(&"--cov-report=lcov:/tmp/dango-tests-1/coverage/pytest.info".to_string())
    );
    assert!(
        pytest
            .command
            .env
            .iter()
            .any(|(name, value)| name == "COVERAGE_FILE" && value.starts_with("/tmp/dango-tests-1"))
    );

    let vitest = plan(Tool::Vitest, &Scope::All);
    assert_eq!(
        vitest.command.args[..3],
        ["vitest".to_string(), "run".into(), "--coverage.enabled=true".into()]
    );
    assert_eq!(vitest.report, scratch().join("coverage/vitest/lcov.info"));

    let file = Scope::File(PathBuf::from("/project/a.test.js"));
    let jest = plan(Tool::Jest, &file);
    let at = |arg: &str| jest.command.args.iter().position(|a| a == arg);
    assert!(
        at("--coverage").unwrap() < at("/project/a.test.js").unwrap(),
        "{:?}",
        jest.command.args
    );
    assert!(jest.command.args.contains(&"--coverageReporters=lcovonly".to_string()));
}

#[test]
fn cargo_runs_through_cargo_llvm_cov_and_is_unavailable_without_it() {
    let bin = ide_core::testing::scratch("ide-test-llvm-cov");
    std::fs::write(bin.join("cargo-llvm-cov"), "").unwrap();
    let path = bin.to_string_lossy().into_owned();
    let test = Scope::Test(TestId {
        package: "app".into(),
        file: None,
        name: "tests::adds".into(),
    });
    let cargo = Tool::Cargo.coverage(&root(), &test, &scratch(), Some(&path)).unwrap();
    assert_eq!(cargo.command.program, "cargo");
    assert_eq!(
        cargo.command.args[..4],
        [
            "llvm-cov".to_string(),
            "--lcov".into(),
            "--output-path".into(),
            "/tmp/dango-tests-1/coverage/cargo.info".into()
        ]
    );
    assert_eq!(
        cargo.command.args[4..],
        [
            "--no-fail-fast".to_string(),
            "--".into(),
            "tests::adds".into(),
            "--exact".into()
        ]
    );
    let nextest = Tool::Nextest
        .coverage(&root(), &Scope::All, &scratch(), Some(&path))
        .unwrap();
    assert_eq!(nextest.command.args[..2], ["llvm-cov".to_string(), "nextest".into()]);
    assert!(!nextest.command.args.contains(&"run".to_string()));
    assert!(nextest.command.args.contains(&"--no-fail-fast".to_string()));

    for tool in [Tool::Cargo, Tool::Nextest] {
        assert_eq!(
            tool.coverage_ready(Some("/nonexistent")),
            Err(Unavailable::Missing("cargo-llvm-cov"))
        );
        assert_eq!(tool.coverage_ready(None), Err(Unavailable::Missing("cargo-llvm-cov")));
    }
    assert_eq!(Tool::Bun.coverage_ready(Some(&path)), Err(Unavailable::Unsupported));
    assert_eq!(Tool::Go.coverage_ready(None), Ok(()));
}

#[test]
fn a_run_on_a_server_is_planned_without_this_macs_path_but_not_for_a_tool_never_measured() {
    for tool in [Tool::Cargo, Tool::Nextest, Tool::Go, Tool::Pytest] {
        assert_eq!(
            tool.coverage_ready(Some("/nonexistent")).is_ok(),
            tool == Tool::Go || tool == Tool::Pytest
        );
        let plan = tool
            .coverage_there(&root(), &Scope::All, &scratch())
            .unwrap_or_else(|why| panic!("{tool:?}: {why:?}"));
        assert!(plan.report.starts_with(scratch().join("coverage")), "{tool:?}");
    }
    assert_eq!(
        Tool::Bun.coverage_there(&root(), &Scope::All, &scratch()),
        Err(Unavailable::Unsupported)
    );
    assert_eq!(Tool::Bun.coverage_measured(), Err(Unavailable::Unsupported));
}

#[test]
fn a_report_that_cannot_be_read_is_told_from_one_never_written() {
    let dir = ide_core::testing::scratch("coverage-report");
    let none = read_file(&Format::Lcov, &dir.join("lcov.info"), &dir).unwrap();
    assert!(none.0.is_empty());
    assert!(read_file(&Format::Lcov, &dir, &dir).is_err());
}
