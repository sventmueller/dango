//! The AI tabs' sessions in the server (E291, docs/phase-22.md): a session whose launch can cross starts there and
//! runs on when the app quits; the rest, and every session while no server answers, stays in the app's registry,
//! which the tab then shows (E434). A tab that comes back with a session the server still runs joins it instead of
//! starting the agent again. A remote workspace's session runs in the server on its machine where there is one
//! (`remote`). Beside the sessions it holds what the app keeps of the servers' tabs without a window ([`tabs`]).
//!
//! The app hands itself along as [`Host`], and what answers later finds it again through its [`Back`]; the crate knows no
//! window and names tabs and sessions by their ids.
//!
//! The main thread never waits for a server (E430, docs/phase-29.md): what a tab reads of a session comes from what
//! the app keeps of it (`mirror`), and every call runs on the session's lane, in the order the tab made it, with the
//! answer handed back on the main thread. A prompt carries the id the tab made before sending it, under which the
//! server runs it at most once (E424). After the connection came back, every session is joined again with a whole
//! snapshot (E425, E426).
//!
//! The modules build on each other in this order, a later one only on earlier ones:
//! - what a call needs, without the app: `way`, `backoff`, `lane`, `hop`, `numbers`, [`tabs`], `rejoins`, `reads`;
//! - what the app keeps: `kept`, `mirror`, `calls`, `index`, `asleep`, `hosts`, `pulse`, held together by `agents`;
//! - the app as the sessions see it: `host`;
//! - what keeps the sessions up to date: `crossing`, `resting`, `following`, `links`;
//! - what the tabs call: `handle`, `served`, `health`, `starts`, `tabbed`, `apart`, `remote`, `routed`.

#![forbid(unsafe_code)]

use std::rc::Rc;

use ide_agent_host::reach::Sessions;

mod agents;
mod apart;
mod asleep;
mod backoff;
mod calls;
mod crossing;
#[cfg(test)]
mod fault;
mod following;
mod handle;
mod health;
mod hop;
mod host;
mod hosts;
mod index;
mod kept;
mod lane;
mod links;
mod mirror;
pub mod numbers;
#[cfg(feature = "selftest")]
pub mod probe;
mod pulse;
mod reads;
mod rejoins;
mod remote;
mod resting;
mod routed;
#[cfg(feature = "selftest")]
mod selftest_probe;
mod served;
mod starts;
mod tabbed;
pub mod tabs;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod way;

pub use agents::Agents;
pub use apart::{Joined, terminal as terminal_apart};
pub use backoff::{Backoff, Reconnects};
pub use following::{came_to_front, factory_fed, fed};
pub use health::{check as check_health, follow as follow_health, watch as watch_health};
pub use hop::{off_main, on_main};
pub use host::{AgentTabs, Back, Greeting, Host, ListedTabs, Return, Settled};
pub use links::{
    connected, disconnected, factory_connected, factory_disconnected, follows, joining, joining_own, listed,
    sessions_changed, sleeps, unreachable,
};
pub use mirror::{Learned, Opening};
pub use remote::{
    connect as connect_host, connect_pinned as connect_host_pinned, host_client, host_clients, with_host,
};
pub use served::Served;
pub use starts::open;
pub use tabbed::{Answered, TerminalAsk, terminal as terminal_tab};
pub use way::Way;

/// The sessions the AI tabs start, in the server where they can be, else in `local`, the app's own registry.
pub fn tab_sessions(cx: &dyn Host, local: Rc<dyn Sessions>) -> Rc<dyn Sessions> {
    Rc::new(routed::Routed {
        local,
        served: Served::new(cx),
    })
}
