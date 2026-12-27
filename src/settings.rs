//! The settings window's `Host` (E99), answered from the app context.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use ide_core::explain::{Explain, Explained};
use ide_core::settings::{Declared, Key, Settings};
use ide_factory::models::Catalog;
use ide_factory::routing::Agent;
use ide_factory::workflow::UserDefaults;
use ide_terminal_config::Chord;
use ide_ui_settings::keys::{AGENTS_OFFERED, APPEARANCE, THEME, TRANSPARENCY};
use ide_ui_settings::model::server::{DeviceView, NetworkView, RefusedView, ServerView};
use ide_ui_settings::model::sync::Status;
use ide_wire::{ClientInfo, ClientKind};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSEvent, NSWorkspace};
use objc2_foundation::{NSString, NSURL};
use splat_i18n::t;

use crate::app_host::AppHost;
use crate::{server_link, settings_sync};

impl ide_ui_settings::StateHost for AppHost {
    fn state(&self) -> Rc<ide_ui_settings::State> {
        self.context().settings().clone()
    }
}

impl ide_ui_settings::PartsHost for AppHost {
    fn editor(&self) -> ide_ui_editor::State {
        self.context().editor().clone()
    }

    fn language_servers(&self) -> ide_ui_lsp::LspState {
        self.context().lsp().clone()
    }

    #[cfg(feature = "dictation")]
    fn dictation(&self) -> Rc<ide_ui_dictation::State> {
        self.context().dictation().clone()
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
        crate::terminal::set_font_size(&self.context(), size);
    }
}

impl ide_ui_settings::ShortcutsHost for AppHost {
    fn keymap(&self) -> ide_keymap::Keymap {
        self.context().keymap().borrow().clone()
    }

    fn chord_of(&self, event: &NSEvent) -> Option<Chord> {
        ide_ui_terminal::chord_of(event)
    }

    fn glyphs(&self, chord: &Chord) -> String {
        ide_ui_terminal::palette::glyphs(chord)
    }

    fn change_shortcuts(&self, changes: &[(&'static str, Option<String>)]) -> Result<(), Explained> {
        ide_keymap::change_entries(&ide_keymap::Keymap::user_path(), changes)
            .map_err(|error| Explained(error.explain()))?;
        if let Some(mtm) = MainThreadMarker::new() {
            crate::menu::reinstall(&self.context(), mtm);
            settings_sync::request(mtm);
        }
        Ok(())
    }
}

/// Has the app follow the settings `names` that no part of it owns: its appearance and the agents of new tabs.
pub(crate) fn changed(cx: &crate::window::AppContext, names: &[String]) {
    let is = |setting: Declared| names.iter().any(|name| name == setting.name);
    if is(APPEARANCE.declared()) || is(THEME.declared()) || is(TRANSPARENCY.declared()) {
        crate::look::again(&cx.back());
    }
    if is(AGENTS_OFFERED.declared()) {
        ide_session::agents::set_offer(Settings::load_user().get(&AGENTS_OFFERED));
        ide_ui_agent::agents_changed(cx.agent());
        crate::window::refresh_agent_choices(cx);
    }
}

/// Applies at launch what [`changed`] follows later, before any window opens.
pub(crate) fn launched(cx: &crate::window::AppContext, settings: &Settings, mtm: MainThreadMarker) {
    crate::look::launched(cx, settings, mtm);
    ide_session::agents::set_offer(settings.get(&AGENTS_OFFERED));
}

impl ide_ui_settings::ServerHost for AppHost {
    fn server(&self) -> Option<ServerView> {
        let status = self.context().server().status()?;
        let clients = status.clients.iter().map(client_name).collect();
        Some(ServerView::new(status.version, status.started_ms / 1000, clients))
    }

    fn server_failure(&self) -> Option<ide_core::explain::Explained> {
        self.context().server().failure()
    }

    fn can_start_server(&self) -> bool {
        server_link::can_start(&self.context())
    }

    fn restart_server(&self) {
        server_link::restart(&self.context());
    }

    fn quit_server(&self) {
        server_link::quit(&self.context());
    }

    fn show_server_log(&self) {
        let logs = ide_core::paths::logs_dir();
        let url = NSURL::fileURLWithPath(&NSString::from_str(&logs.to_string_lossy()));
        NSWorkspace::sharedWorkspace().openURL(&url);
    }

    fn ask_server_starts_at_login(&self, mtm: MainThreadMarker, then: Box<dyn FnOnce(bool)>) {
        ide_ui_common::disk::asked_here(
            mtm,
            &ide_core::lane::WORK,
            "asking whether the server starts at login",
            server_link::starts_at_login,
            then,
        );
    }

    fn set_server_starts_at_login(&self, on: bool) -> Result<(), ide_core::explain::Explained> {
        server_link::set_starts_at_login(on)
    }

    fn server_network(&self) -> Option<NetworkView> {
        let client = self.context().server().client();
        let offers = |name: &str| client.as_ref().is_some_and(|client| client.can(name));
        if client.is_some() && !offers(ide_wire::capability::NETWORK) {
            return Some(NetworkView::not_offered());
        }
        let network = self.context().server().network()?;
        let devices = (network.devices.into_iter())
            .map(|device| {
                DeviceView::new(device.id, device.name, device.seen_ms.map(|seen| seen / 1000)).lapsed(device.lapsed)
            })
            .collect();
        let view = NetworkView::new(
            network.state.settings.listen != ide_wire::Listen::Off,
            network.state.listening,
            network
                .state
                .pairing
                .map(|pairing| (pairing.code, pairing.until_ms / 1000)),
            devices,
        );
        let refused = crate::companion::grant::refused().into_iter();
        Some(
            view.pairing(offers(ide_wire::capability::DEVICES))
                .in_local_network(network.state.settings.local_network)
                .with_refused(
                    refused
                        .map(|(id, name, mark)| RefusedView::new(id, name, mark))
                        .collect(),
                ),
        )
    }

    fn open_pairing(&self) {
        server_link::network::open_pairing(&self.context());
    }

    fn revoke_device(&self, id: &str) {
        let cx = self.context();
        // The iPhone it belongs to is let in nowhere new either.
        crate::companion::grant::revoked(&cx, id);
        server_link::network::revoke(&cx, id);
    }

    fn allow_device(&self, id: &str) {
        crate::companion::grant::allow(&self.context(), id);
    }

    fn allow_network(&self, allowed: bool) {
        server_link::network::allow(&self.context(), allowed);
    }

    fn allow_local_network(&self, allowed: bool) {
        server_link::network::allow_local(&self.context(), allowed);
    }
}

/// A client of the server as the settings' Server page lists it, with its version.
fn client_name(client: &ClientInfo) -> String {
    let kind = match &client.kind {
        ClientKind::Mac => "Mac",
        ClientKind::Cli => t("Kommandozeile"),
        ClientKind::Bridge => t("ssh-Brücke"),
        ClientKind::Phone => "iPhone",
        ClientKind::Unknown(kind) => kind.kind(),
    };
    format!("{kind} {}", client.version)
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
            settings_sync::SyncStatus::Off => Status::Off,
            settings_sync::SyncStatus::NoICloud => Status::NoICloud,
            settings_sync::SyncStatus::Running => Status::Running,
            settings_sync::SyncStatus::Paused => Status::Paused,
            settings_sync::SyncStatus::Waits(why) => Status::Waits(why),
            settings_sync::SyncStatus::Failed(why) => Status::Failed(why),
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
    fn forget_agent_permits(&self) {
        crate::mcp::forget(&self.context());
    }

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

    fn app_tools_changed(&self) {
        crate::mcp::settings_changed();
        crate::mcp::outside::changed(&self.context());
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
        crate::leitstand::defaults()
    }

    fn set_order_defaults(&self, defaults: &UserDefaults) {
        crate::leitstand::set_defaults(defaults);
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
