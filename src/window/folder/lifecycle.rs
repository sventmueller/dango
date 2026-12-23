//! The lifecycle of a window's folder: the parts that live as long as a window shows a folder are listed once in
//! `crate::host`, and every path that opens, trusts, replaces or closes a folder goes through the functions here, so no part
//! misses one of them.

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use ide_ui_common::workbench::Panel;

use super::Folder;
use crate::window::AppContext;
use crate::window::{WindowController, WindowId};

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

/// What a part of a window does when its folder opens, becomes trusted or closes.
pub(crate) struct Part {
    /// The panel it builds, if it builds one.
    pub(crate) panel: Option<Panel>,
    /// The window shows a folder now, a new one or the first.
    pub(crate) attached: Option<fn(&WindowController)>,
    /// Whether it attaches while the window is off screen as a workspace that does not show; the others wait until it
    /// comes forward.
    pub(crate) behind: bool,
    /// Its panel came into view: one that reads its data only once shown reads it now.
    pub(crate) shown: Option<fn(&WindowController)>,
    /// Lets go of a panel that attaches again without a loss once the window comes forward.
    pub(crate) released: Option<fn(&WindowController)>,
    /// The user trusts `root` now (E22).
    pub(crate) trust_changed: fn(&Rc<AppContext>, &Path),
    /// The window's folder closes, because the window closes or shows another folder; it still reports the old root.
    pub(crate) closed: fn(&WindowController),
    /// Whether it attaches to a remote workspace, which has no files on this Mac yet (E215).
    pub(crate) remote: bool,
}

impl Part {
    pub(crate) const NONE: Part = Part {
        panel: None,
        attached: None,
        behind: false,
        shown: None,
        released: None,
        trust_changed: |_, _| {},
        closed: |_| {},
        remote: false,
    };
}

/// The parts, as bits by their place in the list of parts, that `chosen` picks.
fn bits(parts: &[Part], chosen: impl Fn(&Part) -> bool) -> u32 {
    let bit = |(at, part): (usize, &Part)| if chosen(part) { 1 << at } else { 0 };
    parts.iter().enumerate().map(bit).sum()
}

/// Which parts of a window still wait to attach to its folder, as bits by their place in the list of parts.
#[derive(Default)]
pub(super) struct Attachments {
    waiting: Cell<u32>,
    /// Counts the folders the window took up, so a part waiting for an earlier one does not attach.
    round: Cell<u64>,
}

impl Attachments {
    /// The window took up another folder, which every part with something to attach waits for.
    fn begin(&self, parts: &[Part]) {
        self.round.set(self.round.get() + 1);
        self.waiting.set(bits(parts, |part| part.attached.is_some()));
    }

    /// The folder closed: nothing waits for it any more.
    fn end(&self) {
        self.waiting.set(0);
    }

    fn waiting(&self) -> u32 {
        self.waiting.get()
    }

    fn waits(&self, at: usize) -> bool {
        self.waiting.get() & (1 << at) != 0
    }

    /// The part at `at` attaches now.
    fn attached(&self, at: usize) {
        self.waiting.set(self.waiting.get() & !(1 << at));
    }

    /// The part at `at` let go and waits again.
    fn released(&self, at: usize) {
        self.waiting.set(self.waiting.get() | 1 << at);
    }

    /// The part that attaches next, of a window that is `away` off screen or not; none when the window took up another
    /// folder since its `round`-th.
    fn next<'a>(&self, parts: &'a [Part], round: u64, away: bool) -> Option<(usize, &'a Part)> {
        if self.round.get() != round {
            return None;
        }
        let ready = |(at, part): &(usize, &Part)| self.waits(*at) && (part.behind || !away);
        parts.iter().enumerate().find(ready)
    }
}

impl Folder<'_> {
    /// The window's folder opened; every part takes it up, one after the other once the window has drawn its first
    /// frame, Git first and the debugger last. While the window is off screen most wait until it comes forward.
    pub(in crate::window) fn folder_attached(&self) {
        self.state.attachments.begin(self.parts());
        self.attach_soon();
    }

    fn attach_soon(&self) {
        let (cx, window) = (Rc::clone(self.controller.context()), self.controller.id());
        let round = self.state.attachments.round.get();
        crate::util::after_frame(move || attach_next(&cx, window, round));
    }

    /// Attaches the parts that still wait, for a command that needs them now.
    pub(crate) fn attach_waiting_parts(&self) {
        self.attach_now(u32::MAX);
    }

    /// Attaches what `panel` shows if it still waits, for the sidebar or a restored tab that needs it now.
    pub(crate) fn attach_panel(&self, panel: Panel) {
        self.attach_now(bits(self.parts(), |part| part.panel == Some(panel)));
    }

    /// The window comes forward: the panel it shows attaches now, the other parts that waited for this one per frame.
    pub(in crate::window) fn attach_in_front(&self) {
        if self.state.attachments.waiting() == 0 {
            return;
        }
        if let Some(panel) = self.controller.sidebar().shown_panel() {
            self.attach_panel(panel);
        }
        self.attach_soon();
    }

    fn parts(&self) -> &'static [Part] {
        self.controller.context().beyond().parts
    }

    /// `panel` came into view, or its symbol did: what reads only then reads now.
    pub(in crate::window) fn came_into_view(&self, panel: Panel) {
        for part in self.parts().iter().filter(|part| part.panel == Some(panel)) {
            if let Some(shown) = part.shown {
                shown(self.controller);
            }
        }
    }

    /// Attaches those of `wanted` that still wait.
    fn attach_now(&self, wanted: u32) {
        for (at, part) in self.parts().iter().enumerate() {
            if wanted & (1 << at) != 0 && self.state.attachments.waits(at) {
                self.attach_part(at, part);
            }
        }
    }

    /// Lets go of the panels that attach again once the window, off screen now, comes forward.
    pub(crate) fn release_panels(&self) {
        for (at, part) in self.parts().iter().enumerate() {
            let attached = !self.is_loading() && !self.state.attachments.waits(at);
            if let (true, Some(release), Some(panel)) = (attached, part.released, part.panel) {
                release(self.controller);
                self.controller.sidebar().clear_panel(panel);
                self.state.attachments.released(at);
            }
        }
    }

    /// The window's folder closes, for good or for another folder: the search stops and every part lets it go.
    pub(in crate::window) fn closes(&self) {
        self.state.attachments.end();
        self.state.reading.end();
        self.controller.restoring().expect(None);
        if let Some(search) = self.state.search.borrow().as_ref() {
            search.stop();
        }
        for part in self.parts() {
            (part.closed)(self.controller);
        }
    }

    /// Attaches the waiting `part`, the one at `at` in the list of parts.
    fn attach_part(&self, at: usize, part: &Part) {
        self.state.attachments.attached(at);
        if let Some(attach) = part.attached
            && (part.remote || crate::window::remote_of(self.controller).is_none())
        {
            attach(self.controller);
        }
        if self.state.attachments.waiting() == 0 {
            // Gutters drawn before the debugger and the tests panel attached lack their marks.
            self.controller.context().beyond().tools.draw_gutters(self.controller);
        }
    }
}

/// The user trusts `root` now; the parts of every window that shows it may start what they waited for.
pub(crate) fn trust_changed(cx: &Rc<AppContext>, root: &Path) {
    for part in cx.beyond().parts {
        (part.trust_changed)(cx, root);
    }
}

/// The folder of `controller`'s window, at `root`, came after the window showed: what opened in the window meanwhile
/// takes it up, and what runs only in a `trusted` folder starts.
pub(super) fn came_late(controller: &WindowController, root: &Path, trusted: bool) {
    ide_ui_lsp::trust_changed(root);
    crate::editor::git_changed(root);
    if trusted {
        ide_ui_agent::trust_changed(&controller.handle());
        let cx = controller.context();
        cx.beyond().terminals.trust_changed(cx, root);
    }
}

/// Attaches the next waiting part of the folder the window of `window` took up as its `round`-th, and the one after
/// it once the next frame is committed, so input between them goes first.
fn attach_next(cx: &Rc<AppContext>, window: WindowId, round: u64) {
    let Some(controller) = cx.windows().get(window.get()) else {
        return;
    };
    let folder = controller.folder();
    let next = folder
        .state
        .attachments
        .next(folder.parts(), round, controller.workspace().is_away());
    if let Some((at, part)) = next {
        folder.attach_part(at, part);
        folder.attach_soon();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Git on and off screen, a panel only a shown window attaches, and a part that attaches nothing.
    const PARTS: &[Part] = &[
        Part {
            panel: Some(Panel::Git),
            attached: Some(|_| {}),
            behind: true,
            ..Part::NONE
        },
        Part {
            panel: Some(Panel::Git),
            attached: Some(|_| {}),
            ..Part::NONE
        },
        Part {
            panel: Some(Panel::Tests),
            attached: Some(|_| {}),
            ..Part::NONE
        },
        Part::NONE,
    ];

    #[test]
    fn a_panel_is_every_part_that_builds_it() {
        assert_eq!(bits(PARTS, |_| true), 0b1111);
        assert_eq!(bits(PARTS, |part| part.panel == Some(Panel::Git)), 0b0011);
    }

    #[test]
    fn a_window_off_screen_attaches_only_what_works_behind() {
        let attachments = Attachments::default();
        attachments.begin(PARTS);
        let round = attachments.round.get();
        while let Some((at, part)) = attachments.next(PARTS, round, true) {
            assert!(part.behind);
            attachments.attached(at);
        }
        assert_eq!(
            attachments.waiting(),
            bits(PARTS, |part| part.attached.is_some() && !part.behind)
        );
        while let Some((at, _)) = attachments.next(PARTS, round, false) {
            attachments.attached(at);
        }
        assert_eq!(attachments.waiting(), 0);
    }

    #[test]
    fn what_waits_for_an_earlier_folder_does_not_attach_to_the_next() {
        let attachments = Attachments::default();
        attachments.begin(PARTS);
        let first = attachments.round.get();
        attachments.begin(PARTS);
        assert!(attachments.next(PARTS, first, false).is_none());
        assert!(attachments.next(PARTS, first + 1, false).is_some());
        attachments.end();
        assert!(attachments.next(PARTS, first + 1, false).is_none());
    }

    #[test]
    fn a_released_part_waits_again() {
        let attachments = Attachments::default();
        attachments.released(2);
        assert!(attachments.waits(2) && !attachments.waits(1));
        attachments.attached(2);
        assert_eq!(attachments.waiting(), 0);
    }
}
