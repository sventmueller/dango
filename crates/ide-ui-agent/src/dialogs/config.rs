//! `/config` and `/output-style`: the agent's settings in effect with where each comes from, the output style to
//! choose, and the settings files to open in an editor. Only what the agent's writer takes can be changed
//! here; the rest is read-only and opens in its file.

use std::path::PathBuf;

use objc2::rc::Retained;
use objc2_app_kit::NSView;
use splat_i18n::t;

use super::manage::Manage;
use super::model::{Settings, StyleSection};
use super::{Open, answer, rows};
use crate::tab::AgentTab;
use crate::ui;
use ide_core::explain::Explained;

pub(super) fn fill(tab: &AgentTab, open: &Open, backend: &dyn Manage) {
    if !super::needs_session(tab, open, backend) {
        return;
    }
    open.frame.set_waiting();
    backend.settings(Box::new(answer(
        tab.mtm,
        open,
        |tab, open, result: Result<Settings, Explained>| match result {
            Ok(settings) => show(tab, open, &settings),
            Err(why) => rows::failed(tab, open, &why.0),
        },
    )));
}

fn show(tab: &AgentTab, open: &Open, settings: &Settings) {
    let mtm = tab.mtm;
    open.clear_fields();
    let mut views: Vec<Retained<NSView>> = Vec::new();
    if let Some(section) = settings.style_section() {
        views.extend(style_rows(tab, open, section));
    }
    views.push(rows::section(mtm, t("Einstellungen")));
    for setting in &settings.settings {
        if setting.choices.is_empty() {
            let column = rows::lines(mtm, rows::VALUE_WIDTH, &setting.value, false, &[&setting.source]);
            views.push(rows::labelled(mtm, &setting.label, &column));
        } else {
            views.push(choice_row(tab, open, setting));
        }
    }
    if !settings.files.is_empty() {
        views.push(rows::section(mtm, t("Einstellungsdateien")));
    }
    for ((label, path), gone) in settings.files.iter().zip(gone(settings)) {
        let opened = path.clone();
        let button = rows::button(mtm, open, t("Datei öffnen"), move |tab| {
            if let Some(controller) = tab.controller() {
                ide_ui_common::workspace_host::Files::open_file(&controller, &opened);
            }
            tab.overlays.close(tab);
        });
        rows::block(&button, gone.then(|| t("Die Datei gibt es noch nicht.")));
        views.push(rows::labelled(
            mtm,
            label,
            &ui::row(mtm, 0.0, &[&button, &ui::spacer(mtm)]).into_super(),
        ));
    }
    open.frame.set_rows(&views);
}

/// Which of the settings' files are not there yet; a disk that takes too long to say counts as having them.
fn gone(settings: &Settings) -> Vec<bool> {
    let files: Vec<PathBuf> = settings.files.iter().map(|(_, path)| path.clone()).collect();
    let all_there = vec![false; files.len()];
    ide_ui_common::disk::asked_within(&ide_core::lane::READS, move || {
        files.iter().map(|path| !path.exists()).collect()
    })
    .unwrap_or(all_there)
}

/// The output style's head, its choice and Apply, greyed with the reason when the agent offers none to choose.
fn style_rows(tab: &AgentTab, open: &Open, section: StyleSection) -> Vec<Retained<NSView>> {
    let mtm = tab.mtm;
    let mut views = vec![rows::section(mtm, t("Ausgabestil"))];
    if let Some(why) = section.blocked {
        views.push(rows::text(mtm, why));
    }
    let items: Vec<(&str, super::model::Blocked)> = section.styles.iter().map(|s| (s.as_str(), None)).collect();
    let choice = rows::choice(mtm, open, "style", t("Ausgabestil"), &items);
    let object: &objc2::runtime::AnyObject = &choice;
    if let Some(popup) = object.downcast_ref::<objc2_app_kit::NSPopUpButton>() {
        if let Some(index) = section.current {
            popup.selectItemAtIndex(isize::try_from(index).unwrap_or(0));
        }
        rows::block(popup, section.blocked);
    }
    let styles = section.styles;
    let apply = rows::button(mtm, open, t("Übernehmen"), move |tab| {
        let Some(open) = tab.overlays.current() else {
            return;
        };
        let Some(style) = open.chosen("style").and_then(|i| styles.get(i).cloned()) else {
            return;
        };
        super::change(tab, move |backend, done| backend.set_style(&style, done));
    });
    rows::enable_on_change(open, &choice, &apply);
    rows::block(&apply, section.blocked);
    views.push(ui::row(mtm, 8.0, &[&choice, &ui::spacer(mtm), &apply]).into_super());
    views
}

/// A setting the agent lets the user change: its choices and Apply.
fn choice_row(tab: &AgentTab, open: &Open, setting: &super::model::Setting) -> Retained<NSView> {
    let mtm = tab.mtm;
    let items: Vec<(&str, super::model::Blocked)> =
        setting.choices.iter().map(|(_, name)| (name.as_str(), None)).collect();
    let choice = rows::choice(mtm, open, "setting", &setting.label, &items);
    let object: &objc2::runtime::AnyObject = &choice;
    let popup = object
        .downcast_ref::<objc2_app_kit::NSPopUpButton>()
        .map(objc2::Message::retain);
    if let (Some(popup), Some(index)) = (
        &popup,
        setting.choices.iter().position(|(id, _)| *id == setting.current),
    ) {
        popup.selectItemAtIndex(isize::try_from(index).unwrap_or(0));
    }
    let (key, choices) = (setting.key.clone(), setting.choices.clone());
    let apply = rows::button(mtm, open, t("Übernehmen"), move |tab| {
        let chosen = popup
            .as_ref()
            .and_then(|p| usize::try_from(p.indexOfSelectedItem()).ok());
        let Some((value, _)) = chosen.and_then(|i| choices.get(i)).cloned() else {
            return;
        };
        let key = key.clone();
        super::change(tab, move |backend, done| backend.set_setting(&key, &value, done));
    });
    rows::enable_on_change(open, &choice, &apply);
    rows::labelled(
        mtm,
        &setting.label,
        &ui::row(mtm, 8.0, &[&choice, &ui::spacer(mtm), &apply]).into_super(),
    )
}
