//! A terminal view's shell: starting it, what it reports, and what the view does about it: the title, the bell, the
//! banners, the end of the program, clearing and selecting.

mod title;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::time::Instant;

use ide_terminal::{Clipboard, Event, Foreground, Mark, Options, Program, Session, WorkingDirectory};
use objc2::DefinedClass;
use objc2_app_kit::NSPasteboard;
use splat_i18n::{t, tf};

use self::title::{Telling, Title};
use super::view::TerminalView;
use crate::Change;
use crate::grid::Grid;
use ide_ui_common::util::main_after;

/// The program a terminal view runs and what the view keeps of what it reported.
pub(crate) struct Process {
    session: RefCell<Option<Session>>,
    /// What runs instead of the login shell, as a profile or `open -a` with a command asks.
    program: RefCell<Option<Program>>,
    /// The session runs elsewhere, as in a remote workspace, so a program in it may not name files of this Mac
    /// for the graphics protocols (R31).
    remote: Cell<bool>,
    /// The working directory the shell last reported, else the one it started in.
    cwd: RefCell<PathBuf>,
    title: Title,
    /// How many prompts the shell has shown.
    prompts: Cell<usize>,
    /// The program ended.
    exited: Cell<bool>,
    /// The server's terminal the view joins when it starts.
    rejoin: Cell<Option<u64>>,
    /// The server's terminal the session shows.
    relayed: Cell<Option<u64>>,
    /// The name of the terminal in the server of a remote workspace's host, which the view joins again by it.
    remote_name: Cell<Option<u64>>,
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

    fn restart(&self, view: &TerminalView, env: &[(String, String)]) {
        if !self.exited.replace(false) {
            return;
        }
        drop(self.session.borrow_mut().take());
        self.spawn(view, env, Vec::new());
    }

    /// What the session of `view` starts with now, before the app's server may take its program.
    pub(crate) fn options(&self, view: &TerminalView) -> Options {
        let config = crate::host::settings_host().config();
        let mut options = Options::new(self.cwd());
        options.palette = view.ivars().appearance.theme().palette.clone();
        options.scrollback = config.terminal.scrollback;
        options.allow_clipboard_read = config.terminal.allow_clipboard_read;
        options.kitty_keyboard = config.terminal.kitty_keyboard;
        if !config.terminal.shell_integration {
            options.shell_integration = None;
        }
        options.ssh_integration = config.terminal.ssh_integration;
        if let Some(program) = self.program.borrow().clone() {
            options.program = program;
        }
        if let Some(size) = Grid::fit(view) {
            options.size = size;
        }
        options
    }

    fn spawn(&self, view: &TerminalView, env: &[(String, String)], restored: Vec<String>) {
        let ivars = view.ivars();
        ivars.blocks.new_session();
        let mut options = self.options(view);
        options.restored = restored;
        ivars.grid.start(view);
        self.relay(view.id(), &mut options, env);
        match Session::spawn(
            &crate::host::sessions_host().spawner(),
            env,
            options,
            crate::listener(view.id()),
        ) {
            Ok(session) => {
                session.focus(ivars.presence.focused());
                session.set_graphics_loader(self.graphics_loader(view));
                if let Some(budget) = crate::host::sessions_host().image_budget() {
                    session.set_image_budget(&budget);
                }
                session.set_images_visible(crate::metal::Metal::in_front(view));
                *self.session.borrow_mut() = Some(session);
                ivars.grid.layout(view);
                if ivars.metal.has_renderer() {
                    ivars.metal.connect_renderer(view);
                } else {
                    ivars.screen.refresh(view, true);
                }
            }
            Err(error) => {
                ide_core::diag::report("starting a terminal", &error);
                view.notify(&tf(
                    "Das Terminal konnte nicht starten: {}",
                    &[&ide_core::explain::Explain::explain(&error)],
                ));
            }
        }
    }

    /// Moves the program into the app's server where it has one, the view then running what joins it.
    fn relay(&self, view: u64, options: &mut Options, env: &[(String, String)]) {
        let known = self.rejoin.take();
        self.relayed.set(None);
        // A remote workspace's shell runs on its machine through helpers of this app, which end with it.
        if self.remote.get() {
            return;
        }
        let Some(relay) = crate::host::sessions_host().relay_view(view, options, env, known) else {
            return;
        };
        if known.is_some() {
            options.restored = Vec::new();
        }
        options.program = relay.program;
        options.shell_integration = None;
        options.ssh_integration = false;
        options.relayed = Some(relay.front);
        self.relayed.set(Some(relay.terminal));
    }

    /// Reacts to what the session reports.
    pub(crate) fn handle(&self, view: &TerminalView, event: Event) {
        let host = crate::host::events_host();
        let id = view.id();
        match event {
            Event::Redraw => {
                view.ivars().screen.redraw_requested(view);
                // A program turns echo off for a password, then writes its prompt, which brings this redraw.
                if view.ivars().presence.focused() {
                    crate::secure::refresh();
                }
            }
            Event::Title(title) => self.set_title(view, title),
            Event::Bell => crate::bell::ring(view),
            Event::ClipboardStore {
                clipboard: Clipboard::Clipboard,
                text,
            } => program_copied(view, &text),
            // A Mac has no primary selection, and copying into it on every selection would overwrite the pasteboard.
            Event::ClipboardStore { .. } => {}
            Event::ClipboardLoad(_) => {
                let text = super::clip::text(&NSPasteboard::generalPasteboard()).unwrap_or_default();
                self.with(|session| session.answer_clipboard(&text));
            }
            Event::Marks(marks) => self.marks(view, marks),
            Event::Notification(notification) => host.changed(id, Change::Notification(notification)),
            Event::NotificationClose(tag) => host.changed(id, Change::NotificationClose(tag)),
            Event::NotificationsAlive(tag) => host.changed(id, Change::NotificationsAlive(tag)),
            Event::ProgramStatus(records) => host.changed(id, Change::ProgramStatus(records)),
            Event::Exited(ending) => {
                self.ended(view);
                host.changed(id, Change::Exited(ending));
            }
        }
    }

    /// What one read of the output marked, in order: the field's phases follow each mark, the app hears of each, and
    /// the field, the scrollbar's marks and the suggestion follow once for all of them.
    fn marks(&self, view: &TerminalView, marks: Vec<Mark>) {
        let ivars = view.ivars();
        let (mut field, mut scroll_marks, mut suggest, mut finished) = (false, false, false, false);
        for mark in marks {
            let change = match mark {
                Mark::Prompt => {
                    self.prompts.set(self.prompts.get() + 1);
                    ivars.field.phase('A');
                    (field, scroll_marks) = (true, true);
                    Change::Prompt
                }
                Mark::Input => {
                    ivars.field.phase('B');
                    field = true;
                    Change::Input
                }
                Mark::CommandStarted { command } => {
                    ivars.field.phase('C');
                    field = true;
                    Change::CommandStarted(command)
                }
                Mark::CommandFinished { exit_code } => {
                    (scroll_marks, finished) = (true, true);
                    Change::CommandFinished(exit_code)
                }
                Mark::WorkingDirectory(directory) => self.working_directory(view, directory),
                Mark::DevServer(url) => Change::DevServer(url),
                Mark::Progress(progress) => Change::Progress(progress),
                Mark::Notification(notification) => Change::Notification(notification),
                Mark::Shell(report) => {
                    ivars.completer.report(report);
                    suggest = true;
                    continue;
                }
            };
            crate::host::events_host().changed(view.id(), change);
        }
        if field {
            ivars.field.update_soon(view);
        }
        if scroll_marks {
            view.scroll_marks_changed();
        }
        if suggest {
            ivars.raw.suggest(view);
        }
        if finished {
            ivars.blocks.commands_finished(view);
        }
    }

    /// The shell's working directory, here or on another host, as the app hears of it.
    fn working_directory(&self, view: &TerminalView, directory: WorkingDirectory) -> Change {
        let local = directory.is_local();
        view.ivars().completer.set_remote(!local);
        if local {
            *self.cwd.borrow_mut() = directory.path.clone();
            Change::Directory(directory.path)
        } else {
            Change::Elsewhere(directory.path)
        }
    }

    fn ended(&self, view: &TerminalView) {
        self.exited.set(true);
        let ivars = view.ivars();
        ivars.screen.update_blink(view);
        ivars.grid.layout(view);
        ivars.screen.repaint(view);
    }

    fn set_title(&self, view: &TerminalView, title: Option<String>) {
        self.title.set(title);
        self.show_title(view);
    }

    /// Tells the app the title when it changed, at most every so often.
    fn show_title(&self, view: &TerminalView) {
        match self.title.tell(Instant::now()) {
            Telling::Now(title) => crate::host::events_host().changed(view.id(), Change::Title(title)),
            Telling::Later(wait) => {
                let id = view.id();
                main_after(wait, move || {
                    if let Some(view) = crate::find(id) {
                        let process = &view.ivars().process;
                        process.title.waited();
                        process.show_title(&view);
                    }
                });
            }
            Telling::Nothing => {}
        }
    }

    pub(crate) fn clear(&self, view: &TerminalView) {
        self.with(|session| {
            let shell = matches!(session.foreground(), Foreground::Shell(_));
            session.clear(shell && !session.input_modes().alternate_screen);
        });
        view.ivars().screen.refresh(view, true);
    }

    pub(crate) fn select_all(&self, view: &TerminalView) {
        let Some(size) = view.ivars().grid.size() else {
            return;
        };
        self.with(|session| {
            let corner = |line: u16, column: u16| ide_terminal::Point {
                line: usize::from(line),
                column: usize::from(column),
            };
            session.scroll(ide_terminal::Scroll::Top);
            session.select(
                ide_terminal::SelectionKind::Simple,
                corner(0, 0),
                ide_terminal::CellSide::Left,
            );
            session.scroll(ide_terminal::Scroll::Bottom);
            let end = corner(size.lines.saturating_sub(1), size.columns.saturating_sub(1));
            session.extend_selection(end, ide_terminal::CellSide::Right);
        });
        view.ivars().screen.refresh(view, true);
    }

    pub(crate) fn selected_text(&self) -> Option<String> {
        self.with(Session::selected_text)
            .flatten()
            .filter(|text| !text.is_empty())
    }
}

/// A program copied `text` with OSC 52: it replaces the pasteboard only while the user types in this terminal, and
/// says so, as `cat` of a file could otherwise swap what the user copied for a command (Dango B105).
fn program_copied(view: &TerminalView, text: &str) {
    if !view.ivars().presence.focused() {
        return;
    }
    super::clip::store(text);
    view.notify(t("Zwischenablage durch Programm ersetzt"));
}

impl TerminalView {
    /// Whether the shell was started, which a restored terminal does only once it shows.
    pub fn is_started(&self) -> bool {
        self.ivars().process.started()
    }

    /// Starts the shell with the login shell's environment `env`.
    pub fn spawn(&self, env: &[(String, String)]) {
        self.spawn_restored(env, Vec::new());
    }

    /// Whether the program in the terminal ended.
    pub fn has_exited(&self) -> bool {
        self.ivars().process.exited()
    }

    /// Starts the program again in a view whose program ended, as when a remote workspace's connection came back
    /// (E25); nothing while it still runs.
    pub fn restart(&self, env: &[(String, String)]) {
        self.ivars().process.restart(self, env);
    }

    /// Starts the shell like `spawn`, the rows of an earlier session in its place shown above its first prompt (F71).
    pub fn spawn_restored(&self, env: &[(String, String)], restored: Vec<String>) {
        self.ivars().process.spawn(self, env, restored);
    }

    /// Runs `f` with the session once it has started.
    pub fn with_session<R>(&self, f: impl FnOnce(&Session) -> R) -> Option<R> {
        self.ivars().process.with(f)
    }

    /// The title the program set last, if any.
    pub fn title(&self) -> Option<String> {
        self.ivars().process.title().get()
    }

    /// The name VoiceOver reads for the view, with the shell's title once it set one.
    pub fn label(&self) -> String {
        self.ivars().process.title().label()
    }

    /// Shows `text` above the terminal for a few seconds.
    pub fn notify(&self, text: &str) {
        self.ivars().notice.show(self, text);
    }
}

/// Lets go of the session of `view`, a terminal that closes, and with it the screen and history it holds, even while
/// something still holds the view (E327).
pub fn release_session(view: &TerminalView) {
    let session = view.ivars().process.session.borrow_mut().take();
    drop(session);
}

/// What the shell of `view` would start with now, for a host that starts it elsewhere first, as in its server.
pub fn spawn_options(view: &TerminalView) -> Options {
    view.ivars().process.options(view)
}

/// The server no longer has the terminal `view` would join, so it starts as a new one does.
pub fn lost_terminal(view: &TerminalView) {
    view.ivars().process.rejoin.set(None);
}

/// The server's terminal `view` joins when it starts, as a restored one does.
pub fn rejoins(view: &TerminalView) -> Option<u64> {
    view.ivars().process.rejoins()
}
