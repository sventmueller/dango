use super::*;

#[test]
fn a_missing_server_is_offered_for_installation_unless_its_tool_is_missing_too() {
    let missing = |missing| NotFound {
        language: Language::Rust,
        program: "rust-analyzer".into(),
        install: Some(ide_lsp::Install::RustAnalyzer),
        missing,
        hint: None,
        in_copy: false,
    };
    let (text, action) = missing_text(&missing(None));
    assert_eq!(action, status::Action::Install);
    assert!(text.contains("rust-analyzer"));
    let (text, action) = missing_text(&missing(Some("go")));
    assert_eq!(action, status::Action::None, "nothing to offer without go");
    assert!(text.contains("go"));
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
        language: Language::Lua,
        program: "lua-language-server".into(),
        install: None,
        missing: None,
        hint: Some("brew install lua-language-server"),
        in_copy: false,
    };
    let (text, action) = missing_text(&missing);
    assert_eq!(action, status::Action::None);
    assert!(text.contains("brew install lua-language-server"), "{text}");
    let custom = NotFound { hint: None, ..missing };
    assert!(missing_text(&custom).0.contains("lua-language-server"));
}

#[test]
fn a_server_that_does_not_run_on_a_remote_copy_says_so_without_offering_anything() {
    let off = NotFound {
        language: Language::Python,
        program: "basedpyright-langserver".into(),
        install: Some(ide_lsp::Install::Npm {
            package: "basedpyright",
            program: "basedpyright-langserver",
        }),
        missing: None,
        hint: None,
        in_copy: true,
    };
    let (text, action) = missing_text(&off);
    assert_eq!(action, status::Action::None);
    assert!(text.contains("Python") && !text.contains("basedpyright"), "{text}");
}

#[test]
fn progress_reads_as_title_message_and_share() {
    assert_eq!(
        progress_text("Indexing", Some("3/10"), Some(30)),
        "Indexing – 3/10 (30 %)"
    );
    assert_eq!(progress_text("Fetching", Some(""), None), "Fetching");
    assert_eq!(
        progress_text("Indexing", Some("4/21 (core) 19%"), Some(19)),
        "Indexing – 4/21 (core) 19%"
    );
    assert_eq!(progress_text("Loading 40 %", None, Some(40)), "Loading 40 %");
}
