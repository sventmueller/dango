//! What the app's windows show and remember, without a window (docs/phase-35.md, E522): the record of what was open
//! and how a launch puts it back (`record`, `restore`, `launch`, `stored`, `waiting`), the places back and forward lead to
//! (`history`), which tabs are open, where a new one goes and what it is called (`open`, `placing`, `order`,
//! `titles`), what closing one or its window does and would lose (`closing`), where a closed one comes back (`closed`),
//! what the Problems panel lists (`problems`), when the window asks for trust and what the disk says of it (`question`,
//! `trust`), what the terminals' programs ask (`terminals`), what a click on the Dock icon brings back (`reopen`), and
//! the calls of the terminal command that wait for tabs (`calls`). The ids of tabs and the frames of windows are the
//! app's.

#![forbid(unsafe_code)]

pub mod calls;
pub mod closed;
pub mod closing;
mod flag;
pub mod history;
pub mod launch;
pub mod open;
pub mod order;
pub mod placing;
pub mod problems;
pub mod question;
pub mod record;
pub mod reopen;
pub mod restore;
pub mod stored;
pub mod terminals;
pub mod titles;
pub mod trust;
pub mod waiting;
