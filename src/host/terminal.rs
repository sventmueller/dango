//! What the terminal views of `ide-ui-terminal` ask of Dango.

use std::rc::Rc;

/// The terminal views' host (E99, E199): it holds the way back to the app context, so the views look nothing up
/// (E143).
pub(crate) struct TerminalHost(crate::leitstand::Back);

impl TerminalHost {
    /// Installs the terminal views' host once the app context exists, before any window opens.
    pub(crate) fn install(back: crate::leitstand::Back) {
        ide_ui_terminal::install(Box::leak(Box::new(TerminalHost(back))));
    }
}

impl ide_ui_terminal::StateHost for TerminalHost {
    fn state(&self) -> Rc<ide_ui_terminal::State> {
        self.try_state().unwrap_or_default()
    }

    fn try_state(&self) -> Option<Rc<ide_ui_terminal::State>> {
        self.0.with(|cx| cx.terminals().views().clone())
    }
}

impl ide_ui_terminal::SettingsHost for TerminalHost {
    fn config(&self) -> Rc<ide_terminal_config::Config> {
        self.0.with(|cx| cx.terminals().config()).unwrap_or_default()
    }

    fn themes(&self) -> Rc<ide_terminal_config::theme::Themes> {
        self.0.with(|cx| cx.terminals().themes()).unwrap_or_default()
    }

    fn switch_off(&self, path: &[&str]) {
        crate::terminal::switch_off(path);
    }
}

impl ide_ui_terminal::SessionsHost for TerminalHost {
    fn spawner(&self) -> std::sync::Arc<dyn ide_core::Spawner> {
        std::sync::Arc::new(ide_process::Supervisor::global().clone())
    }

    fn relay_view(
        &self,
        view: u64,
        options: &ide_terminal::Options,
        _env: &[(String, String)],
        _known: Option<u64>,
    ) -> Option<ide_ui_terminal::Relay> {
        self.0
            .with(|cx| crate::server_terminal::relay_view(cx, view, options))
            .flatten()
    }

    fn image_budget(&self) -> Option<ide_terminal::graphics::ImageBudget> {
        self.0.with(|cx| cx.terminals().views().image_budget().clone())
    }

    fn defer(&self, key: ide_ui_common::defer::Key, job: Box<dyn FnOnce()>) {
        crate::defer::hand_in(&self.0, key, job);
    }
}

impl ide_ui_terminal::EventsHost for TerminalHost {
    fn opened(&self, window: ide_ui_common::workspace_host::WindowId, what: ide_ui_terminal::Opened) {
        self.0.with(|cx| crate::terminal::opened(cx, window, what));
    }

    fn changed(&self, view: u64, change: ide_ui_terminal::Change) {
        self.0.with(|cx| crate::terminal::changed(cx, view, change));
    }

    fn command_finished(&self, view: u64, finished: ide_ui_terminal::Finished) {
        self.0.with(|cx| crate::terminal::command_finished(cx, view, finished));
    }
}

impl ide_ui_terminal::SuggestHost for TerminalHost {
    fn suggest(&self, view: u64, prefix: &str) -> Option<String> {
        self.0.with(|cx| cx.terminals().suggest(view, prefix)).flatten()
    }

    fn context(&self, view: u64) -> Option<ide_suggest::Context> {
        self.0.with(|cx| cx.terminals().context(view)).flatten()
    }
}

impl ide_ui_terminal::MenuHost for TerminalHost {
    fn context_items(&self, _view: u64) -> Vec<ide_ui_terminal::ContextItem> {
        crate::terminal::context_items()
    }
}

impl ide_ui_terminal::PortsHost for TerminalHost {
    fn port_holder(&self, port: u16, answer: Box<dyn FnOnce(Option<ide_ui_terminal::PortHolder>)>) {
        crate::terminal::port_holder(port, answer);
    }
}
