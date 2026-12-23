//! The offer to install vscode-js-debug when a JavaScript or TypeScript session finds none.

use ide_dap::Adapters;
use ide_process::Supervisor;
use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::util::main_soon;
use objc2::MainThreadOnly;
use splat_i18n::{t, tf};

use crate::host::with_panel;
use crate::panel::DebugPanel;
use crate::start::ENVIRONMENT_WAIT;

/// Asks whether to install vscode-js-debug, which the app installs in its pinned version on request (E93), and
/// with it Node.js when the login shell has no compatible `node` (E375).
pub(super) fn offer_js_debug(debug: &DebugPanel, node: bool) {
    let Some(window) = debug.controller().and_then(|c| c.window()) else {
        return;
    };
    let panel = debug.id();
    Alert::new(debug.mtm(), t("vscode-js-debug installieren?"))
        .informative(informative(node))
        .button(t("Installieren"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
        .sheet(&window, move |response| {
            if first(response) {
                let installing = ide_ui_common::util::spawn("debug-install", move || {
                    let env = ide_ui_common::workspace_host::environment(ENVIRONMENT_WAIT);
                    let adapters = Adapters::new(Supervisor::global(), env);
                    let words = install(&adapters, &ide_net::Http::new("debug adapter installer"), node);
                    main_soon(move || with_panel(panel, |p| p.tell(&words)));
                });
                if let Err(why) = installing {
                    with_panel(panel, |p| p.tell(&why.0));
                }
            }
        });
}

/// What the offer says it downloads: vscode-js-debug, and Node.js with it where `node`.
fn informative(node: bool) -> &'static str {
    if node {
        t(
            "Zum Debuggen von JavaScript und TypeScript lädt die App vscode-js-debug und Node.js in fester Version mit Prüfsumme in ihren eigenen Ordner.",
        )
    } else {
        t(
            "Zum Debuggen von JavaScript und TypeScript lädt die App vscode-js-debug in fester Version mit Prüfsumme in ihren eigenen Ordner.",
        )
    }
}

/// Installs vscode-js-debug for `adapters` over `net`, Node.js first where `node`; what to tell the user. Blocks for
/// the downloads.
fn install(adapters: &Adapters, net: &dyn ide_net::Net, node: bool) -> String {
    let cancel = ide_lsp::Cancel::new();
    let node = if node {
        adapters.install_node(net, &cancel, &mut |_| {}).map(|_| ())
    } else {
        Ok(())
    };
    let done = node.and_then(|()| adapters.install(ide_dap::Install::JsDebug, net, &cancel, &mut |_| {}));
    match done {
        Ok(_) => t("vscode-js-debug ist installiert. Starte das Debuggen noch einmal.").to_string(),
        Err(error) => tf(
            "vscode-js-debug ließ sich nicht installieren: {}",
            &[&ide_core::explain::Explain::explain(&error)],
        ),
    }
}

#[cfg(test)]
mod tests;
