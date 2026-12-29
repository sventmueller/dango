//! The documents of the tabs as a window's layout keeps them: how each kind the window does not know itself opens again
//! after a restart (E60), and what lets go of one that closes.

use std::path::Path;

use ide_layout::Tab;
use ide_ui_common::disk;
use ide_ui_common::workbench::Panel;
use ide_ui_common::workspace_host::{TabId, TabKind};

use crate::window::WindowController;
use crate::window::beyond::DocumentsHost;

pub(super) struct Documents;

/// A tab of the central workspace, by its key.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct KeptCentral {
    key: String,
}

impl ide_layout::Kind for KeptCentral {
    const NAME: &'static str = "central";
}

fn kept_central(key: &str) -> Option<Tab> {
    let kept = KeptCentral { key: key.to_owned() };
    Tab::new(&kept).filter(|_| ide_ui_central::is_kept(key))
}

fn reopen_central(controller: &WindowController, tab: &Tab) -> Option<bool> {
    let KeptCentral { key } = tab.read()?;
    Some(controller.workspace().is_central() && ide_ui_central::reopen(controller.handle().id(), &key))
}

impl DocumentsHost for Documents {
    fn kept(&self, controller: &WindowController, id: TabId, kind: TabKind, key: Option<&str>) -> Option<Tab> {
        match kind {
            TabKind::Terminal => kept_terminal(controller, id),
            TabKind::Browser => kept_page(controller, id),
            TabKind::Console => crate::debug::console_of_tab(controller, id)
                .and_then(|(title, history)| Tab::new(&crate::debug::KeptConsole { title, history })),
            TabKind::Leitstand => Tab::new(&ide_ui_factory::KeptLeitstand {}),
            TabKind::Order => key.and_then(kept_order),
            TabKind::Draft | TabKind::Tasks => key.and_then(kept_central),
            TabKind::Automation => {
                key.and_then(|key| kept_central(key).or_else(|| crate::automation::kept(controller, key)))
            }
            TabKind::Preview => key.and_then(crate::preview::kept),
            TabKind::Editor
            | TabKind::Welcome
            | TabKind::Agent
            | TabKind::Diff
            | TabKind::Log
            | TabKind::Plan
            | TabKind::Overview
            | TabKind::File => None,
        }
    }

    fn kept_closed(&self, controller: &WindowController, id: TabId, kind: TabKind, key: Option<&str>) -> Option<Tab> {
        if kind != TabKind::Terminal {
            return self.kept(controller, id, kind, key);
        }
        let folder = crate::terminal::folder_of_closing(controller, id)?;
        Tab::new(&crate::terminal::KeptTerminal { folder, server: None })
    }

    fn needs_no_trust(&self, tab: &Tab) -> bool {
        tab.is::<crate::terminal::KeptTerminal>()
    }

    fn reopen(&self, controller: &WindowController, tab: &Tab, root: &Path, trusted: bool) -> Option<bool> {
        if let Some(crate::browser::KeptPage { url }) = tab.read() {
            crate::browser::open_tab(controller, Some(&url));
            return Some(true);
        }
        crate::preview::reopen(controller, tab)
            .or_else(|| reopen_central(controller, tab))
            .or_else(|| reopen_order(controller, tab))
            .or_else(|| crate::automation::reopen(controller, tab))
            .or_else(|| reopen_console(controller, tab))
            .or_else(|| trusted.then(|| reopen_trusted(controller, root, tab)))
    }

    fn closing(&self, controller: &WindowController, id: TabId) {
        crate::debug::closing(controller, id);
        crate::server_tabs::closing(controller, id);
        crate::terminal::closing(controller, id);
    }
}

fn kept_terminal(controller: &WindowController, id: TabId) -> Option<Tab> {
    let folder = crate::terminal::folder_of_tab(controller, id)?;
    Tab::new(&crate::terminal::KeptTerminal {
        folder,
        server: crate::terminal::server_terminal_of_tab(controller, id),
    })
}

fn kept_page(controller: &WindowController, id: TabId) -> Option<Tab> {
    let url = crate::browser::url_of_tab(controller, id)?;
    match crate::site_preview::page_of(controller.context(), &url) {
        Some(path) => Tab::new(&crate::site_preview::KeptSite { path }),
        None => Tab::new(&crate::browser::KeptPage { url }),
    }
}

fn kept_order(key: &str) -> Option<Tab> {
    if let Some(draft) = ide_ui_factory::draft_of_tab_key(key) {
        return Tab::new(&ide_ui_factory::KeptDraft {
            draft: draft.to_string(),
        });
    }
    let order = ide_ui_factory::order_of_tab_key(key)?;
    Tab::new(&ide_ui_factory::KeptOrder {
        order: order.to_string(),
    })
}

/// Opens a tab of the Leitstand, which only shows what the factory knows; orders come back paused on their own.
fn reopen_order(controller: &WindowController, tab: &Tab) -> Option<bool> {
    let attach = || controller.folder().attach_panel(Panel::Leitstand);
    if tab.is::<ide_ui_factory::KeptLeitstand>() {
        attach();
        return Some(crate::leitstand_ui::reopen_leitstand(controller));
    }
    if let Some(ide_ui_factory::KeptOrder { order }) = tab.read() {
        attach();
        return Some(crate::leitstand_ui::reopen_order(controller, &order));
    }
    let ide_ui_factory::KeptDraft { draft } = tab.read()?;
    attach();
    Some(crate::leitstand_ui::reopen_draft(controller, &draft))
}

/// Opens a debug console with its history; no session starts or attaches.
fn reopen_console(controller: &WindowController, tab: &Tab) -> Option<bool> {
    let crate::debug::KeptConsole { title, history } = tab.read()?;
    controller.folder().attach_panel(Panel::Debug);
    Some(crate::debug::reopen_console(controller, &title, history))
}

/// Opens `tab` of a kind that runs what the folder configures; whether it opened.
fn reopen_trusted(controller: &WindowController, root: &Path, tab: &Tab) -> bool {
    if let Some(crate::terminal::KeptTerminal { folder, server }) = tab.read() {
        let folder = Some(folder.as_path()).filter(|f| !disk::folder_gone(f));
        match server {
            Some(server) => crate::terminal::reopen_tab(controller, folder, server),
            None => crate::terminal::open_again(controller, folder),
        }
        return true;
    }
    if let Some(crate::site_preview::KeptSite { path }) = tab.read()
        && !disk::file_gone(&path)
    {
        crate::site_preview::open(controller, &path);
        return true;
    }
    if tab.read::<crate::terminal::KeptCli>().is_some() {
        crate::terminal::open_tab(controller, Some(root));
        return true;
    }
    false
}
