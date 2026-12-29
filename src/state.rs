//! What the parts of the app keep while it runs, as data alone: the app context owns it, the parts work on it. Nothing
//! here names a window or a part, so the context can own it all without knowing any of them.

#[cfg(feature = "selftest")]
pub(crate) mod heard;
pub(crate) mod house;
pub(crate) mod leitstand;
#[cfg(feature = "selftest")]
pub(crate) mod mac_sources;
pub(crate) mod panels;
pub(crate) mod reach;
pub(crate) mod records;
pub(crate) mod rounds;
pub(crate) mod servers;
pub(crate) mod terminal_starts;
pub(crate) mod terminals;
pub(crate) mod tool_server;
