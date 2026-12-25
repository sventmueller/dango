//! What an agent tab holds and decides without AppKit (E98, E99): its state with the queue, the picks and the
//! outbox, the session it drives in a registry and the source of its thread, how a prompt flows to the session and
//! back, what the tab does after news of its session and in which order, what a tab without a running session rests
//! on, the work of its session, the output of a background task, and behind the feature `headless` a tab without its
//! window for tests. The crate reaches the app through its `Host`, which the agent tabs install.

pub mod checkpoint;
pub mod driven;
pub mod flow;
pub mod fork;
#[cfg(any(test, feature = "headless"))]
pub mod headless;
pub mod host;
pub mod model;
pub mod news;
pub mod plan_plus;
#[cfg(feature = "selftest")]
pub mod probe;
pub mod refresh;
pub mod remote_transcript;
pub mod resting;
pub mod source;
pub mod task_output;
pub mod work;

pub use driven::{Link, Rested, Sessions, Sleeper, Unsent};
pub use host::install;
pub use ide_session::agents::Agent;
pub use ide_session::choices::AgentChoice;
pub use model::outbox::ASK_WITHIN;
