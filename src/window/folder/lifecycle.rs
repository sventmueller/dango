//! The lifecycle of a window's folder: the parts that live as long as a window shows a folder are listed once in
//! `PARTS`, and every path that opens, trusts, replaces or closes a folder goes through the functions here, so no part
//! misses one of them.

use std::path::Path;
use std::rc::Rc;

use objc2::DefinedClass;

use ide_ui_common::workbench::Panel;

use super::Folder;
use crate::context::AppContext;
use crate::window::{WindowController, WindowId};

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

/// What a part of a window does when its folder opens, becomes trusted or closes.
struct Part {
    /// The panel it builds, if it builds one.
    panel: Option<Panel>,
    /// The window shows a folder now, a new one or the first.
    attached: Option<fn(&WindowController)>,
    /// Whether it attaches while the window is off screen as a workspace that does not show; the others wait until it
    /// comes forward.
    behind: bool,
    /// Lets go of a panel that attaches again without a loss once the window comes forward.
    released: Option<fn(&WindowController)>,
    /// The user trusts `root` now (E22).
    trust_changed: fn(&Rc<AppContext>, &Path),
    /// The window's folder closes, because the window closes or shows another folder; it still reports the old root.
    closed: fn(&WindowController),
    /// Whether it attaches to a remote workspace, which has no files on this Mac yet (E215).
    remote: bool,
}

impl Part {
    const NONE: Part = Part {
        panel: None,
        attached: None,
        behind: false,
        released: None,
        trust_changed: |_, _| {},
        closed: |_| {},
        remote: false,
    };
}

/// Builds the views of the window's Git panel and puts them in their place.
fn attach_git_views(controller: &WindowController) {
    if let Some(page) = ide_ui_git::panel_view(controller) {
        controller.sidebar().set_panel_page(Panel::Git, &page);
    }
    if let Some(buttons) = ide_ui_git::panel_accessory(controller) {
        controller.sidebar().set_panel_accessory(Panel::Git, &buttons);
    }
}

const PARTS: &[Part] = &[
    Part {
        closed: |controller| ide_ui_files::detach(controller.context().files(), controller),
        ..Part::NONE
    },
    // The iPhone and the welcome page show the branch and changes of workspaces off screen too.
    Part {
        panel: Some(Panel::Git),
        attached: Some(|controller| {
            ide_ui_git::detach(controller.context().git(), controller);
            ide_ui_git::attach(controller.context().git(), controller);
        }),
        behind: true,
        trust_changed: |_, root| ide_ui_git::trust_changed_in(root),
        closed: |controller| ide_ui_git::detach(controller.context().git(), controller),
        remote: true,
        ..Part::NONE
    },
    Part {
        panel: Some(Panel::Git),
        attached: Some(attach_git_views),
        released: Some(|controller| ide_ui_git::release_views(controller.context().git(), controller)),
        remote: true,
        ..Part::NONE
    },
    // The iPhone shows the runs of workspaces off screen too.
    Part {
        panel: Some(Panel::Ci),
        attached: Some(crate::ci_panel::attach),
        behind: true,
        trust_changed: |cx, root| crate::ci_panel::trust_changed(cx, root),
        closed: crate::ci_panel::window_closed,
        remote: true,
        ..Part::NONE
    },
    Part {
        panel: Some(Panel::Agents),
        attached: Some(ide_ui_agent::agent_panel::attach),
        released: Some(|controller| ide_ui_agent::agent_panel::release(controller.context().agent(), controller)),
        remote: true,
        ..Part::NONE
    },
    Part {
        trust_changed: |cx, root| {
            for controller in cx
                .windows()
                .all()
                .iter()
                .filter(|w| w.folder().project_root().as_deref() == Some(root))
            {
                ide_ui_agent::trust_changed(&controller.handle());
            }
        },
        closed: ide_ui_agent::workspace_closed,
        remote: true,
        ..Part::NONE
    },
    Part {
        panel: Some(Panel::Tests),
        attached: Some(crate::tests_panel::attach),
        trust_changed: crate::tests_panel::trust_changed,
        closed: crate::tests_panel::window_closed,
        remote: true,
        ..Part::NONE
    },
    Part {
        panel: Some(Panel::Problems),
        attached: Some(crate::problems::attach),
        released: Some(crate::problems::window_closed),
        closed: crate::problems::window_closed,
        remote: true,
        ..Part::NONE
    },
    Part {
        panel: Some(Panel::Containers),
        attached: Some(crate::containers_panel::attach),
        released: Some(crate::containers_panel::window_closed),
        closed: crate::containers_panel::window_closed,
        remote: true,
        ..Part::NONE
    },
    Part {
        panel: Some(Panel::Leitstand),
        attached: Some(crate::leitstand_ui::attach),
        released: Some(crate::leitstand_ui::window_closed),
        closed: crate::leitstand_ui::window_closed,
        remote: true,
        ..Part::NONE
    },
    Part {
        attached: Some(|controller| crate::leitstand::attached(controller.context(), controller)),
        behind: true,
        trust_changed: |cx, root| crate::leitstand::trust_changed(cx, root),
        closed: |controller| crate::leitstand::folder_closed(controller.context(), controller),
        ..Part::NONE
    },
    Part {
        panel: Some(Panel::Debug),
        attached: Some(crate::debug::attach),
        trust_changed: |cx, root| crate::debug::trust_changed(cx, root),
        closed: crate::debug::window_closed,
        remote: true,
        ..Part::NONE
    },
    Part {
        trust_changed: |cx, _| ide_ui_editor::predict::follow_settings(cx.editor()),
        ..Part::NONE
    },
    Part {
        trust_changed: |cx, root| crate::terminal::trust_changed(cx, root),
        ..Part::NONE
    },
    Part {
        trust_changed: |_, root| ide_ui_lsp::trust_changed(root),
        closed: |controller| {
            if let Some(root) = controller.folder().project_root() {
                ide_ui_lsp::window_closed(&root);
            }
        },
        ..Part::NONE
    },
];

/// The parts, as bits by their place in [`PARTS`], that `chosen` picks.
fn parts(chosen: impl Fn(&Part) -> bool) -> u32 {
    let bit = |(at, part): (usize, &Part)| if chosen(part) { 1 << at } else { 0 };
    PARTS.iter().enumerate().map(bit).sum()
}

impl Folder<'_> {
    /// The window's folder opened; every part takes it up, one after the other once the window has drawn its first
    /// frame, Git first and the debugger last. While the window is off screen most wait until it comes forward.
    pub(in crate::window) fn folder_attached(&self) {
        let folder = self.state;
        folder.attachments.set(folder.attachments.get() + 1);
        folder.waiting_parts.set(parts(|part| part.attached.is_some()));
        self.attach_soon();
    }

    fn attach_soon(&self) {
        let (cx, window) = (Rc::clone(self.controller.context()), self.controller.id());
        let round = self.state.attachments.get();
        crate::util::after_frame(move || attach_next(&cx, window, round));
    }

    /// Attaches the parts that still wait, for a command that needs them now.
    pub(crate) fn attach_waiting_parts(&self) {
        self.attach_now(u32::MAX);
    }

    /// Attaches what `panel` shows if it still waits, for the sidebar or a restored tab that needs it now.
    pub(in crate::window) fn attach_panel(&self, panel: Panel) {
        self.attach_now(parts(|part| part.panel == Some(panel)));
    }

    /// The window comes forward: the panel it shows attaches now, the other parts that waited for this one per frame.
    pub(in crate::window) fn attach_in_front(&self) {
        if self.state.waiting_parts.get() == 0 {
            return;
        }
        if let Some(panel) = self.controller.sidebar().shown_panel() {
            self.attach_panel(panel);
        }
        self.attach_soon();
    }

    /// Attaches those of `wanted` that still wait.
    fn attach_now(&self, wanted: u32) {
        for (at, part) in PARTS.iter().enumerate() {
            if wanted & self.state.waiting_parts.get() & (1 << at) != 0 {
                attach_part(self.controller, at, part);
            }
        }
    }

    /// Lets go of the panels that attach again once the window, off screen now, comes forward.
    pub(crate) fn release_panels(&self) {
        let waiting = &self.state.waiting_parts;
        for (at, part) in PARTS.iter().enumerate() {
            let attached = waiting.get() & (1 << at) == 0;
            if let (true, Some(release), Some(panel)) = (attached, part.released, part.panel) {
                release(self.controller);
                self.controller.sidebar().clear_panel(panel);
                waiting.set(waiting.get() | 1 << at);
            }
        }
    }

    /// The window's folder closes, for good or for another folder: the search stops and every part lets it go.
    pub(in crate::window) fn closes(&self) {
        self.state.waiting_parts.set(0);
        if let Some(search) = self.state.search.borrow().as_ref() {
            search.stop();
        }
        for part in PARTS {
            (part.closed)(self.controller);
        }
    }
}

/// The user trusts `root` now; the parts of every window that shows it may start what they waited for.
pub(in crate::window) fn trust_changed(cx: &Rc<AppContext>, root: &Path) {
    for part in PARTS {
        (part.trust_changed)(cx, root);
    }
}

/// Attaches the waiting `part`, the one at `at` in [`PARTS`].
fn attach_part(controller: &WindowController, at: usize, part: &Part) {
    let waiting = &controller.ivars().folder.waiting_parts;
    waiting.set(waiting.get() & !(1 << at));
    if let Some(attach) = part.attached
        && (part.remote || crate::window::remote_of(controller).is_none())
    {
        attach(controller);
    }
    if waiting.get() == 0 {
        // Gutters drawn before the debugger and the tests panel attached lack their marks.
        crate::debug::refresh_editors(controller);
    }
}

/// Attaches the next waiting part of the folder the window of `window` took up as its `round`-th, and the one after
/// it once the next frame is committed, so input between them goes first.
fn attach_next(cx: &Rc<AppContext>, window: WindowId, round: u64) {
    let Some(controller) = cx.windows().get(window.get()) else {
        return;
    };
    let folder = &controller.ivars().folder;
    if folder.attachments.get() != round {
        return;
    }
    let away = controller.workspace().is_away();
    let wanted = folder.waiting_parts.get() & parts(|part| part.behind || !away);
    let next = PARTS.iter().enumerate().find(|(at, _)| wanted & (1 << at) != 0);
    if let Some((at, part)) = next {
        attach_part(&controller, at, part);
        controller.folder().attach_soon();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_part_has_a_bit_and_only_panels_that_wait_for_the_window_are_released() {
        assert!(PARTS.len() < u32::BITS as usize);
        for part in PARTS {
            assert!(part.panel.is_none() || part.attached.is_some());
            assert!(part.released.is_none() || (part.panel.is_some() && !part.behind));
        }
        assert_eq!(parts(|_| true).count_ones() as usize, PARTS.len());
        assert_eq!(parts(|part| part.panel == Some(Panel::Git)).count_ones(), 2);
    }
}
