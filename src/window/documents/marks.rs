//! What the tab of a document says about it: its title, its symbol's colours, the dot of its state, the ring of its
//! progress, whether it is a preview and whether it has unsaved changes.

use std::rc::Rc;

use ide_ui_common::defer::Key;
use ide_ui_common::workspace_host::AgentStatus;
use objc2::rc::Retained;
use objc2_app_kit::NSColor;

use super::Tabs;
use crate::window::tabs::{Document, TabWindow};
use crate::window::{TabId, TabKind};
use ide_window_model::titles::{self, Named};
use splat_i18n::t;

impl Tabs<'_> {
    /// Makes the document `id` an ordinary one if it is the preview document.
    pub(crate) fn keep(&self, id: TabId) {
        if let Some((tab, document)) = self.find(id)
            && document.is_preview()
        {
            document.set_preview(false);
            tab.refresh();
        }
    }

    /// Knows the document `id` by `key` from now on, as after its file was saved under another name.
    pub(crate) fn rekey(&self, id: TabId, key: Option<String>) {
        if let Some((tab, document)) = self.find(id) {
            document.set_key(key);
            tab.refresh();
        }
    }

    pub(crate) fn set_title(&self, id: TabId, title: &str) {
        if let Some((tab, document)) = self.find(id)
            && document.title() != title
        {
            document.set_title(title);
            tab.refresh();
        }
    }

    /// Shows `status` on the tab of the document `id`, as a dot where it has one.
    pub(crate) fn set_status(&self, id: TabId, status: AgentStatus) {
        if let Some((tab, document)) = self.find(id) {
            if document.status() != status {
                document.set_status(status);
                tab.refresh();
            }
            self.controller.workspace().status_may_have_changed();
        }
    }

    /// Shows `ring` on the tab of the document `id` while no document of the tab has a dot, or no ring.
    pub(crate) fn set_progress(&self, id: TabId, ring: Option<ide_window_model::terminals::progress::Ring>) {
        if let Some((tab, document)) = self.find(id) {
            document.set_progress(ring);
            tab.refresh_accessory();
        }
    }

    pub(crate) fn set_tint(&self, id: TabId, color: &NSColor) {
        if let Some((tab, document)) = self.find(id) {
            document.set_tint(color);
            tab.refresh();
        }
    }

    /// Shows the symbol of the document `id` in four colours, `colors` at its left, top, right and bottom point.
    pub(crate) fn set_four_colours(&self, id: TabId, colors: [Retained<NSColor>; 4]) {
        if let Some((tab, document)) = self.find(id) {
            document.set_four_colours(colors);
            tab.refresh();
        }
    }

    /// Marks the document `id` as having unsaved changes, or not; the first change keeps a preview document.
    pub(crate) fn set_dirty(&self, id: TabId, dirty: bool) {
        if let Some((_, document)) = self.find(id) {
            document.set_dirty(dirty);
            if dirty {
                document.set_preview(false);
            }
            // The first key after a save would otherwise wait for the tabs, the panes and their symbols.
            let (back, window) = (self.controller.context().back(), self.controller.id());
            let refresh = move || {
                let tab = back
                    .with(|cx| cx.windows().get(window.get())?.tabs().holding(id))
                    .flatten();
                if let Some(tab) = tab {
                    tab.refresh();
                }
            };
            let key = Key::Unsaved {
                workspace: window.get(),
                tab: id.get(),
            };
            crate::defer::put(self.controller.context(), key, Box::new(refresh));
        }
    }

    /// Names every window tab after its document in front, told apart from tabs of the same name; `own` gets its
    /// title again even when it reads the same, as its icon or style may have changed.
    pub(in crate::window) fn retitle(&self, own: Option<&TabWindow>) {
        let shown: Vec<(Rc<TabWindow>, Rc<Document>)> = self
            .all()
            .into_iter()
            .filter_map(|tab| tab.named_after().map(|doc| (tab, doc)))
            .collect();
        let titles: Vec<String> = shown.iter().map(|(_, doc)| doc.title()).collect();
        let keys: Vec<Option<String>> = shown.iter().map(|(_, doc)| doc.key()).collect();
        let named: Vec<Named<TabKind>> = shown
            .iter()
            .zip(titles.iter().zip(&keys))
            .map(|((_, doc), (title, key))| Named {
                title,
                kind: doc.kind,
                adds: kind_name(doc.kind),
                key: key.as_deref(),
            })
            .collect();
        for ((tab, _), title) in shown.iter().zip(titles::distinct(&named)) {
            let is_own = own.is_some_and(|own| std::ptr::eq(&**tab, own));
            if is_own || tab.shown_title() != title {
                tab.show_title(&title);
            }
        }
    }
}

/// What a tab of `kind` adds to a name it shares with a tab of another kind.
fn kind_name(kind: TabKind) -> Option<&'static str> {
    match kind {
        TabKind::Browser => Some(t("Browser")),
        TabKind::Preview => Some(t("Vorschau")),
        TabKind::Terminal => Some(t("Terminal")),
        TabKind::Agent => Some(t("Agent")),
        TabKind::Plan => Some(t("Plan")),
        TabKind::Diff => Some(t("Änderungen")),
        _ => None,
    }
}
