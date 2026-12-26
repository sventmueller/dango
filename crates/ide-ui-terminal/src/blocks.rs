//! Command blocks in a terminal view (F78, F79, F81 to F84, F87): the overlay that follows the screen, and what the
//! block actions, the bookmarks and a click into the line typed at a prompt do. They need the own core's shell marks;
//! without them the view shows no blocks and the actions find none.

mod clicks;
mod finished;

use std::time::{Duration, Instant};

use block2::RcBlock;
use ide_terminal::Point;
use ide_terminal::session::BlockPart;
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::{NSBeep, NSModalResponseOK, NSSavePanel};
use objc2_foundation::NSSize;
use splat_i18n::tf;

#[cfg(feature = "selftest")]
pub(crate) use self::clicks::{click_folded_hint, click_offer, offer_shown};
use crate::held::blocks::overlay::Look;
use crate::held::blocks::{Blocks, model};
use crate::view::{TerminalView, ViewHandle};
use ide_ui_common::util::{main_after, ns};

/// The overlay follows the screen at most this often while output streams, as each look takes the session's lock.
const GAP: Duration = Duration::from_millis(40);

/// Tells in the terminal `view`, where it is still open, that the output of a command was not saved.
fn not_saved(view: &ViewHandle, error: &std::io::Error) {
    if let Some(view) = view.get() {
        view.notify(&tf(
            "Die Ausgabe ließ sich nicht sichern: {}",
            &[&ide_core::explain::Explain::explain(error)],
        ));
    }
}

impl Blocks {
    /// Has the block overlay follow the screen after a frame, at once or, while frames come quickly, a little later.
    pub(crate) fn follow(&self, view: &TerminalView) {
        if self.pending.get() {
            return;
        }
        match self.last.get().map(|last| last.elapsed()) {
            Some(since) if since < GAP => {
                self.pending.set(true);
                let handle = view.handle();
                main_after(GAP - since, move || {
                    if let Some(view) = handle.get() {
                        let blocks = &view.ivars().blocks;
                        blocks.pending.set(false);
                        blocks.update(&view);
                    }
                });
            }
            _ => self.update(view),
        }
    }

    /// Shows the blocks of the screen as it is now.
    fn update(&self, view: &TerminalView) {
        if !crate::host::settings_host().config().terminal.blocks {
            if let Some(overlay) = self.overlay() {
                overlay.removeFromSuperview();
                self.overlay.borrow_mut().take();
            }
            return;
        }
        self.last.set(Some(Instant::now()));
        let Some(shown) = view.with_session(ide_terminal::Session::blocks_view) else {
            return;
        };
        let overlay = match self.overlay() {
            Some(overlay) => overlay,
            None if shown.blocks.is_empty() && shown.bookmarks.is_empty() => return,
            None => {
                let overlay = clicks::overlay(view.mtm(), view.handle(), view.bounds());
                view.addSubview(&overlay);
                *self.overlay.borrow_mut() = Some(Weak::from(&*overlay));
                overlay
            }
        };
        let metrics = view.metrics();
        let (foreground, background) = {
            let theme = view.ivars().appearance.theme();
            (theme.palette.foreground, theme.palette.background)
        };
        let look = Look {
            family: crate::host::settings_host().config().face().family,
            size: view.font_size(),
            foreground,
            background,
        };
        overlay.show(shown, NSSize::new(metrics.cell_width, metrics.cell_height), &look);
        overlay.show_offer(self.offer.borrow().as_ref());
    }

    /// Block `id`, else the one the block actions act on.
    fn block_or_current(view: &TerminalView, id: Option<u64>) -> Option<u64> {
        id.or_else(|| view.with_session(ide_terminal::Session::current_block).flatten())
    }

    fn output_of(view: &TerminalView, id: Option<u64>) -> Option<(String, Option<String>)> {
        let id = Self::block_or_current(view, id)?;
        view.with_session(|session| {
            let output = session.block_text(id, BlockPart::Output)?;
            Some((output, session.block_text(id, BlockPart::Command)))
        })
        .flatten()
        .filter(|(output, _)| !output.is_empty())
    }

    /// A plain click at `point`: moves the shell's cursor there while it waits at a prompt for input; whether it did.
    pub(crate) fn click_in_prompt(view: &TerminalView, point: Point) -> bool {
        view.with_session(|session| {
            let modes = session.input_modes();
            modes.mouse == ide_terminal::input::MouseTracking::Off
                && !modes.alternate_screen
                && session.click_in_prompt(point)
        })
        .unwrap_or(false)
    }
}

impl TerminalView {
    /// Selects block `id`, else the current one, from its prompt to the end of its output; whether there was one.
    pub fn select_block(&self, id: Option<u64>) -> bool {
        let selected = Blocks::block_or_current(self, id)
            .and_then(|id| self.with_session(|session| session.select_block(id)))
            .unwrap_or(false);
        if selected {
            self.ivars().screen.refresh(self, true);
            self.ivars().blocks.update(self);
        } else {
            NSBeep();
        }
        selected
    }

    /// Copies the output of block `id`, else of the current one; whether there was any.
    pub fn copy_block_output(&self, id: Option<u64>) -> bool {
        match Blocks::output_of(self, id) {
            Some((output, _)) => {
                crate::clip::store(&output);
                true
            }
            None => {
                NSBeep();
                false
            }
        }
    }

    /// Asks where to save the output of block `id`, else of the current one, and writes it there; whether there was
    /// any.
    pub fn save_block_output(&self, id: Option<u64>) -> bool {
        let (Some((output, command)), Some(window)) = (Blocks::output_of(self, id), self.window()) else {
            NSBeep();
            return false;
        };
        let panel = NSSavePanel::savePanel(self.mtm());
        panel.setNameFieldStringValue(&ns(&model::file_name(command.as_deref())));
        let chosen = panel.clone();
        let view = self.handle();
        let handler = RcBlock::new(move |response| {
            ide_ui_common::util::guarded((), || {
                if response != NSModalResponseOK {
                    return;
                }
                let Some(path) = chosen.URL().and_then(|url| url.path()) else {
                    return;
                };
                let (path, text) = (std::path::PathBuf::from(path.to_string()), output.clone());
                let asked = view.clone();
                let queued = ide_core::lane::DISK.ask(
                    move || ide_core::atomic_write::write_chosen(&path, text.as_bytes()),
                    move |written| {
                        let written = written.unwrap_or_else(|| Err(std::io::Error::other("the writer panicked")));
                        if let Err(error) = written {
                            ide_ui_common::util::main_soon(move || not_saved(&asked, &error));
                        }
                    },
                );
                if queued.is_err() {
                    not_saved(&view, &std::io::ErrorKind::ResourceBusy.into());
                }
            });
        });
        panel.beginSheetModalForWindow_completionHandler(&window, &handler);
        true
    }

    /// Collapses the output of block `id`, else of the current one, or shows it again; whether it is collapsed.
    pub fn toggle_block(&self, id: Option<u64>) -> bool {
        let shown = crate::host::settings_host().config().terminal.blocks;
        let Some(id) = Blocks::block_or_current(self, id).filter(|_| shown) else {
            NSBeep();
            return false;
        };
        let folded = self.with_session(|session| session.toggle_block(id)).unwrap_or(false);
        self.ivars().screen.refresh(self, true);
        self.ivars().blocks.update(self);
        folded
    }

    /// Sets a bookmark on the selection's first line, the top line of a view scrolled back or the cursor's line, or
    /// removes the one there; whether there is one now.
    pub fn toggle_bookmark(&self) -> bool {
        let set = self.with_session(ide_terminal::Session::toggle_bookmark);
        match set {
            Some(set) => {
                self.ivars().screen.refresh(self, true);
                self.ivars().blocks.update(self);
                set
            }
            None => {
                NSBeep();
                false
            }
        }
    }

    /// Scrolls to the bookmark `step` bookmarks away; whether the view moved.
    pub fn jump_to_bookmark(&self, step: isize) -> bool {
        let moved = self
            .with_session(|session| session.jump_to_bookmark(step))
            .unwrap_or(false);
        if moved {
            self.ivars().screen.refresh(self, true);
        }
        moved
    }

    /// Clicks the cell at `point` as a plain click does, for the self-test; whether the shell's cursor moved.
    #[cfg(feature = "selftest")]
    pub fn click_at(&self, point: Point) -> bool {
        Blocks::click_in_prompt(self, point)
    }

    /// The blocks the view shows, for the self-test: each with its command, state, exit code and lines, then the
    /// sticky header, the bookmarks and the current block.
    #[cfg(feature = "selftest")]
    pub fn blocks_report(&self) -> String {
        let Some(view) = self.with_session(ide_terminal::Session::blocks_view) else {
            return "no session".into();
        };
        let blocks: Vec<String> = view
            .blocks
            .iter()
            .map(|shown| {
                let block = &shown.block;
                format!(
                    "{:?} {:?} exit {:?} lines {:?}{}",
                    block.command.as_deref().unwrap_or(""),
                    block.state,
                    block.exit_code,
                    shown.lines,
                    if shown.folded { " folded" } else { "" }
                )
            })
            .collect();
        format!(
            "blocks {blocks:?} sticky {:?} bookmarks {:?} current {:?}",
            view.sticky.as_ref().map(|sticky| sticky.heading.clone()),
            view.bookmarks,
            view.current,
        )
    }
}
