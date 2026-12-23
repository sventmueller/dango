use std::collections::HashMap;

use ide_lsp::lsp_types::{CreateFile, OptionalVersionedTextDocumentIdentifier, RenameFile, TextDocumentEdit, TextEdit};
use ide_ui_common::workspace_host::WorkspaceId;

use super::*;

fn uri_of(path: &str) -> Uri {
    uri::from_path(Path::new(path))
}

fn edit(at: &str) -> TextEdit {
    TextEdit::new(Range::new(Position::new(0, 0), Position::new(0, 1)), at.into())
}

#[test]
fn an_edit_counts_its_changes_per_file_and_each_file_operation() {
    let plain = WorkspaceEdit {
        changes: Some(HashMap::from([(uri_of("/w/a.rs"), vec![edit("x"), edit("y")])])),
        ..WorkspaceEdit::default()
    };
    assert_eq!(touched(&plain), [(uri_of("/w/a.rs"), 2)]);
    let operations = WorkspaceEdit {
        document_changes: Some(DocumentChanges::Operations(vec![
            DocumentChangeOperation::Edit(TextDocumentEdit {
                text_document: OptionalVersionedTextDocumentIdentifier {
                    uri: uri_of("/w/a.rs"),
                    version: None,
                },
                edits: vec![ide_lsp::lsp_types::OneOf::Left(edit("z"))],
            }),
            DocumentChangeOperation::Op(ResourceOp::Create(CreateFile {
                uri: uri_of("/w/new.rs"),
                options: None,
                annotation_id: None,
            })),
            DocumentChangeOperation::Op(ResourceOp::Rename(RenameFile {
                old_uri: uri_of("/w/a.rs"),
                new_uri: uri_of("/elsewhere/a.rs"),
                options: None,
                annotation_id: None,
            })),
        ])),
        ..WorkspaceEdit::default()
    };
    assert_eq!(
        touched(&operations),
        [
            (uri_of("/w/a.rs"), 2),
            (uri_of("/w/new.rs"), 1),
            (uri_of("/elsewhere/a.rs"), 1)
        ],
        "a rename touches both of its paths"
    );
}

#[test]
fn the_project_is_named_as_the_window_names_it_and_by_its_real_path() {
    let dir = ide_core::testing::scratch("lsp-agent-paths");
    std::fs::create_dir_all(dir.join("real/src")).unwrap();
    std::os::unix::fs::symlink(dir.join("real"), dir.join("linked")).unwrap();
    let paths = Paths {
        root: dir.join("linked"),
        real_root: RealPaths::default(),
    };
    let real = dir.path().canonicalize().unwrap().join("real/src/a.rs");
    assert_eq!(paths.to_window(&real), dir.join("linked/src/a.rs"));
    assert_eq!(paths.to_real(&dir.join("linked/src/a.rs")), real);
    assert_eq!(paths.to_real(Path::new("/usr/lib/x.rs")), Path::new("/usr/lib/x.rs"));
    assert_eq!(paths.to_window(Path::new("/usr/lib/x.rs")), Path::new("/usr/lib/x.rs"));
}

#[test]
fn a_fingerprint_tells_texts_apart() {
    assert_eq!(fingerprint("a"), fingerprint("a"));
    assert_ne!(fingerprint("a"), fingerprint("b"));
}

#[test]
fn a_file_held_for_a_change_must_still_be_on_disk_what_it_is_held_with() {
    let scratch = ide_core::testing::scratch("agent-tools-held");
    let file = scratch.join("a.rs");
    std::fs::write(&file, "fn total() {}\n").unwrap();
    let borrowed = |text: &str| Held::Borrowed(file.clone(), text.to_string());
    assert!(borrowed("fn total() {}\n").on_disk());
    let document = ide_document::Document::open(&file).unwrap();
    let clean = Held::Clean(file.clone(), document.disk_probe().unwrap());
    assert!(clean.on_disk());
    std::fs::write(&file, "fn sum() {}\n").unwrap();
    assert!(
        !borrowed("fn total() {}\n").on_disk(),
        "the agent wrote the file since the server read it"
    );
    assert!(!clean.on_disk(), "the editor has not read the file again yet");
    std::fs::remove_file(&file).unwrap();
    assert!(!borrowed("fn sum() {}\n").on_disk());
    assert_eq!(clean.path(), file);
}

/// The app as the agent's language tools reach it in these tests: no editors, and only folders named `trusted`
/// trusted.
struct Trusting;

impl crate::host::EditorsHost for Trusting {
    fn find_editor(&self, _: crate::EditorSerial) -> Option<Box<dyn crate::editor::Editor>> {
        None
    }

    fn all_editors(&self) -> Vec<Box<dyn crate::editor::Editor>> {
        Vec::new()
    }

    fn editor_in(&self, _: WorkspaceId, _: &Path) -> Option<Box<dyn crate::editor::Editor>> {
        None
    }

    fn when_editor_ready(&self, _: WorkspaceId, _: &Path, _: crate::editor::Ready) -> bool {
        false
    }
}

impl crate::host::AppearanceHost for Trusting {
    fn code_font(&self, size: f64) -> objc2::rc::Retained<objc2_app_kit::NSFont> {
        objc2_app_kit::NSFont::systemFontOfSize(size)
    }

    fn palette_color(&self, _: splat_markdown::highlight::Token) -> objc2::rc::Retained<objc2_app_kit::NSColor> {
        objc2_app_kit::NSColor::textColor()
    }
}

impl crate::host::CopyHost for Trusting {}

impl crate::host::Host for Trusting {
    fn state(&self) -> Rc<LspState> {
        Rc::default()
    }

    fn show_hierarchy(&self, _: WorkspaceId, _: crate::Hierarchy) {}

    fn is_trusted(&self, folder: &Path) -> bool {
        folder.ends_with("trusted")
    }
}

/// A project folder the test host trusts, with `src/lib.rs` holding `text`; the scratch folder, the project as the
/// window names it and the file by its real path.
pub(super) fn project(name: &str, text: &str) -> (ide_core::testing::Scratch, PathBuf, PathBuf) {
    crate::host::install(&Trusting);
    let scratch = ide_core::testing::scratch(name);
    let root = scratch.join("trusted");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/lib.rs"), text).unwrap();
    let real = root.canonicalize().unwrap().join("src/lib.rs");
    (scratch, root, real)
}

/// A server that never finishes starting, so that every request to it is refused at once.
pub(super) fn starting_server() -> Server {
    let mut config = ide_lsp::ServerConfig::new("stub", Path::new("/bin/sleep"), &std::env::temp_dir(), vec![]);
    config.args = vec!["30".into()];
    config.restart.max_restarts = 0;
    config.stop_grace = std::time::Duration::from_millis(100);
    Server::start(&ide_process::Supervisor::new(), config, |_| {}).unwrap()
}

/// Adds a slot of `language` at `root` in the window folder `folder` of `state`, in `server`'s state.
pub(super) fn add_slot(state: &LspState, folder: &Path, language: ide_lsp::Language, server: State) {
    let slot = Rc::new(crate::held::servers::Slot {
        id: next_id(state),
        language,
        root: folder.to_path_buf(),
        state: std::cell::RefCell::new(server),
        progress: std::cell::RefCell::default(),
        #[cfg(feature = "selftest")]
        progress_at: std::cell::Cell::new(None),
        message: std::cell::RefCell::new(None),
        hold: std::cell::Cell::default(),
        timer: std::cell::Cell::new(false),
    });
    crate::servers::workspace_or_new(state, folder)
        .slots
        .borrow_mut()
        .push(slot);
}

/// The tools of the agent `owner` for the project at `root`, never dropped: their state belongs to the main thread,
/// which a test does not run.
pub(super) fn inner(root: &Path, owner: u64) -> Arc<Inner> {
    // SAFETY: The marker only binds a state of its own, which nothing reaches off the main thread and which is never
    // dropped, as the tools are leaked.
    let mtm = unsafe { MainThreadMarker::new_unchecked() };
    let inner = Arc::new(Inner {
        owner,
        paths: Arc::new(Paths {
            root: root.to_path_buf(),
            real_root: RealPaths::default(),
        }),
        state: MainThreadBound::new(Rc::new(LspState::default()), mtm),
    });
    Box::leak(Box::new(inner.clone()));
    inner
}

pub(super) fn at(path: &Path, line: u32, symbol: Option<&str>) -> At {
    At {
        path: path.to_path_buf(),
        line,
        symbol: symbol.map(str::to_string),
        occurrence: 1,
    }
}

/// A channel that takes a reply, which the tests read without waiting: everything they reach answers at once.
pub(super) fn replies<T: Send + 'static>() -> (Reply<T>, std::sync::mpsc::Receiver<Result<T, LanguageError>>) {
    let (sender, receiver) = std::sync::mpsc::channel();
    (
        Box::new(move |answer| {
            let _ = sender.send(answer);
        }),
        receiver,
    )
}

const LIB: &str = "fn total() -> u32 {\n    total() + 1\n}\n";

#[test]
fn the_servers_of_a_file_are_the_running_ones_of_its_trusted_folder() {
    let (_scratch, root, _) = project("agent-tools-servers", LIB);
    let state = LspState::default();
    let file = root.join("src/lib.rs");
    assert!(servers_of(&state, &file).is_none(), "no workspace yet");
    add_slot(&state, &root, ide_lsp::Language::Rust, State::Failed("gone".into()));
    assert!(servers_of(&state, &file).is_none(), "nothing runs");
    let server = starting_server();
    add_slot(&state, &root, ide_lsp::Language::Rust, State::Running(server));
    add_slot(&state, &root, ide_lsp::Language::Go, State::Running(starting_server()));
    let (servers, folder, language_id) = servers_of(&state, &file).unwrap();
    assert_eq!((servers.len(), folder, language_id.as_str()), (1, root.clone(), "rust"));
    assert!(servers_of(&state, &root.join("notes.unknown-kind")).is_none());
    let outside = root.parent().unwrap().join("untrusted");
    add_slot(
        &state,
        &outside,
        ide_lsp::Language::Rust,
        State::Running(starting_server()),
    );
    assert!(
        servers_of(&state, &outside.join("a.rs")).is_none(),
        "an untrusted folder serves nothing"
    );
}

#[test]
fn a_request_opens_its_file_on_the_servers_and_finds_the_symbol_on_its_line() {
    let (_scratch, root, real) = project("agent-tools-found", LIB);
    let state = LspState::default();
    let server = starting_server();
    add_slot(&state, &root, ide_lsp::Language::Rust, State::Running(server.clone()));
    let inner = inner(&root, 1);
    let found = inner.found(&state, &at(&real, 2, Some("total")), Some(LIB)).unwrap();
    assert_eq!(found.range, Range::new(Position::new(1, 4), Position::new(1, 9)));
    assert_eq!(
        (found.folder.as_path(), found.real.as_path()),
        (root.as_path(), real.as_path())
    );
    assert!(server.is_borrowed(&found.uri) && found.unchanged());
    let line = inner.found(&state, &at(&real, 3, None), Some(LIB)).unwrap();
    assert_eq!(
        line.range,
        Range::new(Position::new(2, 0), Position::new(2, 1)),
        "the whole line"
    );
    let missing = |request: At| inner.found(&state, &request, Some(LIB)).err();
    assert_eq!(
        missing(at(&real, 9, None)),
        Some(LanguageError::NoSymbol),
        "past the end"
    );
    assert_eq!(missing(at(&real, 2, Some("sum"))), Some(LanguageError::NoSymbol));
    let written = "fn sum() -> u32 {\n    1\n}\n";
    let again = inner.found(&state, &at(&real, 1, Some("sum")), Some(written)).unwrap();
    assert_eq!(
        server.text(&again.uri).as_deref(),
        Some(written),
        "a file the agent wrote since is read again"
    );
    assert!(!found.unchanged(), "the text the first request was about is gone");
    let unread = real.with_file_name("other.rs");
    assert_eq!(
        inner.found(&state, &at(&unread, 1, None), None).err(),
        Some(LanguageError::NoServer),
        "a file no server holds and that could not be read"
    );
    let elsewhere = root.parent().unwrap().join("x.rs");
    assert_eq!(
        inner.found(&state, &at(&elsewhere, 1, None), None).err(),
        Some(LanguageError::NoServer)
    );
}

/// A request at `at` on the servers of `state`.
pub(super) fn found(inner: &Arc<Inner>, state: &LspState, at: &At, text: &str) -> Found {
    inner.found(state, at, Some(text)).unwrap()
}

#[test]
fn the_places_a_server_names_carry_their_line_where_a_server_holds_the_file() {
    let (_scratch, root, real) = project("agent-tools-places", LIB);
    let state = LspState::default();
    add_slot(
        &state,
        &root,
        ide_lsp::Language::Rust,
        State::Running(starting_server()),
    );
    let inner = inner(&root, 1);
    let found = found(&inner, &state, &at(&real, 2, Some("total")), LIB);
    let unheld = uri::from_path(&root.join("src/other.rs"));
    let foreign: Uri = "untitled:Untitled-1".parse().unwrap();
    let links = vec![
        (found.uri.clone(), Position::new(1, 4)),
        (unheld, Position::new(0, 0)),
        (foreign, Position::new(0, 0)),
        (found.uri.clone(), Position::new(0, 3)),
    ];
    let places = located(&found, Ok(links)).unwrap();
    assert_eq!(places.len(), 3, "a place that is no file is left out");
    assert_eq!(
        (
            &places[0].path,
            places[0].line,
            places[0].utf16,
            places[0].text.as_deref()
        ),
        (&real, 2, 4, Some("    total() + 1"))
    );
    assert_eq!(places[1].text, None, "no server holds the file");
    assert_eq!(places[2].text.as_deref(), Some("fn total() -> u32 {"));
    assert_eq!(
        located(&found, Err(ide_lsp::Error::Cancelled)),
        Err(LanguageError::Cancelled)
    );
    assert_eq!(
        located(&found, Err(ide_lsp::Error::NotRunning)),
        Err(LanguageError::Failed(ide_lsp::Error::NotRunning.to_string()))
    );
}

#[test]
fn a_request_goes_to_the_first_server_that_offers_it_and_fails_with_the_last_refusal() {
    let cancel = Cancellation::new();
    assert_eq!(
        first_offering(&[], &cancel, |_| Err(ide_lsp::Error::NotRunning)),
        Err(LanguageError::NoServer)
    );
    let servers = [starting_server(), starting_server()];
    let mut asked = 0;
    let refused = first_offering(&servers, &cancel, |_| {
        asked += 1;
        Err(ide_lsp::Error::Unsupported("textDocument/rename"))
    });
    assert_eq!(asked, 2, "a server that does not offer it hands on to the next");
    assert_eq!(
        refused,
        Err(LanguageError::Failed(
            ide_lsp::Error::Unsupported("textDocument/rename").to_string()
        ))
    );
    let mut asked = 0;
    let failed = first_offering(&servers, &cancel, |server| {
        asked += 1;
        server.definition(&uri_of("/w/a.rs"), Position::new(0, 0), |_| {})
    });
    assert_eq!(asked, 1, "any other failure ends the request");
    assert!(matches!(failed, Err(LanguageError::Failed(_))), "{failed:?}");
}

#[test]
fn a_request_no_server_takes_answers_with_why() {
    let (_scratch, root, real) = project("agent-tools-ask", LIB);
    let state = LspState::default();
    add_slot(
        &state,
        &root,
        ide_lsp::Language::Rust,
        State::Running(starting_server()),
    );
    let inner = inner(&root, 1);
    let (reply, heard) = replies::<Vec<Location>>();
    ask_first(
        found(&inner, &state, &at(&real, 2, Some("total")), LIB),
        &Cancellation::new(),
        reply,
        |server, uri, position, done| {
            server.references(uri, position, true, move |answer| {
                done(answer.map(|places| places.into_iter().map(|l| (l.uri, l.range.start)).collect()));
            })
        },
        |found, answer, reply| reply(located(found, answer)),
    );
    assert!(matches!(heard.try_recv(), Ok(Err(LanguageError::Failed(_)))));
    let (reply, heard) = replies::<Vec<Location>>();
    ask_first(
        found(&inner, &state, &at(&real, 2, Some("total")), LIB),
        &Cancellation::new(),
        reply,
        |_, _, _, done: Done<Vec<(Uri, Position)>>| {
            done(Ok(Vec::new()));
            Err(ide_lsp::Error::Unsupported("textDocument/definition"))
        },
        |found, answer, reply| reply(located(found, answer)),
    );
    assert!(
        heard.try_recv().is_err(),
        "an answer that came first goes to the main thread, not the refusal"
    );
}

/// A workspace edit that changes `uri` once.
pub(super) fn change_of(uri: Uri) -> WorkspaceEdit {
    WorkspaceEdit {
        changes: Some(HashMap::from([(uri, vec![edit("x")])])),
        ..WorkspaceEdit::default()
    }
}

#[test]
fn a_change_is_refused_for_changed_text_and_for_files_outside_the_project() {
    let (_scratch, root, real) = project("agent-tools-apply", LIB);
    let state = LspState::default();
    let server = starting_server();
    add_slot(&state, &root, ide_lsp::Language::Rust, State::Running(server.clone()));
    let inner = inner(&root, 1);
    let found = Arc::new(found(&inner, &state, &at(&real, 2, Some("total")), LIB));
    let refusal = |edit: &WorkspaceEdit| {
        let (sender, heard) = std::sync::mpsc::channel();
        apply(&inner, &found, edit, move |answer| {
            let _ = sender.send(answer);
        });
        heard.try_recv().ok()
    };
    let outside = root.parent().unwrap().join("elsewhere.rs");
    assert_eq!(
        refusal(&change_of(uri::from_path(&outside))),
        Some(Err(LanguageError::Outside(outside)))
    );
    let foreign: Uri = "untitled:Untitled-1".parse().unwrap();
    assert_eq!(
        refusal(&change_of(foreign)),
        Some(Err(LanguageError::Outside(PathBuf::from("untitled:Untitled-1"))))
    );
    assert_eq!(
        refusal(&change_of(found.uri.clone())),
        None,
        "a change within is compared with the disk first, then made on the main thread"
    );
    server.close_borrowed(&found.uri);
    assert_eq!(
        refusal(&change_of(found.uri.clone())),
        Some(Err(LanguageError::Stale(real))),
        "the server no longer holds the text it answered for"
    );
}

#[test]
fn the_tools_hand_every_request_to_the_main_thread() {
    let (_scratch, root, real) = project("agent-tools-requests", LIB);
    let state = Rc::new(LspState::default());
    // SAFETY: The marker only binds the tools' own state, which nothing reaches off the main thread and which is
    // never dropped, as the tools are leaked.
    let tools = agent_language(&state, &root, unsafe { MainThreadMarker::new_unchecked() });
    Box::leak(Box::new(tools.clone()));
    let cancel = Cancellation::new();
    let symbol = || at(&real, 2, Some("total"));
    let (reply, definitions) = replies();
    tools.definition(symbol(), &cancel, reply);
    let (reply, references) = replies();
    tools.references(symbol(), &cancel, reply);
    let (reply, renamed) = replies();
    tools.rename(symbol(), "sum".into(), &cancel, reply);
    let (reply, actions) = replies();
    tools.code_actions(symbol(), &cancel, reply);
    let (reply, applied) = replies();
    tools.apply_code_action(1, false, &cancel, reply);
    assert!(definitions.try_recv().is_err() && references.try_recv().is_err() && renamed.try_recv().is_err());
    assert!(actions.try_recv().is_err() && applied.try_recv().is_err());
}
