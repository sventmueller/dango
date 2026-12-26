//! Attaching to a running process: which debugger, and the sheet with the processes to pick from.

use ide_dap::{Adapters, LaunchConfig};
use ide_process::Supervisor;
use ide_ui_common::alert::{Alert, Role, first};
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::{NSAccessibility, NSPopUpButton};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use super::panel::DebugPanel;
use super::start::ENVIRONMENT_WAIT;
use super::there::Place;
use ide_ui_common::ui_size::scaled;
use ide_ui_common::util::{main_soon, ns};

/// Lets the user pick a running process to attach to, in a sheet with a list; `then` gets its number.
pub(crate) fn pick_process(panel: &DebugPanel, then: impl FnOnce(&DebugPanel, u32) + 'static) {
    panel.ivars().picking.wait(then);
    let (handle, server) = (panel.handle(), Place::of(panel).server());
    let listed = ide_ui_common::util::spawn("debug-processes", move || {
        let env = ide_ui_common::workspace_host::environment(ENVIRONMENT_WAIT);
        let found = match server {
            Some(server) => ide_dap::processes_there(&Adapters::new(Supervisor::global(), env), server.as_ref()),
            None => ide_dap::processes(Supervisor::global(), &env),
        };
        main_soon(move || {
            handle.with(|panel| match found {
                Ok(found) => show_processes(panel, found),
                Err(error) => {
                    panel.ivars().picking.take();
                    let why = ide_core::explain::Explain::explain(&error);
                    panel.tell(&tf("Die laufenden Prozesse ließen sich nicht lesen: {}", &[&why]));
                }
            });
        });
    });
    if let Err(why) = listed {
        panel.tell(&why.0);
    }
}

/// Asks for a process and attaches the debugger of the editor's language to it, else lldb-dap.
pub(crate) fn ask_attach(panel: &DebugPanel) {
    let kind = panel
        .controller()
        .and_then(|c| crate::host::host().front_editor(c.id()))
        .and_then(|(_, language)| language)
        .and_then(|l| ide_dap::AdapterKind::for_language(&l))
        .unwrap_or(ide_dap::AdapterKind::Lldb);
    pick_process(panel, move |panel, pid| {
        let config = LaunchConfig::attach(kind, pid, &tf("Prozess {}", &[&pid.to_string()]));
        panel.start_config(config);
    });
}

/// Asks which of `found` to attach to; the panel's waiting pick gets the chosen one.
fn show_processes(panel: &DebugPanel, found: Vec<ide_dap::Process>) {
    let Some(window) = panel.controller().and_then(|c| c.window()) else {
        return;
    };
    let mtm = panel.mtm();
    let list = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(scaled(360.0), scaled(26.0))),
        false,
    );
    list.setAccessibilityLabel(Some(&ns(t("Prozess"))));
    for process in &found {
        list.addItemWithTitle(&ns(&format!("{} ({})", process.name, process.pid)));
    }
    let empty = found.is_empty();
    if empty {
        list.addItemWithTitle(&ns(t("Keine Prozesse gefunden")));
        list.setEnabled(false);
    }
    ide_ui_common::scale::follow(&list);
    let pids: Vec<u32> = found.iter().map(|p| p.pid).collect();
    let handle = panel.handle();
    Alert::new(mtm, t("An Prozess anhängen"))
        .informative(t(
            "Der Debugger hängt sich an das laufende Programm. Es gehört nicht der App: Trennen lässt es weiterlaufen.",
        ))
        .button(t("Anhängen"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
        .accessory(&list)
        .sheet(&window, move |response| {
            let agreed = first(response);
            let chosen = usize::try_from(list.indexOfSelectedItem())
                .ok()
                .and_then(|i| pids.get(i).copied());
            handle.with(|panel| {
                let then = panel.ivars().picking.take();
                if let (true, Some(pid), Some(then)) = (agreed && !empty, chosen, then) {
                    then(panel, pid);
                }
            });
        });
}
