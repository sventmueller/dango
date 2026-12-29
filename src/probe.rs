//! The one surface the self-test's scenarios read the app's own code through: plain data and the actions the user's
//! controls run. The `selftest_probe` modules of the production files behind it are its implementation, which no
//! scenario names (`cargo xtask rules`); the UI crates have probe surfaces of their own.

pub(crate) use crate::central::selftest_probe::*;
pub(crate) use crate::companion::grant::selftest_probe::*;
pub(crate) use crate::feedback::selftest_probe::*;
pub(crate) use crate::health::selftest_probe::*;
pub(crate) use crate::leitstand::selftest_probe::*;
pub(crate) use crate::leitstand_ui::selftest_probe::*;
pub(crate) use crate::mac_sources::selftest_probe::*;
pub(crate) use crate::mcp::browsing::selftest_probe::*;
pub(crate) use crate::problems::selftest_probe::*;
pub(crate) use crate::project::selftest_probe::*;
pub(crate) use crate::server_link::selftest_probe::*;
pub(crate) use crate::server_tabs::selftest_probe::*;
pub(crate) use crate::server_workspaces::selftest_probe::*;
pub(crate) use crate::servers::selftest_probe::*;
pub(crate) use crate::session::selftest_probe::*;
pub(crate) use crate::settings_sync::selftest_probe::*;
pub(crate) use crate::site_preview::selftest_probe::*;
pub(crate) use crate::terminal::selftest_probe::*;
pub(crate) use crate::window::selftest_probe::*;
