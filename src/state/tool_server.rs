//! What the app keeps for the agents it does something for: the errands that run, the question to the user that is open,
//! those that wait behind it, and each agent's language tools.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use ide_agent_core::language::{Cancellation, LanguageTools};
use ide_mcp::wire::{Ask, Verdict};
use ide_ui_browser::agent::Who;
use ide_ui_common::workspace_host::WorkspaceId;
use objc2::rc::Retained;
use objc2_app_kit::NSWindow;

/// What goes on once the user decided.
pub(crate) type Decided = Box<dyn FnOnce(Verdict)>;

/// A question whether an agent may do something, which `then` hears exactly once.
pub(crate) struct Question {
    pub(crate) id: u64,
    pub(crate) workspace: WorkspaceId,
    pub(crate) asked: Ask,
    pub(crate) cancel: Cancellation,
    pub(crate) then: Decided,
}

#[derive(Default)]
pub(crate) struct ToolServer {
    pub(crate) next: Cell<u64>,
    /// How each of the last errands is taken back, by its id.
    pub(crate) running: RefCell<VecDeque<(String, Cancellation)>>,
    /// The question on screen with its sheet.
    pub(crate) shown: RefCell<Option<(u64, Retained<NSWindow>)>>,
    pub(crate) waiting: RefCell<VecDeque<Question>>,
    /// By who asks and where, since the ids of listed code actions belong to one agent.
    pub(crate) language: RefCell<HashMap<(Who, PathBuf), Arc<dyn LanguageTools>>>,
}
