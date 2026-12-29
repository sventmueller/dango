//! The app as the page reaches it (E99): the servers with their connectors, and what is set up elsewhere on this Mac.

use std::path::PathBuf;

use ide_connectors::wire::{Call, Connected, List, Models, Step};
use ide_core::explain::Explained;

use crate::found::Found;

/// A server that may keep connectors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    /// The added server's key; none for this Mac's.
    pub key: Option<String>,
    pub name: String,
}

/// What a server answers.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    List(List),
    Step(Step),
    Connected(Box<Connected>),
    Models(Models),
}

/// Hears a server's answer, or why there is none.
pub type Then = Box<dyn FnOnce(Result<Answer, Explained>)>;

pub trait Host {
    /// This Mac's server and the added ones.
    fn servers(&self) -> Vec<Server>;
    /// Why the server with `key` keeps no connectors; none where it does or is not reached yet.
    fn refuses(&self, key: Option<&str>) -> Option<String>;
    /// Asks the server off the main thread, for as long as a service may take to answer it.
    fn ask(&self, key: Option<&str>, call: Call, then: Then);
    /// The folders of the projects the user trusts on the server, as it names them.
    fn projects(&self, key: Option<&str>) -> Vec<PathBuf>;
    /// Reads off the main thread what agents on this Mac have set up themselves.
    fn find(&self, then: Box<dyn FnOnce(Vec<Found>)>);
    /// A server's connection took the place of `found`, which the app's own list no longer needs.
    fn adopted(&self, found: &Found);
}

ide_ui_common::host_slot! {
    /// Makes `host` the app the page belongs to; once, before the settings open.
    pub fn install(Host);
    pub(crate) fn host() expects "the app installs its host before the settings open";
}
