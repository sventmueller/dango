//! The app as the model of the agent tabs reaches it: the models an agent named, and the tabs on a session.

use ide_session::{ModelChoice, SessionId};

/// What the model of the agent tabs needs of the app.
pub trait Host {
    /// The models the agent with the id `agent` offers, as its CLI just named them, for the settings.
    fn learned_models(&self, agent: &str, models: &[ModelChoice]);
    /// Shows `text` in the windows of the agent tabs on `session`, as for what its registry refused after the tab went
    /// on (E430).
    fn tell_tabs(&self, session: SessionId, text: &str);
}

ide_ui_common::host_slot! {
    /// Makes `host` the app the model of the agent tabs belongs to; once, before the first agent tab opens.
    pub fn install(Host);
    /// The app the model of the agent tabs belongs to.
    pub fn host() expects "the agent tabs install the model's host before the first agent tab";
}
