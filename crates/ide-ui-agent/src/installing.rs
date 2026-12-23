//! Making the app the one the agent tabs and the crates they are made of belong to.

use std::rc::Rc;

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
    ide_ui_agent_kit::install(Box::leak(Box::new(Kit(host))));
}

/// The app as the model of the agent tabs reaches it: the models an agent named, and the tabs on a session.
struct Model(&'static (dyn Host + Sync));

impl ide_ui_agent_model::host::Host for Model {
    fn learned_models(&self, agent: &str, models: &[ModelChoice]) {
        self.0.learned_models(agent, models);
    }

    fn tell_tabs(&self, session: ide_session::SessionId, text: &str) {
        crate::feed::tell_tabs(session, text);
    }
}

/// The app as the kit reaches it: the kit's part of the agent tabs' state and their timelines.
struct Kit(&'static (dyn Host + Sync));

impl ide_ui_agent_kit::host::Host for Kit {
    fn state(&self) -> Rc<ide_ui_agent_kit::State> {
        self.0.state().kit.clone()
    }

    fn figures_arrived(&self, changed: &[splat_render::js::Key]) {
        for tab in self.0.state().tabs() {
            tab.conversation().figures_arrived(changed);
        }
    }
}
