//! What the Leitstand's runtime calls of the app from any thread (E99).

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ide_agent::{Config, Diagnostics, Endpoint, ModelChoice};
use ide_core::explain::Explained;
use ide_factory::ids::BranchName;
use ide_thread::ThreadId;
use ide_ui_agent::own_agent;
use ide_ui_factory::model::detail::ForgeAccess;

use crate::window::Back;

/// What the Leitstand's runtime calls of the app from any thread.
pub(crate) struct LeitstandServices {
    /// The app's keychain, where API key accounts keep their keys.
    pub(crate) secrets: Arc<dyn ide_secrets::SecretStore>,
    pub(crate) back: Back,
}

impl ide_leitstand::LoginHost for LeitstandServices {
    fn login(&self) -> Option<&'static [(String, String)]> {
        crate::environment::get()
    }

    fn wait_login(&self, timeout: Duration) -> Option<&'static [(String, String)]> {
        crate::environment::wait(timeout)
    }

    fn git(&self) -> Option<ide_git::Git> {
        ide_ui_git::git()
    }

    fn agent_account(
        &self,
        harness: ide_session::accounts::Harness,
    ) -> Result<Option<ide_session::accounts::Chosen>, Explained> {
        Ok(crate::agent_accounts::chosen(&*self.secrets, harness))
    }

    fn limit_reached(&self, limit: &ide_leitstand::wire::AccountLimit) -> Option<String> {
        let spent = (limit.agent.as_str(), limit.account.as_str());
        let name = ide_accounts::switching::taken_over_from(
            &mut ide_core::settings::Settings::load_user(),
            spent,
            limit.orders_share,
            limit.resets,
        )?;
        let back = self.back.clone();
        ide_ui_common::util::main_soon(move || {
            back.with(|cx| crate::window::account_menu::refresh_items(cx));
        });
        Some(name)
    }
}

impl ide_leitstand::TrustHost for LeitstandServices {
    fn is_trusted(&self, root: &Path) -> bool {
        crate::trust::is_trusted_from(&self.back, root)
    }
}

impl ide_leitstand::ForgeHost for LeitstandServices {
    fn on_lane(&self, job: Box<dyn FnOnce() + Send>) -> bool {
        crate::ci_panel::on_lane(job, |_| {})
    }

    fn client(&self, root: &Path) -> Result<ide_ci::Client, ide_ci::Error> {
        crate::ci_panel::client(root)
    }

    fn remote_client(&self, root: &Path) -> Result<(String, ide_ci::Client), ide_ci::Error> {
        crate::ci_panel::remote_client(root)
    }

    fn access(&self, root: &Path) -> ForgeAccess {
        crate::ci_panel::access(root)
    }

    fn default_branch(&self, root: &Path) -> Option<BranchName> {
        crate::ci_panel::default_branch(root).map(BranchName::new)
    }
}

/// Only the server draws the bounds such an order runs in.
impl ide_leitstand::LimitedHost for LeitstandServices {}

impl ide_leitstand::OwnAgentHost for LeitstandServices {
    fn own_choice(&self) -> Option<(ModelChoice, Endpoint)> {
        let choice = own_agent::default_choice()?;
        let endpoint = own_agent::endpoint(&choice.endpoint)?;
        own_agent::usable(&endpoint).then_some((choice, endpoint))
    }

    fn own_config(
        &self,
        thread: ThreadId,
        root: &Path,
        choice: &ModelChoice,
        diagnostics: Arc<dyn Diagnostics>,
    ) -> Result<Config, Explained> {
        own_agent::config(thread, root, choice, true, diagnostics, None)
    }
}
