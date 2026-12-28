//! The browser tab (E17): a `WKWebView` below a navigation row, which also previews a project's dev server (I7).
//!
//! What pages may do, decided here: every tab of the app shares WebKit's default website data store, so logins to a
//! dev server survive a restart as in Safari; the app itself keeps nothing of the pages. Pages get no way into the
//! app (no script message handlers, but for the console of an agent's tab) and open other apps' schemes never. A local file opens only inside its workspace;
//! what its page may read there, whether it runs JavaScript in a workspace the user does not trust and which files
//! another app may open are the app's `Limits`, the strictest by default. Pop-ups and `target=_blank` open as tabs,
//! downloads ask where to save, uploads take only what the user picks, camera and microphone stay off. A certificate
//! macOS does not trust can be accepted only for a development server (see `trust`), HTTP logins are asked for and
//! kept in memory until the app quits. A login from macOS AutoFill goes only into the main frame of the host it was
//! asked for (see `autofill`).
//!
//! A coding agent has tabs of its own (`agent`, E583), which share nothing with the user's: their cookies and storage
//! live in memory with them, no login or certificate of a client reaches them, downloads end in a temporary folder of
//! the agent's, and every site its pages move to is asked for through the app first. `agent::uses` holds what an agent
//! can ask, `agent::calls` and `agent::doing` how it is done, `agent::view` the tab with its delegates,
//! `agent::page` and the scripts beside it what runs in the page, and `site`, `wait`, `fault` what is decided without
//! WebKit.
//!
//! The crate knows workspaces only by their ids (`ide_ui_common::workspace_host`); the app adds and closes their tabs and
//! holds the browser's `State`, which it hands in (E99).

pub mod agent;
mod autofill;
mod controls;
mod dialogs;
mod downloads;
mod failure;
mod host;
mod notice;
mod observed;
mod rules;
mod tabs;
mod trust;
mod view;
mod web;

pub use host::{Host, install};
pub use rules::{FilesRead, Keys, Limits};
pub use tabs::{
    open_restored_page, open_restored_tab, open_tab, perform, relieve, reload_matching, url_of_tab, urls, validate,
};
pub use trust::may_accept;
pub use view::{Loader, State};
pub use web::set_local_cookie;
#[cfg(feature = "selftest")]
pub mod probe;
#[cfg(feature = "selftest")]
mod selftest_probe;
