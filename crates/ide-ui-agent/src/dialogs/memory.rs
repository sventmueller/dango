//! `/memory`: the instruction files the agent reads, opened or made in an editor tab, the folders it keeps memory in,
//! and automatic memory switched on and off.

use std::path::{Path, PathBuf};

use objc2::rc::Retained;
use objc2_app_kit::{NSView, NSWorkspace};
use objc2_foundation::NSURL;
use splat_i18n::{t, tf};

use super::manage::Manage;
use super::model::{AutoMemory, Memory};
use super::{Open, answer, rows};
use crate::tab::AgentTab;
use crate::ui;
use ide_core::explain::Explained;
use ide_ui_common::util::ns;
use ide_ui_common::workspace_host::{Files, Notices, Workspace};

pub(super) fn fill(tab: &AgentTab, open: &Open, backend: &dyn Manage) {
    if !super::needs_session(tab, open, backend) {
        return;
    }
    open.frame.set_waiting();
    backend.auto_memory(Box::new(answer(
        tab.mtm,
        open,
        |tab, open, auto: Result<Option<AutoMemory>, Explained>| {
            let auto = auto.ok().flatten();
            super::manage::of(tab).memory(Box::new(answer(
                tab.mtm,
                open,
                move |tab, open, result: Result<Memory, Explained>| match result {
                    Ok(memory) => show(tab, open, &memory, auto.as_ref()),
                    Err(why) => rows::failed(tab, open, &why.0),
                },
            )));
        },
    )));
}

fn show(tab: &AgentTab, open: &Open, memory: &Memory, auto: Option<&AutoMemory>) {
    let mtm = tab.mtm;
    let mut views: Vec<Retained<NSView>> = vec![rows::section(mtm, t("Anweisungen"))];
    for file in &memory.files {
        let text = rows::entry(mtm, rows::BESIDE_ONE, &file.label, false, &[&file.place]);
        let path = file.path.clone();
        let exists = file.exists;
        let button = rows::button(mtm, open, if exists { t("Öffnen") } else { t("Anlegen") }, move |tab| {
            open_or_make(tab, &path, exists);
        });
        views.push(rows::beside(mtm, &[&text, &ui::spacer(mtm), &button]));
    }
    if let Some(auto) = auto {
        views.extend(auto_rows(tab, open, auto));
    } else if let Some((on, toggleable)) = memory.automatic {
        views.push(rows::section(mtm, t("Automatisches Gedächtnis")));
        let blocked = (!toggleable).then(|| t("Das lässt sich hier nicht umschalten."));
        let switch = rows::switch(mtm, open, on, t("Automatisches Gedächtnis"), blocked, |tab, on| {
            super::change(tab, move |backend, done| backend.set_auto_memory(on, done));
        });
        let said = rows::text(mtm, t("Der Agent merkt sich selbst, was er über das Projekt lernt."));
        views.push(ui::row(mtm, 8.0, &[&said, &ui::spacer(mtm), &switch]).into_super());
    }
    for (label, folder) in &memory.folders {
        let folder = folder.clone();
        let button = rows::button(mtm, open, label, move |_| {
            NSWorkspace::sharedWorkspace().openURL(&NSURL::fileURLWithPath(&ns(&folder.to_string_lossy())));
        });
        views.push(ui::row(mtm, 0.0, &[&button, &ui::spacer(mtm)]).into_super());
    }
    open.frame.set_rows(&views);
}

/// Automatic memory as the agent keeps it itself: its switch, where it stands, and forgetting what it holds.
fn auto_rows(tab: &AgentTab, open: &Open, auto: &AutoMemory) -> Vec<Retained<NSView>> {
    let mtm = tab.mtm;
    let mut views = vec![rows::section(mtm, t("Automatisches Gedächtnis"))];
    let switch = rows::switch(
        mtm,
        open,
        auto.on,
        t("Automatisches Gedächtnis"),
        auto.blocked,
        |tab, on| {
            super::change(tab, move |backend, done| backend.set_auto_memory(on, done));
        },
    );
    let said = rows::text(mtm, t("Der Agent merkt sich selbst, was er über das Projekt lernt."));
    views.push(ui::row(mtm, 8.0, &[&said, &ui::spacer(mtm), &switch]).into_super());
    if let Some(status) = &auto.status {
        views.push(rows::text(mtm, status));
    }
    let reset = rows::button(mtm, open, t("Zurücksetzen"), |tab| {
        let question = t("Alles vergessen, was der Agent sich gemerkt hat?");
        crate::confirm::confirm(tab, question, t("Zurücksetzen"), |tab| {
            super::change(tab, |backend, done| backend.memory_reset(done));
        });
    });
    rows::block(&reset, auto.reset);
    views.push(ui::row(mtm, 0.0, &[&reset, &ui::spacer(mtm)]).into_super());
    views
}

/// Opens `path` in an editor tab of the tab's window, making it empty first when it does not exist yet.
fn open_or_make(tab: &AgentTab, path: &Path, exists: bool) {
    let Some(controller) = tab.controller() else { return };
    let path: PathBuf = path.to_path_buf();
    if exists {
        Files::open_file(&controller, &path);
        tab.overlays.close(tab);
        return;
    }
    make(tab, &controller, path);
    tab.overlays.close(tab);
}

/// Makes the empty file `path` and opens it: in a remote workspace on its server, as the copy here is read-only.
fn make(tab: &AgentTab, controller: &Workspace, path: PathBuf) {
    let host = crate::host::host();
    if host.runs_there(tab.cwd()).is_some() {
        let (theirs, wanted) = (*controller, path.clone());
        let done = Box::new(move |made| show_made(&theirs, &wanted, made));
        return host.make_there(tab.cwd(), &path, done);
    }
    let (theirs, wanted) = (*controller, path.clone());
    let queued = ide_core::lane::DISK.ask(
        move || {
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder)?;
            }
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .map(drop)
        },
        move |made| {
            let made = made.unwrap_or_else(|| Err(std::io::ErrorKind::Interrupted.into()));
            ide_ui_common::util::main_soon(move || show_made(&theirs, &wanted, made));
        },
    );
    if queued.is_err() {
        ide_core::diag::report("making a file of instructions", "the disk lane took no work");
        objc2_app_kit::NSBeep();
    }
}

/// Opens the file `path` in `controller` once it was `made`, or says why it was not.
fn show_made(controller: &Workspace, path: &Path, made: std::io::Result<()>) {
    match made {
        Ok(()) => Files::open_file(controller, path),
        Err(error) => {
            let why = ide_core::explain::Explain::explain(&error);
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            controller.show_notice(&tf("„{}“ ließ sich nicht anlegen: {}", &[&name, &why]));
        }
    }
}
