//! The parts that live as long as a window shows a folder, listed once in the order they attach, Git first and the
//! debugger late, so that no part misses the folder opening, being trusted or closing.

use ide_ui_common::workbench::Panel;

use crate::window::{Part, WindowController};

fn attach_git_views(controller: &WindowController) {
    if let Some(page) = ide_ui_git::panel_view(controller.context().git(), controller) {
        controller.sidebar().set_panel_page(Panel::Git, &page);
    }
    if let Some(buttons) = ide_ui_git::panel_accessory(controller.context().git(), controller) {
        controller.sidebar().set_panel_accessory(Panel::Git, &buttons);
    }
}

pub(super) const PARTS: &[Part] = &[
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
        trust_changed: |cx, root| ide_ui_git::trust_changed_in(cx.git(), root),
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
        shown: Some(crate::ci_panel::shown),
        behind: true,
        trust_changed: |cx, root| crate::ci_panel::trust_changed(cx, root),
        closed: crate::ci_panel::window_closed,
        remote: true,
        ..Part::NONE
    },
    Part {
        panel: Some(Panel::Agents),
        attached: Some(|controller| ide_ui_agent::agent_panel::attach(controller.context().agent(), controller)),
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
                ide_ui_agent::trust_changed(cx.agent(), &controller.handle());
            }
        },
        closed: |controller| ide_ui_agent::workspace_closed(controller.context().agent(), controller),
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
        shown: Some(crate::problems::shown),
        released: Some(crate::problems::window_closed),
        closed: crate::problems::window_closed,
        remote: true,
        ..Part::NONE
    },
    Part {
        panel: Some(Panel::Containers),
        attached: Some(crate::containers_panel::attach),
        shown: Some(crate::containers_panel::shown),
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
    // The panel's symbol tells of what waits for the user, also while another panel shows.
    Part {
        panel: Some(Panel::Automation),
        attached: Some(crate::automation::attach),
        shown: Some(crate::automation::shown),
        released: Some(crate::automation::window_closed),
        closed: crate::automation::window_closed,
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
        shown: Some(crate::debug::shown),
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
        trust_changed: |cx, root| crate::server_tabs::trust_changed(cx, root),
        ..Part::NONE
    },
    Part {
        trust_changed: |_, root| ide_ui_lsp::trust_changed(root),
        closed: |controller| {
            if let Some(root) = controller.folder().project_root() {
                ide_ui_lsp::window_closed(controller.context().lsp(), &root);
            }
        },
        ..Part::NONE
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_part_has_a_bit_and_only_panels_that_wait_for_the_window_are_released() {
        assert!(PARTS.len() < u32::BITS as usize);
        for part in PARTS {
            assert!(part.panel.is_none() || part.attached.is_some());
            assert!(part.shown.is_none() || part.panel.is_some());
            assert!(part.released.is_none() || (part.panel.is_some() && !part.behind));
        }
    }
}
