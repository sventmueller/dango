//! What each part of the crate keeps, for an editor or for the app, as plain types that know no editor; what a part
//! does with them is in the module of its name.

pub(crate) mod actions;
pub(crate) mod agent_actions;
pub(crate) mod blocks;
pub(crate) mod commands;
pub(crate) mod completion;
pub(crate) mod formatting;
pub(crate) mod hover;
pub(crate) mod inlay;
pub(crate) mod joint;
pub(crate) mod lens;
pub(crate) mod marks;
pub(crate) mod navigation;
pub(crate) mod occurrences;
pub(crate) mod outline;
pub(crate) mod packaged;
pub(crate) mod recent;
pub(crate) mod search;
pub(crate) mod servers;
pub(crate) mod signature;
pub(crate) mod snippets;
pub(crate) mod status;
pub(crate) mod symbols;
pub(crate) mod tokens;
