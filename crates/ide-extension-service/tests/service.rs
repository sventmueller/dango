//! The service's own program, started as a child process: what it does with a hostile app, and through the client with
//! a real extension.

#![expect(clippy::unwrap_used, clippy::panic, reason = "a failure is the test's report")]

use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_core::testing::{Scratch, scratch};
use ide_document::{Revision, Text};
use ide_extension_host::{
    Access, App, Decision, Error, Extensions, Highlighter, ProcessStarter, Request, Setup, Status, Update,
};
use ide_extension_wire::{Call, Done, Failure, Frame, ToApp, ToService, VERSION, limits};
use ide_extensions::{ExtensionId, Package};
use ide_process::Supervisor;

const PROGRAM: &str = env!("CARGO_BIN_EXE_ide-extension-service");

struct Service {
    child: Child,
    stream: UnixStream,
    _home: Scratch,
}

impl Service {
    fn start() -> Service {
        let home = scratch("ext-service");
        let (stream, theirs) = UnixStream::pair().unwrap();
        let child = Command::new(PROGRAM)
            .arg("--stdin")
            .env("HOME", home.path())
            .stdin(Stdio::from(OwnedFd::from(theirs)))
            .spawn()
            .unwrap();
        Service {
            child,
            stream,
            _home: home,
        }
    }

    fn greeted() -> Service {
        let mut service = Service::start();
        service.send(ToService::Hello { version: VERSION });
        assert_eq!(service.next(), Some(ToApp::Hello { version: VERSION }));
        service
    }

    fn send(&mut self, head: ToService) {
        Frame::new(head).write(&mut self.stream).unwrap();
    }

    fn next(&mut self) -> Option<ToApp> {
        Frame::read(&mut self.stream).unwrap().map(|frame| frame.head)
    }

    fn call(&mut self, id: u64, call: Call, body: &[u8]) -> Result<Done, Failure> {
        let head = ToService::Call { id, call };
        Frame::with(head, body.to_vec()).write(&mut self.stream).unwrap();
        match self.next() {
            Some(ToApp::Done { id: answered, outcome }) if answered == id => outcome,
            other => panic!("no answer: {other:?}"),
        }
    }

    /// Whether the service hangs up and ends by itself.
    fn ends(mut self) -> bool {
        let mut rest = Vec::new();
        let hung_up = self.stream.read_to_end(&mut rest).is_ok_and(|read| read == 0);
        hung_up && self.child.wait().is_ok()
    }
}

#[test]
fn messages_that_are_too_long_unknown_or_out_of_turn_end_the_service() {
    let too_long = [u32::MAX.to_le_bytes(), [0; 4]].concat();
    let long_body = [
        2u32.to_le_bytes(),
        u32::try_from(limits::BODY + 1).unwrap().to_le_bytes(),
    ]
    .concat();
    let unknown = [&2u32.to_le_bytes()[..], &[0; 4], b"{}"].concat();
    for bytes in [too_long, long_body, unknown] {
        let mut service = Service::greeted();
        service.stream.write_all(&bytes).unwrap();
        assert!(service.ends());
    }
    let mut service = Service::greeted();
    service.send(ToService::Hello { version: VERSION });
    assert!(service.ends(), "a second greeting");
    let mut service = Service::start();
    let call = Call::Prepare;
    service.send(ToService::Call { id: 1, call });
    assert!(service.ends(), "a call before the greeting");
}

#[test]
fn broken_code_and_unknown_numbers_are_answers_and_the_service_goes_on() {
    let mut service = Service::greeted();
    assert!(matches!(
        service.call(1, Call::Prepare, b"nothing"),
        Err(Failure::Broken(_))
    ));
    let load = Call::Load {
        extension: 1,
        declared: None,
        work: "/work".into(),
    };
    assert!(matches!(service.call(2, load, b"nothing"), Err(Failure::Broken(_))));
    let edit = Call::Edit {
        document: 1,
        revision: 2,
        edits: Vec::new(),
    };
    assert_eq!(service.call(3, edit, b""), Err(Failure::Unknown));
    let grammar = Call::LoadGrammar {
        grammar: 1,
        name: "birch".into(),
        query: String::new(),
        embeds: String::new(),
    };
    assert!(matches!(
        service.call(4, grammar, b"\0asm\x01\0\0\0"),
        Err(Failure::Broken(_))
    ));
    drop(service.stream);
    assert!(service.child.wait().unwrap().success(), "it ends with the app");
}

/// A user who trusts the folder and refuses every right.
#[derive(Default)]
struct Wary {
    extensions: Mutex<Option<Extensions>>,
    asked: Mutex<Vec<Request>>,
}

impl App for Wary {
    fn access(&self, _: &Path) -> Access {
        Access::Trusted
    }

    fn environment(&self) -> Vec<(String, String)> {
        vec![("PATH".into(), "/usr/bin:/bin".into())]
    }

    fn settings(&self, _: &Path, _: &ide_extension_host::SettingsQuery) -> serde_json::Value {
        serde_json::Value::Null
    }

    fn status(&self, _: &ExtensionId, _: &str, _: &Status) {}

    fn ask(&self, request: Request) {
        self.asked.lock().unwrap().push(request.clone());
        let extensions = self.extensions.lock().unwrap().clone().unwrap();
        let answers: Vec<_> = request
            .rights
            .into_iter()
            .map(|right| (right, Decision::Refused))
            .collect();
        if !answers.is_empty() {
            extensions.decide(&request.extension, &answers).unwrap();
        }
    }

    fn stop(&self, _: &ExtensionId) {}
}

fn extensions(dir: &Path) -> (Extensions, Arc<Wary>) {
    let app = Arc::new(Wary::default());
    let supervisor = Supervisor::new();
    let setup = Setup {
        starter: Box::new(ProcessStarter {
            supervisor: supervisor.clone(),
            program: PROGRAM.into(),
            home: dir.join("home"),
        }),
        app: app.clone(),
        net: Box::new(ide_net::Offline),
        supervisor,
        folder: dir.join("extensions"),
        rights: dir.join("rights.json"),
        tools: dir.join("tools"),
    };
    let extensions = Extensions::new(setup).unwrap();
    *app.extensions.lock().unwrap() = Some(extensions.clone());
    (extensions, app)
}

/// `EXTENSION_SAMPLE` names a folder with the unpacked Kotlin extension; it is not part of the repository.
#[test]
#[ignore = "needs a real extension, named by EXTENSION_SAMPLE"]
fn a_real_extension_colours_and_gives_up_readably_without_rights() {
    let sample = PathBuf::from(std::env::var_os("EXTENSION_SAMPLE").expect("EXTENSION_SAMPLE names no folder"));
    let package = Package::read(&sample, None).unwrap();
    let dir = scratch("ext-sample");
    let (extensions, app) = extensions(&dir);
    assert!(extensions.prepare(&package).unwrap().is_some());

    let highlighter = Highlighter::new(&extensions).unwrap();
    let language = package.languages().unwrap().items.remove(0);
    let grammar = highlighter.grammar(&package, &language).unwrap();
    let (heard, updates) = channel();
    let heard = Mutex::new(heard);
    let text = "package a\n\nfun f(): Int = 1\n".repeat(200);
    let asked = Instant::now();
    highlighter.open(&grammar, &Text::new(&text), Revision::new(1), 0..100, move |update| {
        heard.lock().unwrap().send(update).unwrap();
    });
    match updates.recv_timeout(Duration::from_secs(30)).unwrap() {
        Update::Colours(colours) => {
            assert_eq!((colours.range, colours.revision), (0..100, Revision::new(1)));
            let first = colours.spans[0];
            assert_eq!((first.start, first.end), (0, 7));
            assert!(colours.captures[first.capture as usize].starts_with("keyword"));
        }
        Update::Unavailable(_, error) => panic!("{error} after {:?}", asked.elapsed()),
    }

    let server = package.manifest().language_servers.keys().next().unwrap().clone();
    let refused = extensions.server(&package, &server, dir.path()).unwrap_err();
    assert!(
        matches!(&refused, Error::Extension(Failure::Refused(why)) if why.contains("did not allow")),
        "{refused}"
    );
    assert!(!app.asked.lock().unwrap().is_empty());
    extensions.shut_down();
}
