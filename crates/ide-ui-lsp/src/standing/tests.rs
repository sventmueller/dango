use ide_lsp::{Language, Tool};

use super::*;

const RUST_ANALYZER: Install = Install::Tool(ide_lsp::Tool::RustAnalyzer);

#[test]
fn a_missing_server_is_offered_for_installation_unless_its_tool_is_missing_too() {
    let missing = |missing| NotFound {
        language: Language::Rust,
        program: "rust-analyzer".into(),
        install: Some(RUST_ANALYZER),
        missing,
        hint: None,
        in_copy: false,
    };
    let (text, action) = missing_text(&missing(None));
    assert_eq!(action, status::Action::Install);
    assert!(text.contains("rust-analyzer"));
    let gopls = NotFound {
        install: Some(Install::Tool(ide_lsp::Tool::Gopls)),
        hint: Some("brew install go"),
        ..missing(Some("go"))
    };
    let (text, action) = missing_text(&gopls);
    assert_eq!(action, status::Action::None, "nothing to offer without go");
    assert_eq!(
        text,
        tf(
            "{} ab Version {} fehlt – installieren mit „{}“",
            &["go", "1.21", "brew install go"]
        )
    );
    let npm = NotFound {
        install: Some(ide_lsp::VTSLS),
        program: "vtsls".into(),
        ..missing(Some("node"))
    };
    let (text, action) = missing_text(&npm);
    assert_eq!(
        action,
        status::Action::Install,
        "Node.js comes along after the user agreed"
    );
    assert_eq!(
        text,
        tf("{} fehlt – mit Node.js in den App-Ordner installieren?", &["vtsls"])
    );
}

#[test]
fn a_server_the_app_cannot_install_names_how_to_get_it() {
    let missing = NotFound {
        language: Language::Swift,
        program: "sourcekit-lsp".into(),
        install: None,
        missing: None,
        hint: Some("xcode-select --install"),
        in_copy: false,
    };
    let (text, action) = missing_text(&missing);
    assert_eq!(action, status::Action::None);
    assert!(text.contains("xcode-select --install"), "{text}");
    let custom = NotFound { hint: None, ..missing };
    assert!(missing_text(&custom).0.contains("sourcekit-lsp"));
}

#[test]
fn a_server_that_does_not_run_on_a_remote_copy_says_so_without_offering_anything() {
    let off = NotFound {
        language: Language::Python,
        program: "basedpyright-langserver".into(),
        install: Some(Install::Tool(ide_lsp::Tool::Basedpyright)),
        missing: None,
        hint: None,
        in_copy: true,
    };
    let (text, action) = missing_text(&off);
    assert_eq!(action, status::Action::None);
    assert!(text.contains("Python") && !text.contains("basedpyright"), "{text}");
}

#[test]
fn an_installation_tells_its_stage_its_share_and_the_installers_last_line() {
    let running = |progress| standing_text(&Standing::Running(Some(progress))).unwrap();
    assert_eq!(
        running(Progress::Step(Step::Verifying)),
        t("Installation: prüfe die Prüfsumme …")
    );
    assert_eq!(running(Progress::Step(Step::Done)), t("Installiere …"));
    let share = running(Progress::Bytes {
        done: 512,
        total: Some(2048),
    });
    assert_eq!(share, tf("Installation: lade herunter … {} %", &["25"]));
    let line = running(Progress::Output("x".repeat(200)));
    assert_eq!(line, tf("Installiere … {}", &[&"x".repeat(80)]));
    let stages = [Step::Downloading, Step::Verifying, Step::Unpacking, Step::Running];
    let texts: std::collections::BTreeSet<String> = stages.iter().map(|step| running(Progress::Step(*step))).collect();
    assert_eq!(texts.len(), stages.len());
    assert_eq!(standing_text(&Standing::Idle), None);
    let failed = standing_text(&Standing::Failed("offline".into()));
    assert_eq!(failed, Some(tf("Installation fehlgeschlagen: {}", &["offline"])));
}

#[test]
fn a_tool_beside_the_server_is_named_and_can_be_stopped_or_tried_again() {
    let ruff = Install::Tool(Tool::Ruff);
    let (text, action) = tool_status(ruff, &Standing::Running(None));
    assert_eq!(
        (text, action),
        (format!("Ruff: {}", t("Installiere …")), status::Action::Cancel)
    );
    let (text, action) = tool_status(ruff, &Standing::Failed("offline".into()));
    assert_eq!(action, status::Action::Retry);
    assert!(text.starts_with("Ruff: ") && text.contains("offline"), "{text}");
}

#[test]
fn a_checker_says_that_it_runs_failed_or_how_to_get_it() {
    let text = |stand| check_text(Linter::SwiftLint, &stand);
    assert_eq!(text(Stand::Running), tf("{} prüft …", &["SwiftLint"]));
    assert!(text(Stand::Failed("broken".into())).contains("broken"));
    assert!(text(Stand::Missing).contains("brew install swiftlint"));
    assert_eq!(text(Stand::Done), "");
}
