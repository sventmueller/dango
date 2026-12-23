//! What the app's windows show and remember, without a window (docs/phase-35.md, E522): the record of what was open
//! and how a launch puts it back (`record`, `restore`, `stored`, `waiting`), the places back and forward lead to
//! (`history`), which tabs are open, where a new one goes and what it is called (`open`, `placing`, `order`,
//! `titles`), what the Problems panel lists (`problems`), when the window asks for trust and what the disk says of
//! it (`question`, `trust`), and what the terminals' programs ask (`terminals`). The ids of tabs and the frames of
//! windows are the app's.

#![forbid(unsafe_code)]

mod flag;
pub mod history;
pub mod open;
pub mod order;
pub mod placing;
pub mod problems;
pub mod question;
pub mod record;
pub mod restore;
pub mod stored;
pub mod terminals;
pub mod titles;
pub mod trust;
pub mod waiting;
