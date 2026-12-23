use std::sync::{Arc, Mutex};

use ide_agent_core::language::{CodeAction, LanguageTools};
use ide_core::Cancel;
use ide_process::Supervisor;

use super::*;
use crate::http::Http;
use crate::policy::{Approval, Policy, Profile, Rule, Verdict};

/// Language servers that answer what the test gave them and note what they were asked.
#[derive(Default)]
struct Fake {
    places: Vec<Location>,
    actions: Vec<CodeAction>,
    changed: Option<Result<Changed, LanguageError>>,
    asked: Arc<Mutex<Vec<String>>>,
    /// Never answers, and notes when it is cancelled.
    silent: bool,
    /// Told once a silent request waits for its cancel.
    waiting: Option<Mutex<std::sync::mpsc::Sender<()>>>,
}

impl Fake {
    fn note(&self, what: String) {
        self.asked.lock().unwrap().push(what);
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    fn changed(&self) -> Result<Changed, LanguageError> {
        self.changed.clone().unwrap_or_else(|| Ok(Changed::default()))
    }
}

impl LanguageTools for Fake {
    fn definition(&self, at: At, cancel: &Cancellation, reply: lsp::Reply<Vec<Location>>) {
        self.note(format!("definition {}:{} {:?}", at.line, at.occurrence, at.symbol));
        if self.silent {
            let asked = self.asked.clone();
            cancel.on_cancel(move || {
                drop(reply);
                asked.lock().unwrap().push("cancelled".into());
            });
            if let Some(waiting) = &self.waiting {
                let _ = waiting.lock().unwrap().send(());
            }
            return;
        }
        reply(Ok(self.places.clone()));
    }

    fn references(&self, at: At, _: &Cancellation, reply: lsp::Reply<Vec<Location>>) {
        self.note(format!("references {}", at.line));
        reply(Ok(self.places.clone()));
    }

    fn rename(&self, at: At, new_name: String, _: &Cancellation, reply: lsp::Reply<Changed>) {
        self.note(format!("rename {:?} {new_name}", at.symbol));
        reply(self.changed());
    }

    fn code_actions(&self, at: At, _: &Cancellation, reply: lsp::Reply<Vec<CodeAction>>) {
        self.note(format!("code_actions {} {:?}", at.line, at.symbol));
        let actions = self.actions.clone();
        std::thread::spawn(move || reply(Ok(actions)));
    }

    fn apply_code_action(&self, id: u64, run_command: bool, _: &Cancellation, reply: lsp::Reply<Changed>) {
        self.note(format!("apply {id} {run_command}"));
        reply(self.changed());
    }
}

struct Project {
    _dir: ide_core::testing::Scratch,
    workspace: Workspace,
}

fn project(name: &str, fake: Option<Arc<Fake>>) -> Project {
    let dir = ide_core::testing::scratch(&format!("agent-language-{name}"));
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/lib.rs"), "use x;\n\tlet größe = total(1);\n").unwrap();
    let mut workspace = Workspace::new(dir.path(), Vec::new(), Supervisor::new(), Http::new()).unwrap();
    if let Some(fake) = fake {
        workspace = workspace.with_language(fake);
    }
    Project { _dir: dir, workspace }
}

fn call(project: &Project, name: &str, input: &Value, cancel: &Cancel) -> Result<Outcome, ToolNote> {
    let (_, checked) = checked(name, input, &project.workspace)?;
    let context = Context {
        workspace: &project.workspace,
        sandbox: false,
        cancel,
        checked: checked.as_deref(),
        grant: None,
        reads: &crate::tools::Reads::default(),
    };
    run(name, input, &context)
}

fn at_total() -> Value {
    json!({"path": "src/lib.rs", "line": 2, "symbol": "total"})
}

#[test]
fn without_language_servers_every_tool_says_so() {
    let project = project("none", None);
    for (name, input) in [
        ("definition", at_total()),
        ("references", at_total()),
        ("code_actions", json!({"path": "src/lib.rs", "line": 1})),
        (
            "rename",
            json!({"path": "src/lib.rs", "line": 2, "symbol": "total", "new_name": "sum"}),
        ),
    ] {
        let outcome = call(&project, name, &input, &Cancel::new()).unwrap();
        assert_eq!(outcome.note, Some(ToolNote::NoLanguageServer), "{name}");
    }
    assert_eq!(
        checked("apply_code_action", &json!({"id": 1}), &project.workspace).err(),
        Some(ToolNote::UnknownAction(1))
    );
}

#[test]
fn places_come_as_path_line_column_and_the_line_counted_in_characters() {
    let mut project = project("places", None);
    let file = project.workspace.root().join("src/lib.rs");
    let held = Location {
        path: file.clone(),
        line: 9,
        utf16: 5,
        text: Some("  fn total() {}".into()),
    };
    let read = Location {
        path: file.clone(),
        line: 2,
        utf16: 13,
        text: None,
    };
    let fake = Arc::new(Fake {
        places: vec![held.clone(), read.clone(), held],
        ..Fake::default()
    });
    project.workspace = project.workspace.clone().with_language(fake.clone());
    let outcome = call(&project, "definition", &at_total(), &Cancel::new()).unwrap();
    assert_eq!(
        outcome.content, "src/lib.rs:2:14: let größe = total(1);\nsrc/lib.rs:9:6: fn total() {}",
        "the file is read where the app holds no line, and a place named twice shows once"
    );
    assert_eq!(outcome.results, Some(2));
    assert_eq!(fake.asked(), ["definition 2:1 Some(\"total\")"]);
    let refs = call(&project, "references", &at_total(), &Cancel::new()).unwrap();
    assert_eq!(refs.results, Some(2));
}

#[test]
fn a_call_without_a_symbol_or_with_nothing_found_says_so() {
    let fake = Arc::new(Fake::default());
    let project = project("empty", Some(fake));
    let missing = call(
        &project,
        "definition",
        &json!({"path": "src/lib.rs", "line": 2}),
        &Cancel::new(),
    );
    assert_eq!(missing.err(), Some(ToolNote::MissingField("symbol".into())));
    let none = call(&project, "references", &at_total(), &Cancel::new()).unwrap();
    assert_eq!(
        (none.content.as_str(), none.results),
        (super::super::NO_MATCHES, Some(0))
    );
}

#[test]
fn a_cancelled_turn_cancels_the_request() {
    let (waiting, asked) = std::sync::mpsc::channel();
    let fake = Arc::new(Fake {
        silent: true,
        waiting: Some(Mutex::new(waiting)),
        ..Fake::default()
    });
    let project = project("cancel", Some(fake.clone()));
    let cancel = Cancel::new();
    let later = cancel.clone();
    let stopper = std::thread::spawn(move || {
        asked.recv().unwrap();
        later.cancel();
    });
    let outcome = call(&project, "definition", &at_total(), &cancel);
    stopper.join().unwrap();
    assert_eq!(outcome.err(), Some(ToolNote::Withdrawn));
    assert_eq!(fake.asked().last().map(String::as_str), Some("cancelled"));
}

#[test]
fn applying_an_action_with_a_server_command_asks_on_its_own() {
    let fake = Arc::new(Fake {
        actions: vec![
            CodeAction {
                id: 7,
                title: "Import x".into(),
                kind: Some("quickfix".into()),
                edits: true,
                command: None,
            },
            CodeAction {
                id: 8,
                title: "Extract function".into(),
                kind: Some("refactor.extract".into()),
                edits: false,
                command: Some("server.extract".into()),
            },
        ],
        ..Fake::default()
    });
    let project = project("actions", Some(fake.clone()));
    let listed = call(
        &project,
        "code_actions",
        &json!({"path": "src/lib.rs", "line": 2}),
        &Cancel::new(),
    )
    .unwrap();
    assert_eq!(
        listed.content,
        "7: Import x [quickfix]\n8: Extract function [refactor.extract] (runs the server command server.extract)"
    );
    let (plain, _) = checked("apply_code_action", &json!({"id": 7}), &project.workspace).unwrap();
    let (command, _) = checked("apply_code_action", &json!({"id": 8}), &project.workspace).unwrap();
    assert!(matches!(plain, Action::Write { inside: true, .. }), "{plain:?}");
    assert!(
        matches!(&command, Action::ServerCommand { command, inside: true, .. } if command == "server.extract"),
        "{command:?}"
    );
    let edits_allowed = Policy {
        profile: Profile::Write,
        approval: Approval::Edits,
        sandbox: false,
        rules: vec![Rule::Edits],
        order: false,
        grants: Vec::new(),
    };
    assert_eq!(edits_allowed.decide(&plain), Verdict::Allow);
    assert!(
        matches!(edits_allowed.decide(&command), Verdict::Ask { rule: None, .. }),
        "no stored rule covers a server command"
    );
    let reading = Policy {
        profile: Profile::Ask,
        ..edits_allowed.clone()
    };
    assert!(matches!(reading.decide(&command), Verdict::Deny(_)));
    let all = Policy {
        approval: Approval::All,
        ..edits_allowed
    };
    assert_eq!(all.decide(&plain), Verdict::Allow);
    assert!(
        matches!(all.decide(&command), Verdict::Ask { rule: None, .. }),
        "a server command asks even where everything runs on its own (E361)"
    );

    call(&project, "apply_code_action", &json!({"id": 8}), &Cancel::new()).unwrap();
    call(&project, "apply_code_action", &json!({"id": 7}), &Cancel::new()).unwrap();
    assert_eq!(&fake.asked()[1..], ["apply 8 true", "apply 7 false"]);
    assert_eq!(
        head("apply_code_action", &json!({"id": 8}), &project.workspace),
        "Extract function"
    );

    call(
        &project,
        "code_actions",
        &json!({"path": "src/lib.rs", "line": 1}),
        &Cancel::new(),
    )
    .unwrap();
    assert!(
        checked("apply_code_action", &json!({"id": 8}), &project.workspace).is_ok(),
        "a new listing keeps what it lists"
    );
}

#[test]
fn a_rename_reports_each_file_and_a_stale_one_applies_nothing() {
    let fake = Arc::new(Fake {
        changed: Some(Ok(Changed {
            files: Vec::new(),
            ran: None,
            skipped: None,
        })),
        ..Fake::default()
    });
    let project = project("rename", Some(fake));
    let root = project.workspace.root().to_path_buf();
    let input = json!({"path": "src/lib.rs", "line": 2, "symbol": "total", "new_name": " sum "});
    let (action, path) = checked("rename", &input, &project.workspace).unwrap();
    assert!(matches!(action, Action::Write { inside: true, .. }), "{action:?}");
    assert_eq!(path, Some(root.join("src/lib.rs")));
    let nothing = call(&project, "rename", &input, &Cancel::new()).unwrap();
    assert_eq!(nothing.content, "No file changed.");

    let renamed = Project {
        workspace: project.workspace.clone().with_language(Arc::new(Fake {
            changed: Some(Ok(Changed {
                files: vec![(root.join("src/lib.rs"), 2), (root.join("src/main.rs"), 1)],
                ran: None,
                skipped: Some("server.cleanup".into()),
            })),
            ..Fake::default()
        })),
        _dir: ide_core::testing::scratch("agent-language-rename-2"),
    };
    let done = call(&renamed, "rename", &input, &Cancel::new()).unwrap();
    assert_eq!(
        done.content,
        "Changed 2 files:\nsrc/lib.rs (2 edits)\nsrc/main.rs (1 edit)\nThe action also names the server command \
         server.cleanup, which did not run without approval."
    );

    let stale = Project {
        workspace: project.workspace.clone().with_language(Arc::new(Fake {
            changed: Some(Err(LanguageError::Stale(root.join("src/lib.rs")))),
            ..Fake::default()
        })),
        _dir: ide_core::testing::scratch("agent-language-rename-3"),
    };
    assert_eq!(
        call(&stale, "rename", &input, &Cancel::new()).err(),
        Some(ToolNote::Stale("src/lib.rs".into()))
    );
    let outside = Project {
        workspace: project.workspace.clone().with_language(Arc::new(Fake {
            changed: Some(Err(LanguageError::NoSymbol)),
            ..Fake::default()
        })),
        _dir: ide_core::testing::scratch("agent-language-rename-4"),
    };
    assert_eq!(
        call(&outside, "rename", &input, &Cancel::new()).err(),
        Some(ToolNote::NoSymbol {
            path: "src/lib.rs".into(),
            line: 2,
            symbol: "total".into()
        })
    );
}

#[test]
fn places_outside_the_project_or_in_credentials_come_without_their_text_and_credentials_are_never_asked_about() {
    let dir = ide_core::testing::scratch("agent-language-guarded");
    for folder in ["project/src", "home/.ssh", "elsewhere"] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
    }
    std::fs::write(dir.join("project/src/lib.rs"), "use x;\n\tlet größe = total(1);\n").unwrap();
    std::fs::write(dir.join("home/.netrc"), "machine x password hunter2\n").unwrap();
    std::fs::write(dir.join("elsewhere/a.rs"), "let token = \"outside\";\n").unwrap();
    std::os::unix::fs::symlink(dir.join("elsewhere/a.rs"), dir.join("project/src/linked.rs")).unwrap();
    let place = |path: PathBuf, text: Option<&str>| Location {
        path,
        line: 1,
        utf16: 0,
        text: text.map(str::to_string),
    };
    let fake = Arc::new(Fake {
        places: vec![
            place(dir.join("home/.netrc"), Some("machine x password hunter2")),
            place(dir.join("elsewhere/a.rs"), None),
            place(dir.join("project/src/linked.rs"), None),
        ],
        ..Fake::default()
    });
    let home = vec![("HOME".to_string(), dir.join("home").display().to_string())];
    let project = Project {
        workspace: Workspace::new(&dir.join("project"), home, Supervisor::new(), Http::new())
            .unwrap()
            .with_language(fake),
        _dir: dir,
    };
    let outcome = call(&project, "references", &at_total(), &Cancel::new()).unwrap();
    assert!(
        !outcome.content.contains("hunter2") && !outcome.content.contains("outside"),
        "{}",
        outcome.content
    );
    assert_eq!(outcome.results, Some(3));
    for name in ["references", "rename"] {
        let input = json!({"path": "~/.netrc", "line": 1, "symbol": "machine", "new_name": "m"});
        assert!(
            matches!(
                checked(name, &input, &project.workspace),
                Err(ToolNote::Refused(crate::policy::Refusal::Secret(_)))
            ),
            "{name}"
        );
    }
}
