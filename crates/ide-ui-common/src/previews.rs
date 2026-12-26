//! One preview tab per workspace, for an app whose own tabs know no previews.

use std::cell::RefCell;
use std::collections::HashMap;

use objc2::rc::Retained;
use objc2_app_kit::NSView;

use crate::workspace_host::{TabId, TabKind, TabsHost, WorkspaceId};

/// The preview tab of each workspace that has one.
#[derive(Debug, Default)]
pub struct Previews(RefCell<HashMap<WorkspaceId, TabId>>);

impl Previews {
    /// Answers [`TabsHost::add_preview_tab`] with a tab of `host`, closing the preview before it if it is still open.
    pub fn add(
        &self,
        host: &impl TabsHost,
        workspace: WorkspaceId,
        (kind, key): (TabKind, Option<String>),
        title: &str,
        view: Retained<NSView>,
    ) -> Option<TabId> {
        let added = host.add_tab(workspace, kind, key, title, view);
        if let Some(before) = self
            .replace(workspace, added)
            .filter(|tab| host.holds_tab(workspace, *tab))
        {
            host.close_tab(workspace, before);
        }
        added
    }

    /// Makes `added` the preview of `workspace`; the one before it.
    fn replace(&self, workspace: WorkspaceId, added: Option<TabId>) -> Option<TabId> {
        let mut previews = self.0.borrow_mut();
        match added {
            Some(added) => previews.insert(workspace, added),
            None => previews.remove(&workspace),
        }
    }

    /// Answers [`TabsHost::keep_tab`].
    pub fn keep(&self, workspace: WorkspaceId, tab: TabId) {
        let mut previews = self.0.borrow_mut();
        if previews.get(&workspace) == Some(&tab) {
            previews.remove(&workspace);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: WorkspaceId = WorkspaceId::new(1);
    const THERE: WorkspaceId = WorkspaceId::new(2);

    #[test]
    fn a_preview_replaces_the_one_before_it_in_its_workspace() {
        let previews = Previews::default();
        assert_eq!(previews.replace(HERE, Some(TabId::new(1))), None);
        assert_eq!(previews.replace(THERE, Some(TabId::new(2))), None);
        assert_eq!(previews.replace(HERE, Some(TabId::new(3))), Some(TabId::new(1)));
    }

    #[test]
    fn a_kept_preview_is_not_replaced_and_keeping_another_tab_changes_nothing() {
        let previews = Previews::default();
        previews.replace(HERE, Some(TabId::new(1)));
        previews.keep(HERE, TabId::new(9));
        previews.keep(THERE, TabId::new(1));
        assert_eq!(previews.replace(HERE, Some(TabId::new(2))), Some(TabId::new(1)));
        previews.keep(HERE, TabId::new(2));
        assert_eq!(previews.replace(HERE, Some(TabId::new(3))), None);
    }
}
