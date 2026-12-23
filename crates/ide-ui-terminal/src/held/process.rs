//! The program a terminal view runs and what the view keeps of what it reported.

pub(crate) mod title;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;

use ide_terminal::{Program, Session};

use self::title::Title;

/// The program a terminal view runs and what the view keeps of what it reported.
pub(crate) struct Process {
    pub(crate) session: RefCell<Option<Session>>,
    /// What runs instead of the login shell, as a profile or `open -a` with a command asks.
    pub(crate) program: RefCell<Option<Program>>,
    /// The session runs elsewhere, as in a remote workspace, so a program in it may not name files of this Mac
    /// for the graphics protocols (R31).
    pub(crate) remote: Cell<bool>,
    /// The working directory the shell last reported, else the one it started in.
    pub(crate) cwd: RefCell<PathBuf>,
    pub(crate) title: Title,
    /// How many prompts the shell has shown.
    pub(crate) prompts: Cell<usize>,
    /// The program ended.
    pub(crate) exited: Cell<bool>,
    /// The server's terminal the view joins when it starts.
    pub(crate) rejoin: Cell<Option<u64>>,
    /// The server's terminal the session shows.
    pub(crate) relayed: Cell<Option<u64>>,
    /// The name of the terminal in the server of a remote workspace's host, which the view joins again by it.
    pub(crate) remote_name: Cell<Option<u64>>,
}

impl Process {
    pub(crate) fn new(cwd: PathBuf) -> Process {
        Process {
            session: RefCell::new(None),
            program: RefCell::new(None),
            remote: Cell::new(false),
            cwd: RefCell::new(cwd),
            title: Title::default(),
            prompts: Cell::new(0),
            exited: Cell::new(false),
            rejoin: Cell::new(None),
            relayed: Cell::new(None),
            remote_name: Cell::new(None),
        }
    }

    /// Runs `f` with the session once it has started.
    pub(crate) fn with<R>(&self, f: impl FnOnce(&Session) -> R) -> Option<R> {
        self.session.borrow().as_ref().map(f)
    }

    pub(crate) fn started(&self) -> bool {
        self.session.borrow().is_some()
    }

    pub(crate) fn rejoin(&self, id: u64) {
        self.rejoin.set(Some(id));
    }

    pub(crate) fn rejoins(&self) -> Option<u64> {
        self.rejoin.get()
    }

    pub(crate) fn server_terminal(&self) -> Option<u64> {
        self.relayed.get()
    }

    pub(crate) fn set_remote_name(&self, name: u64) {
        self.remote_name.set(Some(name));
    }

    pub(crate) fn remote_name(&self) -> Option<u64> {
        self.remote_name.get()
    }

    pub(crate) fn set_program(&self, program: Program) {
        *self.program.borrow_mut() = Some(program);
    }

    pub(crate) fn runs_command(&self) -> bool {
        self.program.borrow().is_some()
    }

    /// Whether the program is `ssh`, whose files are those of another machine.
    pub(crate) fn runs_ssh(&self) -> bool {
        matches!(self.program.borrow().as_ref(), Some(Program::Ssh(_)))
    }

    pub(crate) fn set_remote(&self) {
        self.remote.set(true);
    }

    pub(crate) fn is_remote(&self) -> bool {
        self.remote.get()
    }

    pub(crate) fn cwd(&self) -> PathBuf {
        self.cwd.borrow().clone()
    }

    /// The path `word` names, relative to `folder`, else to the shell's working directory.
    pub(crate) fn named_in(&self, word: &str, folder: Option<PathBuf>) -> PathBuf {
        match word.strip_prefix("~/") {
            Some(rest) => ide_core::home().join(rest),
            None => folder.unwrap_or_else(|| self.cwd()).join(word),
        }
    }

    pub(crate) fn title(&self) -> &Title {
        &self.title
    }

    #[cfg(feature = "selftest")]
    pub(crate) fn prompts(&self) -> usize {
        self.prompts.get()
    }

    /// Whether the program ended.
    pub(crate) fn exited(&self) -> bool {
        self.exited.get()
    }

    pub(crate) fn selected_text(&self) -> Option<String> {
        self.with(Session::selected_text)
            .flatten()
            .filter(|text| !text.is_empty())
    }
}
