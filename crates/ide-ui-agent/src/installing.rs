//! Making the app the one the agent tabs and the crates they are made of belong to.

use ide_session::ModelChoice;

use crate::host::{Host, install_app};

/// Makes `host` the app the agent tabs belong to, and the app of the crates they are made of; once, before the first
/// agent tab opens.
pub fn install(host: &'static (dyn Host + Sync)) {
    install_app(host);
    ide_ui_agent_composer::install(host);
    #[cfg(feature = "own-agent")]
    ide_ui_agent_own::install(host);
    ide_ui_agent_model::install(Box::leak(Box::new(Model(host))));
}

/// The app as the model of the agent tabs reaches it: the models an agent named, and the tabs on a session.
struct Model(&'static (dyn Host + Sync));

impl ide_ui_agent_model::host::Host for Model {
    fn learned_models(&self, agent: &str, models: &[ModelChoice]) {
        self.0.learned_models(agent, models);
    }

    fn tell_tabs(&self, session: ide_session::SessionId, text: &str) {
        crate::feed::tell_tabs(&self.0.state(), session, text);
    }
}
