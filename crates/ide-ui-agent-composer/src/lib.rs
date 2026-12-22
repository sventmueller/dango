//! The composer of the agent tab (E99): its text field with chips for attachments and `@` mentions, the suggestions
//! of commands, files and mentions under it, and dictation into it. The crate reaches the app through its `Host`:
//! the files of a workspace that match a mention, what a prompt takes from the workspace and the app's dictation.

pub mod dictated;
pub mod field;
pub mod host;
pub mod mention;
#[cfg(feature = "selftest")]
pub mod probe;
pub mod suggest;

use ide_ui_agent_kit::{attrs, format, outside, style, ui};

pub use field::{ComposeField, ComposerOwner, ComposerSetup};
pub use host::{ContextHost, DictatedField, Dictation, DictationHost, Hit, install};
