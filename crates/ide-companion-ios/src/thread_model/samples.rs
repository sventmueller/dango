//! Threads, lines, requests and sessions for the tests of this module.

use std::path::{Path, PathBuf};

use ide_companion::{Kind, Line, Request, RequestKind, Role, Session, Status, ThreadView};

use crate::feed::Feed;

pub(super) const NOW: f64 = 1_000_000.0;

pub(super) fn line(id: u64, role: Role, text: &str) -> Line {
    Line {
        id,
        role,
        text: text.into(),
        tool: None,
        streaming: false,
        command: None,
        pictures: 0,
        below: Vec::new(),
    }
}

pub(super) fn request(entry: u64, kind: RequestKind) -> Request {
    Request {
        entry,
        kind,
        title: "Run it?".into(),
        detail: String::new(),
        choices: Vec::new(),
        takes_text: true,
        questions: Vec::new(),
        token: format!("token-{entry}"),
        declinable: true,
    }
}

pub(super) fn session(id: &str) -> Session {
    Session {
        id: id.into(),
        workspace: "w".into(),
        kind: Kind::Agent,
        title: "Fix the build".into(),
        detail: String::new(),
        status: Status::Idle,
        agent: Some("claude".into()),
        finished: 0,
        thread: None,
        command: None,
        tab: None,
    }
}

pub(super) fn view(status: Status, requests: Vec<Request>) -> ThreadView {
    ThreadView {
        session: "s".into(),
        title: "Fix the build".into(),
        agent: "claude-acp".into(),
        status,
        requests,
        ..ThreadView::default()
    }
}

/// A feed that read `view`.
pub(super) fn feed(view: ThreadView) -> Feed {
    let mut feed = Feed::default();
    feed.show(Some(view), NOW);
    feed
}

/// A folder of its own for one test, which goes with it.
pub(super) struct Folder(PathBuf);

impl Folder {
    pub(super) fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("companion-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("a temporary folder");
        Folder(path)
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }

    /// File `name` in the folder with something in it.
    pub(super) fn file(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, b"x").expect("a file in the temporary folder");
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
