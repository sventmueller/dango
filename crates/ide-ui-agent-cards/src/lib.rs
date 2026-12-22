//! The cards of the agent tab's timeline (E99): one per entry of the thread, an answer, a thought, a tool call with its
//! input and output, a subagent, a request, a plan with the user's comments, a notice; the read-only text in them and
//! the row that holds a card. The timeline that lays them out, keeps and parks them stays with the tab.

pub mod cards;
pub mod plan;
pub mod row;
pub mod text;

use ide_ui_agent_kit::{attrs, format, markdown, outside, style, ui};
