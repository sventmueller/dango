//! A terminal session: a program in a PTY, read on a thread of its own, its screen kept for the view.

use std::collections::HashMap;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use ide_core::LockIgnoringPoison;
use ide_core::{ProcessId, Spawner};
use polling::Poller;

use crate::event::Event;
use crate::foreground::{self, Foreground};
use crate::frames::FrameSink;
use crate::input::{
    InputModes, Key, KeyCode, Modifiers, MouseEvent, Wheel, encode_focus, encode_key, encode_mouse, encode_paste,
    encode_wheel,
};
use crate::paste::{self, PasteAction, QuoteStyle};
use crate::pty;
use crate::snapshot::{Palette, Point, Snapshot};
use crate::{integration, io as reader, sys};

mod blocks;
mod copy;
mod format;
mod held;
mod marks;
mod restored;
mod search;
#[cfg(test)]
mod waits;
pub use copy::{RowsText, RowsView};
pub use marks::{ScrollMark, ScrollMarks};

pub use crate::options::{Options, Program, Size};
use crate::shared::{FrameSource, Input, Shared, ViewUpdate};
pub use crate::shown::{
    Block, BlockPart, BlockState, BlocksView, CellSide, FinishedBlock, Found, Scroll, SelectionKind, ShownBlock,
    TypedLine,
};
pub use crate::styled::{Look, StyledRun, StyledText};

/// The most history lines a session keeps, whatever the settings say.
pub(crate) const MAX_SCROLLBACK: usize = 100_000;

/// The most bytes a session's history takes besides its lines, so that rows of many styles, links or combining marks
/// cannot grow it without bound; packed plain text of `MAX_SCROLLBACK` rows at 200 columns takes about a fifth.
pub(crate) const MAX_SCROLLBACK_BYTES: usize = 128 << 20;

/// A program running in a terminal. Dropping the session closes it.
pub struct Session {
    shared: Arc<Shared>,
    input: Sender<Input>,
    poller: Arc<Poller>,
    master: File,
    pid: u32,
    process: ProcessId,
    spawner: Arc<dyn Spawner>,
    close_grace: Duration,
    closed: AtomicBool,
    lock_times: LockClock,
    relayed: Option<crate::tap::Relayed>,
}

/// The longest `Session::snapshot` waited for the screen's lock and then held it, since they were last taken.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LockTimes {
    /// Until the reader thread let the lock go.
    pub wait: Duration,
    /// While the snapshot was taken.
    pub hold: Duration,
}

/// `LockTimes` as nanoseconds.
#[derive(Default)]
struct LockClock {
    wait: AtomicU64,
    hold: AtomicU64,
}

impl LockClock {
    fn note(&self, wait: Duration, hold: Duration) {
        let nanos = |d: Duration| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX);
        self.wait.fetch_max(nanos(wait), Ordering::Relaxed);
        self.hold.fetch_max(nanos(hold), Ordering::Relaxed);
    }

    fn take(&self) -> LockTimes {
        LockTimes {
            wait: Duration::from_nanos(self.wait.swap(0, Ordering::Relaxed)),
            hold: Duration::from_nanos(self.hold.swap(0, Ordering::Relaxed)),
        }
    }
}

impl Session {
    /// Starts `options.program` in a new PTY with `env`, the user's login-shell environment, and registers it with
    /// `spawner`. `listener` hears every `Event` on the session's reader thread and must not block it.
    ///
    /// ```no_run
    /// use std::sync::mpsc::channel;
    ///
    /// use std::sync::Arc;
    ///
    /// use ide_core::{Processes, Spawner};
    /// use ide_terminal::{Event, Options, Program, Session};
    ///
    /// let mut options = Options::new("/tmp");
    /// options.program = Program::Command { program: "/bin/echo".into(), args: vec!["hello".into()] };
    /// options.shell_integration = None;
    /// let (tx, rx) = channel();
    /// let spawner: Arc<dyn Spawner> = Arc::new(Processes::new());
    /// let session = Session::spawn(&spawner, &[], options, move |event| drop(tx.send(event)))?;
    /// while !matches!(rx.recv()?, Event::Exited(_)) {}
    /// assert_eq!(session.visible_text()[0].trim_end(), "hello");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn spawn(
        spawner: &Arc<dyn Spawner>,
        env: &[(String, String)],
        options: Options,
        listener: impl Fn(Event) + Send + Sync + 'static,
    ) -> io::Result<Session> {
        let poller = Arc::new(Poller::new()?);
        let relayed = options.relayed.clone();
        let pty = pty::spawn(&launch(&options, env), &options.size.winsize())?;
        let pid = pty.pid();
        let master = pty.file().try_clone()?;
        let hang_up_master = pty.file().try_clone()?;
        let mut terminal = ide_vt::Terminal::new(options.size.grid(), options.scrollback.min(MAX_SCROLLBACK));
        terminal.grid_mut().set_max_history_bytes(MAX_SCROLLBACK_BYTES);
        let product = ide_core::identity();
        terminal.set_identity(&product.name, &product.version);
        terminal.allow_clipboard_read(options.allow_clipboard_read);
        terminal.set_base_colors(&options.palette.base_colors());
        terminal.set_cell_pixels(u32::from(options.size.cell_width), u32::from(options.size.cell_height));
        terminal.defer_loads(true);
        let shared = Arc::new(Shared::new(terminal, &options, Box::new(listener)));
        let relayed_front = options.relayed.clone();
        let name =
            (relayed_front.as_ref().and_then(|front| front.0.label())).unwrap_or_else(|| label(&options.program));
        let process = spawner.register(pid, &name);
        let shell = i32::try_from(pid).unwrap_or(0);
        let grace = options.close_grace;
        spawner.on_stop(
            process,
            Box::new(move || {
                if let Some(front) = &relayed_front {
                    front.0.stop();
                }
                hang_up(&hang_up_master, shell, grace);
            }),
        );
        let (input, inbox) = channel();
        let reader = reader::Reader::new(pty, Arc::clone(&shared), inbox, Arc::clone(&poller));
        restored::replay(&shared.own, &options.restored);
        shared.publish_modes(&shared.own.lock());
        let thread = reader.start(Arc::clone(spawner), process);
        if let Err(error) = thread {
            spawner.stop(process, grace);
            return Err(error);
        }
        Ok(Session {
            shared,
            input,
            poller,
            master,
            pid,
            process,
            spawner: Arc::clone(spawner),
            close_grace: grace,
            closed: AtomicBool::new(false),
            lock_times: LockClock::default(),
            relayed,
        })
    }

    /// The process number of the program, which leads the terminal's session.
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// The process number of the program the user works in: the server's for a session whose program runs there,
    /// else the one this session started.
    pub fn leader(&self) -> u32 {
        self.relayed
            .as_ref()
            .and_then(|relayed| relayed.0.pid())
            .unwrap_or(self.pid)
    }

    pub fn is_running(&self) -> bool {
        self.shared.running.load(Ordering::Acquire)
    }

    /// Whether the emulator answers the program's queries, such as for the cursor position.
    pub fn set_answers(&self, on: bool) {
        self.shared.answers.store(on, Ordering::Release);
    }

    /// Sends `bytes` to the program's input, leaving the view where it is.
    pub fn write(&self, bytes: impl Into<Vec<u8>>) {
        self.send(bytes.into(), false);
    }

    /// Sends `bytes` to the program as the user typed them, which brings the view back to the live screen once the
    /// reader thread takes them.
    pub fn type_bytes(&self, bytes: impl Into<Vec<u8>>) {
        self.send(bytes.into(), true);
    }

    fn send(&self, bytes: Vec<u8>, typed: bool) {
        if bytes.is_empty() {
            return;
        }
        if self.input.send(Input { bytes, typed }).is_ok() {
            let _ = self.poller.notify();
        }
    }

    /// Sends a key and returns whether it produced any input; typing scrolls back to the live screen.
    pub fn key(&self, key: &Key) -> bool {
        let bytes = encode_key(key, &self.input_modes());
        if bytes.is_empty() {
            return false;
        }
        self.type_bytes(bytes);
        true
    }

    /// Pastes `text`, in bracketed-paste markers when the program asked for them.
    pub fn paste(&self, text: &str) {
        self.type_bytes(encode_paste(text, &self.input_modes()));
    }

    /// Reports a mouse event if the program asked for it; `false` means the view handles it, such as for a selection.
    pub fn mouse(&self, event: &MouseEvent) -> bool {
        match encode_mouse(event, &self.input_modes()) {
            Some(report) => {
                self.write(report);
                true
            }
            None => false,
        }
    }

    /// Turns the wheel by `lines` (positive away from the user) over `point`; the history scrolls once the reader
    /// thread builds the next frame.
    pub fn wheel(&self, lines: i32, point: Point, modifiers: Modifiers) {
        match encode_wheel(lines, point.line, point.column, modifiers, &self.input_modes()) {
            Wheel::Send(bytes) => self.write(bytes),
            Wheel::Scroll(lines) => {
                if !self.request_view_update(|pending| pending.scroll = pending.scroll.saturating_add(lines)) {
                    self.scroll(Scroll::Lines(lines));
                }
            }
        }
    }

    pub fn focus(&self, focused: bool) {
        if let Some(report) = encode_focus(focused, &self.input_modes()) {
            self.write(report);
        }
    }

    /// Changes the size; the program hears of it through SIGWINCH.
    pub fn resize(&self, size: Size) {
        self.shared.resize(size, &self.master);
    }

    /// Asks the reader to use the latest requested grid size, so a live resize need not wait for reflow.
    /// Returns false once the reader has stopped.
    pub fn request_resize(&self, size: Size) -> bool {
        self.request_view_update(|pending| pending.resize = Some(size))
    }

    /// Asks the reader to publish the changed viewport, coalescing requests until the reader wakes.
    /// Returns false once the reader has stopped.
    pub fn request_frame(&self) -> bool {
        self.request_view_update(|_| {})
    }

    fn request_view_update(&self, change: impl FnOnce(&mut ViewUpdate)) -> bool {
        let mut pending = self.shared.view_update.lock_ignoring_poison();
        if !self.is_running() {
            return false;
        }
        let wake = !pending.frame;
        change(&mut pending);
        pending.frame = true;
        drop(pending);
        if wake {
            let _ = self.poller.notify();
        }
        true
    }

    /// Has the renderer on another thread draw the session's frames: `sink` hears on the reader thread when a new one
    /// waits in the returned source. The reader thread builds a first frame at once.
    pub fn render_to(&self, sink: Arc<dyn FrameSink>) -> FrameSource {
        let source = self.attach_renderer(sink);
        self.shared.publish();
        source
    }

    /// Attaches a renderer and asks the reader for its first frame, or publishes it here if the reader has stopped.
    pub fn render_to_when_ready(&self, sink: Arc<dyn FrameSink>) -> FrameSource {
        let source = self.attach_renderer(sink);
        self.rearm();
        if !self.request_frame() {
            self.shared.wake();
        }
        source
    }

    fn attach_renderer(&self, sink: Arc<dyn FrameSink>) -> FrameSource {
        let generation = self.shared.publisher.set_sink(Some(sink));
        FrameSource {
            shared: Arc::clone(&self.shared),
            poller: Arc::clone(&self.poller),
            generation,
        }
    }

    /// Stops publishing frames and drops the latest snapshot while the terminal stays alive.
    pub fn detach_renderer(&self) {
        self.shared.publisher.set_sink(None);
        self.shared.own.lock().forget_drawn();
    }

    /// The latest frame the reader thread built, for what the owner reads of the screen between frames; with no
    /// renderer, none.
    pub fn latest(&self) -> Option<Arc<Snapshot>> {
        self.shared.publisher.latest()
    }

    /// Re-arms `Event::Redraw` without a snapshot, for an owner whose renderer takes the frames.
    pub fn rearm(&self) {
        self.shared.redraw_pending.store(false, Ordering::Release);
    }

    /// Builds a new frame for the renderer now, after the owner changed what shows: scrolled, selected, resized or
    /// recoloured.
    pub fn republish(&self) {
        if self.shared.publisher.has_sink() {
            self.shared.publish();
        }
    }

    /// The visible screen; also re-arms `Event::Redraw`.
    pub fn snapshot(&self) -> Snapshot {
        self.shared.redraw_pending.store(false, Ordering::Release);
        let palette = self.shared.palette.lock_ignoring_poison().clone();
        let asked = Instant::now();
        let mut own = self.shared.own.lock();
        let locked = Instant::now();
        let snapshot = own.snapshot(&palette);
        drop(own);
        self.lock_times.note(locked - asked, locked.elapsed());
        snapshot
    }

    /// The longest `snapshot` waited for the screen's lock and held it since the last call, which starts them anew.
    pub fn take_lock_times(&self) -> LockTimes {
        self.lock_times.take()
    }

    /// The visible lines as plain text, for VoiceOver.
    pub fn visible_text(&self) -> Vec<String> {
        self.shared.own.lock().visible_text()
    }

    pub fn scroll(&self, scroll: Scroll) {
        self.scroll_changed(scroll);
    }

    pub fn scroll_changed(&self, scroll: Scroll) -> bool {
        self.shared.scroll(scroll)
    }

    /// Clears the history and, with `above_cursor`, the lines above the cursor's, which moves that line to the top as a
    /// terminal's Clear command does; the program is not told.
    pub fn clear(&self, above_cursor: bool) {
        {
            let mut own = self.shared.own.lock();
            own.terminal.clear_for_user(above_cursor);
            own.selection = None;
            own.find.forget_matches();
        }
    }

    pub fn select(&self, kind: SelectionKind, point: Point, side: CellSide) {
        self.shared.own.lock().select(kind, point, side);
    }

    pub fn extend_selection(&self, point: Point, side: CellSide) {
        self.shared.own.lock().extend_selection(point, side);
    }

    pub fn clear_selection(&self) {
        self.shared.own.lock().selection = None;
    }

    /// Scrolls to the prompt `step` prompts from the one at the view's top; whether the view moved.
    pub fn jump_to_prompt(&self, step: isize) -> bool {
        self.shared.own.lock().terminal.jump_to_prompt(step)
    }

    pub fn selected_text(&self) -> Option<String> {
        self.shared.own.lock().selected_text()
    }

    /// The input modes the program has switched on, as of the output parsed last; without waiting for the screen.
    pub fn input_modes(&self) -> InputModes {
        self.shared.input_modes()
    }

    pub fn set_palette(&self, palette: Palette) {
        self.shared.own.lock().terminal.set_base_colors(&palette.base_colors());
        *self.shared.palette.lock_ignoring_poison() = palette;
    }

    /// What runs in front: an agent, a remote session, the shell or another program.
    pub fn foreground(&self) -> Foreground {
        match &self.relayed {
            Some(relayed) => relayed.0.foreground(),
            None => foreground::of_terminal(&self.master, ide_core::system::group_members),
        }
    }

    /// [`Session::foreground`] from `processes`, a reading that several terminals share.
    pub fn foreground_among(&self, processes: &ide_core::system::Processes) -> Foreground {
        match &self.relayed {
            Some(relayed) => relayed.0.foreground(),
            None => foreground::of_terminal(&self.master, |group| processes.group_members(group)),
        }
    }

    /// Whether the program waits for a line it does not echo, such as a password.
    pub fn reads_password(&self) -> bool {
        if let Some(relayed) = &self.relayed {
            return relayed.0.reads_password();
        }
        sys::reads_hidden_line(&self.master)
    }

    /// Pastes the PNG `png` as `paste::paste_image` decides, storing it in `dir` when its path is pasted.
    pub fn paste_image(&self, png: &[u8], dir: &Path) -> io::Result<PasteAction> {
        let front = self.foreground();
        let action = paste::paste_image(&front, png, dir)?;
        self.carry_out(&action, &front);
        Ok(action)
    }

    /// Pastes the image on the pasteboard as `paste_image` does where the program in front needs no file of it, and
    /// what that did; nothing happens where it needs one.
    pub fn paste_image_without_file(&self) -> Option<PasteAction> {
        let front = self.foreground();
        let action = paste::without_file(&front)?;
        self.carry_out(&action, &front);
        Some(action)
    }

    fn carry_out(&self, action: &PasteAction, front: &Foreground) {
        match action {
            PasteAction::SendCtrlV => {
                let ctrl_v = Key {
                    code: KeyCode::Char('v'),
                    modifiers: Modifiers {
                        control: true,
                        ..Modifiers::default()
                    },
                    text: Some("v".into()),
                    keypad: false,
                    action: crate::input::KeyAction::Press,
                };
                self.key(&ctrl_v);
            }
            PasteAction::InsertPath(path) => {
                self.paste(&paste::quote_path(path, QuoteStyle::for_foreground(front)));
            }
            PasteAction::Refuse(_) => {}
        }
    }

    /// Pastes the quoted paths of files dropped onto the terminal.
    pub fn paste_paths(&self, paths: &[PathBuf]) {
        let style = QuoteStyle::for_foreground(&self.foreground());
        self.paste(&paste::quote_paths(paths, style));
    }

    /// Hands the graphics protocols what reads the files a program names and decodes image formats.
    pub fn set_graphics_loader(&self, loader: std::sync::Arc<dyn ide_vt::graphics::Loader>) {
        let loader: std::sync::Arc<dyn ide_vt::graphics::Loader> = match self.master.try_clone() {
            Ok(master) => std::sync::Arc::new(crate::assets::ProgramFiles { inner: loader, master }),
            Err(error) => {
                ide_core::diag::report("finding the images a terminal's program names by its folder", error);
                loader
            }
        };
        self.shared.own.lock().terminal.set_graphics_loader(loader);
    }

    /// Keeps the terminal's images within `budget`, which the app's terminals share.
    pub fn set_image_budget(&self, budget: &ide_vt::graphics::ImageBudget) {
        let poller = Arc::clone(&self.poller);
        let wake: ide_vt::graphics::Waker = Arc::new(move || drop(poller.notify()));
        self.shared.own.lock().terminal.set_image_budget(budget, wake);
    }

    /// Tells whether the terminal is on screen, which it is not until this says so: its animations run only there, and
    /// the shared image budget takes the images of others first.
    pub fn set_images_visible(&self, visible: bool) {
        if self.shared.set_on_screen(visible) {
            let _ = self.poller.notify();
        }
    }

    /// Answers the program's last request to read the clipboard (`Event::ClipboardLoad`) with `text`.
    pub fn answer_clipboard(&self, text: &str) {
        let reply = self.shared.clipboard_reply.lock_ignoring_poison().take();
        if let Some(reply) = reply {
            self.write(reply(text));
        }
    }

    /// Ends the program and everything it started in the terminal, without waiting: hang-up, then SIGTERM, then
    /// SIGKILL, each after `Options::close_grace`. No events follow.
    pub fn close(&self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        self.shared.closed.store(true, Ordering::Release);
        self.spawner.stop(self.process, self.close_grace);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.detach_renderer();
        self.close();
    }
}

fn launch(options: &Options, env: &[(String, String)]) -> pty::Launch {
    let (program, args, extra) = match &options.program {
        Program::LoginShell(shell) => {
            let scripts = options
                .shell_integration
                .as_deref()
                .filter(|dir| integration::prepare(dir));
            let launch = integration::launch(shell, scripts, options.ssh_integration, env);
            (shell.clone(), launch.args, launch.env)
        }
        Program::Command { program, args } => (program.clone(), args.clone(), Vec::new()),
        Program::Ssh(args) => {
            let scripts = options
                .shell_integration
                .as_deref()
                .filter(|dir| options.ssh_integration && integration::prepare(dir));
            let (program, args) = integration::ssh(scripts, args);
            (program, args, Vec::new())
        }
    };
    let mut vars: HashMap<String, String> = env.iter().cloned().collect();
    vars.extend(extra);
    vars.insert("TERM".into(), "xterm-256color".into());
    vars.insert("COLORTERM".into(), "truecolor".into());
    let product = ide_core::identity();
    vars.insert("TERM_PROGRAM".into(), product.name.clone());
    vars.insert("TERM_PROGRAM_VERSION".into(), product.version.clone());
    let has_locale = ["LC_ALL", "LC_CTYPE", "LANG"]
        .iter()
        .any(|name| vars.get(*name).is_some_and(|value| !value.is_empty()));
    if !has_locale {
        // Without a UTF-8 character type shells treat every non-ASCII byte as a character of its own.
        vars.insert("LC_CTYPE".into(), "UTF-8".into());
    }
    pty::Launch {
        program,
        args,
        cwd: options.cwd.clone(),
        env: vars,
    }
}

fn label(program: &Program) -> String {
    let path = match program {
        Program::LoginShell(path) | Program::Command { program: path, .. } => path,
        Program::Ssh(_) => return "ssh".into(),
    };
    path.file_name()
        .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy())
        .into_owned()
}

/// What closing a terminal window does: SIGHUP to the shell and to the job in front, which lives in a process group
/// of its own and so is beyond the spawner's SIGTERM and SIGKILL for the shell's group.
fn hang_up(master: &File, shell: i32, grace: Duration) {
    let front = sys::foreground_group(master).filter(|&group| group != shell);
    sys::signal_group(shell, libc::SIGHUP);
    let Some(front) = front else { return };
    sys::signal_group(front, libc::SIGHUP);
    ide_core::thread::detach_or_run("terminal-hang-up", move || {
        for signal in [libc::SIGTERM, libc::SIGKILL] {
            if ide_core::system::group_ends_within(front, grace) {
                return;
            }
            sys::signal_group(front, signal);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_gets_the_terminals_variables_on_top_of_the_users() {
        let options = Options {
            program: Program::Command {
                program: "/bin/echo".into(),
                args: vec!["x".into()],
            },
            ..Options::new("/tmp")
        };
        let env = [
            ("PATH".to_string(), "/u/bin".to_string()),
            ("TERM".to_string(), "dumb".to_string()),
        ];
        let pty = launch(&options, &env);
        assert_eq!(pty.env["PATH"], "/u/bin");
        assert_eq!(pty.env["TERM"], "xterm-256color");
        assert_eq!(pty.env["COLORTERM"], "truecolor");
        assert_eq!(pty.env["TERM_PROGRAM"], ide_core::identity().name);
        assert_eq!(pty.env["LC_CTYPE"], "UTF-8");
        let with_lang = [("LANG".to_string(), "de_DE.UTF-8".to_string())];
        assert!(!launch(&options, &with_lang).env.contains_key("LC_CTYPE"));
        assert_eq!(label(&options.program), "echo");
    }

    #[test]
    fn lock_times_keep_the_longest_until_taken() {
        let clock = LockClock::default();
        let ms = Duration::from_millis;
        clock.note(ms(3), ms(1));
        clock.note(ms(1), ms(7));
        assert_eq!(
            clock.take(),
            LockTimes {
                wait: ms(3),
                hold: ms(7)
            }
        );
        assert_eq!(clock.take(), LockTimes::default());
    }
}
