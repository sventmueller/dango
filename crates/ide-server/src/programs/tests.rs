use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use ide_acp::fixed::Program;
use ide_core::testing::{Scratch, scratch};
use ide_net::Download;

use super::*;

const PROGRAM: &str = "agent\n";
/// The SHA-256 of [`PROGRAM`].
const DIGEST: &str = "d20bc21bb3c7736d8d03ade3ddb4c68b665cdfbca6f6df0f7fdd192f37f59060";

/// A network that gives what `file` holds, once for each word it is sent.
struct Gives {
    file: PathBuf,
    opens: Mutex<Receiver<()>>,
    asked: Arc<AtomicUsize>,
}

impl Net for Gives {
    fn get(&self, _: &str, _: &str) -> io::Result<Download> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.opens.lock().unwrap().recv().map_err(io::Error::other)?;
        let bytes = std::fs::read(&self.file)?;
        Ok(Download {
            length: None,
            body: Box::new(io::Cursor::new(bytes)),
        })
    }
}

struct Fixture {
    dir: Scratch,
    programs: Programs,
    opens: Sender<()>,
    asked: Arc<AtomicUsize>,
}

/// A server for which there is a build of Claude alone.
fn fixture(name: &str) -> Fixture {
    let (dir, programs, asked) = (scratch(name), Programs::default(), Arc::<AtomicUsize>::default());
    let (opens, opened) = channel();
    let net = Gives {
        file: dir.join("file"),
        opens: Mutex::new(opened),
        asked: Arc::clone(&asked),
    };
    let fixed = Fixed {
        id: "claude".into(),
        version: "1.0.0".into(),
        url: "https://example.test/claude".into(),
        sha256: DIGEST.into(),
        programs: vec![Program {
            place: "claude".into(),
            sha256: DIGEST.into(),
        }],
    };
    programs.keep(Source {
        installs: Installs::new(dir.join(FOLDER)),
        net: Arc::new(net),
        environment: Box::new(|| vec![("PATH".into(), "/nowhere".into())]),
        builds: Box::new(move |agent| (agent == Agent::Claude).then(|| fixed.clone())),
    });
    Fixture {
        dir,
        programs,
        opens,
        asked,
    }
}

impl Fixture {
    /// Lets the network give `text` to the next `times` that ask.
    fn gives(&self, text: &str, times: usize) {
        std::fs::write(self.dir.join("file"), text).unwrap();
        for _ in 0..times {
            self.opens.send(()).unwrap();
        }
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }

    fn rests(&self) {
        self.programs.waited(Agent::Claude, &Cancel::new()).unwrap();
    }
}

#[test]
fn an_agent_is_loaded_once_a_role_needs_it_and_not_before() {
    let fixture = fixture("programs-loaded");
    let programs = &fixture.programs;
    assert_eq!(programs.offers(Agent::Claude), Ok(()));
    assert!(matches!(programs.offers(Agent::Codex), Err(NotOffered::NoBuild(_))));
    assert!(!programs.has(Agent::Claude) && !programs.is_loading(Agent::Claude));
    assert_eq!(fixture.asked(), 0, "a look at the choice loads nothing");
    for _ in 0..2 {
        assert_eq!(programs.program(Agent::Claude), Err(NotOffered::Loading(Agent::Claude)));
    }
    programs.want(Agent::Claude);
    let stopped = Cancel::new();
    stopped.cancel();
    let early = programs.ready(Agent::Claude, &stopped);
    assert_eq!(early, Err(NotOffered::Loading(Agent::Claude)));
    fixture.gives(PROGRAM, 1);
    let program = programs.ready(Agent::Claude, &Cancel::new()).unwrap();
    assert_eq!(std::fs::read_to_string(&program).unwrap(), PROGRAM);
    assert!(program.starts_with(fixture.dir.join(FOLDER)));
    assert_eq!(programs.program(Agent::Claude), Ok(program));
    assert_eq!(fixture.asked(), 1);
}

#[test]
fn a_failure_is_told_once_and_the_next_need_loads_again() {
    let fixture = fixture("programs-failed");
    let programs = &fixture.programs;
    fixture.gives("something else\n", 2);
    programs.want(Agent::Claude);
    fixture.rests();
    let failed = programs.program(Agent::Claude);
    assert!(
        matches!(failed, Err(NotOffered::NotLoaded(Agent::Claude, _))),
        "{failed:?}"
    );
    assert!(!programs.has(Agent::Claude));
    let failed = programs.ready(Agent::Claude, &Cancel::new());
    assert!(
        matches!(failed, Err(NotOffered::NotLoaded(Agent::Claude, _))),
        "{failed:?}"
    );
    assert_eq!(fixture.asked(), 2);
    fixture.gives(PROGRAM, 1);
    assert_eq!(programs.program(Agent::Claude), Err(NotOffered::Loading(Agent::Claude)));
    fixture.rests();
    assert!(programs.program(Agent::Claude).is_ok());
}

#[test]
fn a_program_that_was_changed_is_replaced_before_it_starts() {
    let fixture = fixture("programs-changed");
    let programs = &fixture.programs;
    fixture.gives(PROGRAM, 2);
    let program = programs.ready(Agent::Claude, &Cancel::new()).unwrap();
    std::fs::remove_file(&program).unwrap();
    std::fs::write(&program, "another agent\n").unwrap();
    assert_eq!(programs.program(Agent::Claude), Err(NotOffered::Loading(Agent::Claude)));
    assert_eq!(programs.ready(Agent::Claude, &Cancel::new()), Ok(program.clone()));
    assert_eq!(std::fs::read_to_string(&program).unwrap(), PROGRAM);
    assert_eq!(fixture.asked(), 2);
}

#[test]
fn the_named_builds_are_the_versions_that_proved_the_hull() {
    for agent in [Agent::Claude, Agent::Codex, Agent::OpenCode] {
        let fixed = Fixed::of(agent.command()).expect("this system has a build");
        assert_eq!(agent.versions(), [fixed.version.as_str()]);
    }
}
