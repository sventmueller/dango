//! The app as the tab and the page reach it (E99).

use std::path::PathBuf;
use std::rc::Rc;

use ide_central::model::draft::Editing;
use ide_central::model::talk::Conversation;
use ide_central::model::{Line, Page};
use ide_central::wire::{Call, Talk, Task};
use ide_core::explain::Explained;
use ide_ui_common::workspace_host::WorkspaceId;
pub use ide_ui_settings::model::whereabouts::Away;
use ide_wire_types::Content;
use objc2_app_kit::NSWindow;
use serde::de::DeserializeOwned;

/// Hears what the server answered, or why it did not.
pub type Then = Box<dyn FnOnce(Result<Content, Explained>)>;

/// Nobody knows which server has the central workspace, as while it moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unknown;

pub trait Host {
    /// What the overview shows now.
    fn page(&self) -> Page;
    /// The conversation as far as it was read; the first call has the app read it and follow it from then on.
    fn conversation(&self) -> Option<Rc<Conversation>>;
    /// Changes what the app keeps of the conversation, which every view of it then shows.
    fn change(&self, change: Box<dyn FnOnce(&mut Conversation)>);
    /// Why nothing can be asked now, as the server that has it is away or none has; none where one can.
    fn away(&self) -> Option<Away>;
    fn is_away(&self) -> bool {
        self.away().is_some()
    }
    /// Whether the app still finds out which server has it.
    fn is_sought(&self) -> bool;
    /// What the server that has it is called after "auf"; none for this Mac's.
    fn server_name(&self) -> Option<String>;
    /// Opens what `line` stands for in its own project, in the window of `workspace` or in the one that has it open.
    fn open(&self, workspace: WorkspaceId, line: &Line);
    /// Opens the thread of `task` in its project, as [`Host::open`] does.
    fn open_task(&self, workspace: WorkspaceId, task: &Task);
    /// Shows the page of the settings where the user chooses the projects and who answers.
    fn show_settings(&self);
    /// Shows the page of the settings where the servers and the move between them are.
    fn show_servers(&self);
    /// Shows the page of the settings where the user connects services.
    fn show_services(&self);
    /// Shows the models on that page.
    fn show_models(&self);
    /// Which server has it, by its key and none for this Mac's; an error while the app does not know.
    fn seat(&self) -> Result<Option<String>, Unknown>;
    /// Runs `line`, which signs `agent` in to its subscription, in a terminal of `server`, which made the line.
    fn sign_in(&self, agent: &str, line: &str, server: Option<&str>);
    /// Shows the page of the settings with the calendar, reminders and chats of this Mac.
    fn show_sources(&self);
    /// Shows the reply to a chat `draft`, which is none of the drafts of the central workspace, in the window of
    /// `workspace`, or says that nobody has it any more.
    fn show_reply(&self, workspace: WorkspaceId, draft: String);
    /// What the user changed in the draft `draft` that the server does not have.
    fn edits(&self, draft: &str) -> Option<Editing>;
    fn keep_edits(&self, draft: &str, edits: Option<Editing>);
    /// Lets the user pick a folder of the server that has it, one on another machine, in a sheet of `window`.
    fn pick_folder(&self, window: &NSWindow, then: Box<dyn Fn(PathBuf)>);
    /// The name of the agent `agent`.
    fn agent_name(&self, agent: &str) -> String;
    /// Why the server offers no central workspace; none where it does or is not reached.
    fn refuses(&self) -> Option<String>;
    /// Asks the server `call` off the main thread.
    fn ask(&self, call: Call, then: Then);
}

ide_ui_common::host_slot! {
    /// Makes `host` the app this crate belongs to; once, before the first window opens.
    pub fn install(Host);
    pub(crate) fn host() expects "the app installs its host before the first window opens";
}

/// Asks the server `call`, which it answers with a `T`.
pub(crate) fn ask<T: DeserializeOwned>(call: Call, then: impl FnOnce(Result<T, Explained>) + 'static) {
    let read = |answer: Result<Content, Explained>| answer?.read().map_err(|why| Explained(why.to_string()));
    host().ask(call, Box::new(move |answer| then(read(answer))));
}

/// Asks the server `call`, which it answers with the conversation; every view shows that before `then` runs.
pub(crate) fn ask_talk(call: Call, then: impl FnOnce(Result<(), Explained>) + 'static) {
    ask::<Talk>(call, move |answer| {
        then(answer.map(|talk| host().change(Box::new(move |held| held.take(talk)))));
    });
}
