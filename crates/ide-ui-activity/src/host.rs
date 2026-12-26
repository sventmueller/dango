//! The app as the activity view reaches it.

use ide_ui_common::workspace_host::WorkspaceId;

use crate::model::Section;

pub trait Host {
    /// What runs, by section: in `workspace`, or everywhere for a list that [`crate::toggle`] opened.
    fn sections(&self, workspace: Option<WorkspaceId>) -> Vec<Section>;
    /// How many things run in `workspace`, for the tooltip of its [`crate::toolbar_item`].
    fn count(&self, workspace: WorkspaceId) -> usize;
}

ide_ui_common::host_slot! {
    /// Makes `host` the app the activity view belongs to; once, before the first window opens.
    pub fn install(Host);
}

/// The app, unless none is installed, as in the tests of the crates that report changes.
pub(crate) fn host() -> Option<&'static (dyn Host + Sync)> {
    HOST.get().copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host whose sections name the workspace they were asked for.
    struct Listing;

    impl Host for Listing {
        fn sections(&self, workspace: Option<WorkspaceId>) -> Vec<Section> {
            let title = if workspace.is_some() { "Workspace" } else { "Everywhere" };
            vec![Section::new(title, Vec::new())]
        }

        fn count(&self, workspace: WorkspaceId) -> usize {
            usize::try_from(workspace.get()).unwrap_or(0)
        }
    }

    #[test]
    fn the_installed_host_lists_and_counts_by_workspace() {
        install(&Listing);
        let host = host().expect("installed");
        let titles = |workspace| host.sections(workspace).iter().map(Section::title).collect::<Vec<_>>();
        assert_eq!(titles(Some(WorkspaceId::new(3))), ["Workspace"]);
        assert_eq!(titles(None), ["Everywhere"]);
        assert_eq!(host.count(WorkspaceId::new(3)), 3);
    }
}
