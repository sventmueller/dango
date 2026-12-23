//! What the app asks of a terminal view that several of its parts, or none of their own files, answer.

use ide_terminal::Program;
use ide_ui_terminal_render::thread::Renderer;
use objc2::DefinedClass;

use crate::view::TerminalView;

/// The server terminals a view is joined to, as [`TerminalView::joined`] reports them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Joined {
    pub server: Option<u64>,
    pub remote: Option<u64>,
}

impl TerminalView {
    /// Whether the view runs a command of its own rather than the login shell, so that its end stays to be read.
    pub fn runs_command(&self) -> bool {
        self.ivars().process.runs_command()
    }

    /// The times from a key to the frame that showed after it, in microseconds, since this was asked last; empty
    /// where the view draws with Core Graphics.
    pub fn take_latencies(&self) -> Vec<u32> {
        self.ivars()
            .metal
            .with_renderer(Renderer::take_latencies)
            .unwrap_or_default()
    }

    /// Counts the next frame towards the latencies as if a key had just been pressed, for the bench.
    pub fn mark_key(&self) {
        self.ivars().metal.with_renderer(Renderer::key_pressed);
    }

    /// Opens the find bar (F104), or puts the keyboard back into it.
    pub fn open_find(&self) {
        self.ivars().search.open(self);
    }

    /// Closes the find bar, ends the search and gives the keyboard back to the terminal.
    pub fn end_find(&self) {
        self.ivars().search.end(self);
    }

    /// Opens the find bar with `text` and shows its first match, as typing it would.
    pub fn search_for(&self, text: &str) {
        self.ivars().search.search_for(self, text);
    }

    /// Steps to the next or previous match while the find bar is open, as ⌘G and ⇧⌘G do.
    pub fn find_again(&self, forward: bool) {
        self.ivars().search.step(self, Some(forward));
    }

    /// Scrolls to the prompt `step` prompts away (F80); whether the view moved.
    pub fn jump_to_prompt(&self, step: isize) -> bool {
        let moved = self
            .with_session(|session| session.jump_to_prompt(step))
            .unwrap_or(false);
        if moved {
            self.ivars().screen.refresh(self, true);
        }
        moved
    }

    /// Runs `program` instead of the login shell; before `spawn`.
    pub fn set_program(&self, program: Program) {
        self.ivars().process.set_program(program);
    }

    /// Joins terminal `id` of the app's server when the view starts, as a restored view does; before `spawn`.
    pub fn rejoin(&self, id: u64) {
        self.ivars().process.rejoin(id);
    }

    /// Names the terminal in the server of a remote workspace's host that the view runs in; before `spawn`.
    pub fn set_remote_name(&self, name: u64) {
        self.ivars().process.set_remote_name(name);
    }

    /// Which server terminal the view shows: the app's server's id while its program runs there, and the name in
    /// the server of a remote workspace's host, for joining it again.
    pub fn joined(&self) -> Joined {
        let process = &self.ivars().process;
        Joined {
            server: process.server_terminal(),
            remote: process.remote_name(),
        }
    }

    /// Takes up the settings again after the file changed: face, size, colours.
    pub fn apply_config(&self) {
        let ivars = self.ivars();
        ivars.appearance.reload();
        ivars.appearance.update_theme(self);
        ivars.grid.layout(self);
        ivars.screen.refresh(self, true);
    }

    /// Draws with fonts of `size` points from now on, which changes the cells and so the grid.
    pub fn set_font_size(&self, size: f64) {
        if !self.ivars().appearance.set_size(size) {
            return;
        }
        self.ivars().grid.layout(self);
        self.ivars().screen.refresh(self, true);
    }

    /// Columns and lines of the grid, once the view has its size.
    pub fn grid(&self) -> Option<(u16, u16)> {
        self.ivars().grid.size().map(|size| (size.columns, size.lines))
    }
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
