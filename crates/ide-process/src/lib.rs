//! Every process the app starts goes through one supervisor: in a process group of its own, listed for the activity
//! view, and ended in order — a graceful step, then SIGTERM, then SIGKILL — when it is stopped or the app quits.
//! [`tool`] finds and runs the short-lived helper programs the installers and the discovery of servers need. The
//! supervisor is also the `ide_core::Spawner` the terminal sessions hand their shells to, so a process has one
//! register and one reaper. Signposts, thread priorities, the login shell's environment and the system's process table
//! are in `ide_core`; [`shell_env`] reads that environment through the supervisor, and [`project_env`] what direnv and
//! mise add to it for a project.
//!
//! [`complete`] runs a short-lived program such as Prettier or `docker` to its end within one deadline and limits on
//! its output (E319, E326).
//!
//! For work orders (phase 13): [`gate`] runs a gate command as `Kind::Gate` with a deadline and an output cap and
//! confirms the end of its whole process group; [`sandbox`] builds the `sandbox-exec` profiles of the own agent's shell
//! tool and of gates; [`order_env`] narrows the login shell's environment to what an order may see. [`leftovers`]
//! ends on the next launch the groups of long-lived children a crashed app left.

mod agent_tree;
pub mod complete;
mod file_watch;
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub mod fuzzing;
pub mod gate;
mod kind;
pub mod leftovers;
pub mod login_env;
pub mod order_env;
pub mod pipes;
mod priority;
pub mod private_dir;
pub mod project_env;
pub mod reaper;
pub mod sandbox;
pub mod shell_env;
mod spawner;
pub mod supervisor;
pub mod tail;
pub mod tool;

pub use agent_tree::Held;
pub use ide_base::framing;
pub use supervisor::{Ending, Event, Kind, OWNER, ProcessId, ProcessInfo, Spawned, Subscription, Supervisor};
