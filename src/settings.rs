//! The settings window's `Host` (E99), answered from the app context, and the entry points the CI panel opens it
//! through.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use ide_core::settings::Key;
use ide_factory::models::Catalog;
use ide_factory::routing::Agent;
use ide_factory::workflow::UserDefaults;
use ide_ui_settings::model::sync::Status;
use objc2::MainThreadMarker;

use crate::context::AppContext;
use crate::host::AppHost;
use crate::settings_sync;

/// Brings the settings window to the front on its CI tab.
pub(crate) fn show_ci(cx: &AppContext, mtm: MainThreadMarker) {
    ide_ui_settings::show_ci(cx.settings(), mtm);
}

/// Something else changed the CI settings; an open settings window shows them again.
pub(crate) fn ci_changed(cx: &AppContext) {
    ide_ui_settings::ci_changed(cx.settings());
}

impl ide_ui_settings::StateHost for AppHost {
    fn state(&self) -> Rc<ide_ui_settings::State> {
        self.context().settings().clone()
    }
}

impl ide_ui_settings::GeneralHost for AppHost {
    fn chat_font_size(&self) -> &'static Key<f64> {
        &crate::agent_tab::CHAT_FONT_SIZE
    }

    fn iphone(&self) -> Option<&'static Key<bool>> {
        crate::companion::entitled().then_some(&crate::companion::ENABLED)
    }

    fn show_ignored_files(&self, on: bool) {
        crate::window::show_ignored_files(&self.context(), on);
    }

    fn set_terminal_font_size(&self, size: f64) {
        crate::terminal::set_font_size(size);
    }

    fn set_option_as_meta(&self, on: bool) {
        crate::terminal::set_option_as_meta(on);
    }
}

impl ide_ui_settings::SyncHost for AppHost {
    fn sync_enabled(&self) -> bool {
        ide_core::settings::Settings::load_user().get(&settings_sync::ENABLED)
    }

    fn sync_available(&self) -> bool {
        settings_sync::available()
    }

    fn sync_status(&self) -> Status {
        match settings_sync::status(&self.context()) {
            settings_sync::Status::Off => Status::Off,
            settings_sync::Status::NoICloud => Status::NoICloud,
            settings_sync::Status::Running => Status::Running,
            settings_sync::Status::Paused => Status::Paused,
            settings_sync::Status::Failed(why) => Status::Failed(why),
        }
    }

    fn set_sync_enabled(&self, on: bool) {
        if let Some(mtm) = MainThreadMarker::new() {
            settings_sync::set_enabled(&self.context(), mtm, on);
        }
    }

    fn use_sync_folder(&self, folder: &Path) {
        if let Some(mtm) = MainThreadMarker::new() {
            settings_sync::use_folder(&self.context(), mtm, folder);
        }
    }
}

impl ide_ui_settings::AgentsHost for AppHost {
    fn agents_changed(&self) {
        crate::window::refresh_agent_choices(&self.context());
    }

    fn environment(&self) -> Option<&'static [(String, String)]> {
        crate::environment::get()
    }

    fn wait_for_environment(&self, limit: Duration) {
        let _ = crate::environment::wait(limit);
    }

    fn open_projects(&self) -> Vec<PathBuf> {
        crate::window::open_projects(&self.context())
    }

    fn agent_accounts(&self) -> &'static ide_core::settings::Key<bool> {
        &crate::agent_accounts::ENABLED
    }
}

impl ide_ui_settings::CiHost for AppHost {
    fn ci_hosts(&self) -> &'static Key<Vec<String>> {
        &crate::ci_panel::CI_HOSTS
    }

    fn ci_oauth_clients(&self) -> &'static Key<Vec<String>> {
        &crate::ci_panel::CI_OAUTH_CLIENTS
    }

    fn ci_changed(&self) {
        crate::ci_panel::settings_changed();
    }
}

impl ide_ui_settings::OrdersHost for AppHost {
    fn order_defaults(&self) -> UserDefaults {
        crate::leitstand_ui::defaults()
    }

    fn set_order_defaults(&self, defaults: &UserDefaults) {
        crate::leitstand_ui::set_defaults(defaults);
    }

    fn models(&self, agent: &Agent) -> Catalog {
        crate::leitstand::models::of(agent, None)
    }
}

#[cfg(feature = "dictation")]
impl ide_ui_settings::DictationHost for AppHost {
    fn dictation_choices(&self, settings: &ide_core::settings::Settings) -> lowspeak::dictation::Choices {
        crate::dictation::in_settings(settings)
    }

    fn change_dictation(&self, change: Box<dyn FnOnce(&mut lowspeak::dictation::Choices) + '_>) -> std::io::Result<()> {
        crate::dictation::change(change)
    }

    fn lowspeak_offered(
        &self,
        settings: &ide_core::settings::Settings,
        lowspeak: &lowspeak::dictation::Choices,
    ) -> bool {
        crate::dictation::lowspeak_offer(settings, lowspeak)
    }

    fn answer_lowspeak_offer(
        &self,
        settings: &mut ide_core::settings::Settings,
        lowspeak: &lowspeak::dictation::Choices,
        take: bool,
    ) -> std::io::Result<()> {
        crate::dictation::answer_offer(settings, lowspeak, take)
    }

    fn dictate_with_fn(&self) -> &'static Key<bool> {
        &crate::dictation::DICTATE_WITH_FN
    }
}
