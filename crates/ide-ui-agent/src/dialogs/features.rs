//! `/experimental`: the agent's features that can be switched, with how far along each is; a feature the agent does
//! not let switch here shows greyed with the reason.

use objc2::rc::Retained;
use objc2_app_kit::NSView;
use splat_i18n::{t, tf};

use super::backend::Backend;
use super::model::Features;
use super::{Open, answer, rows};
use crate::tab::AgentTab;
use crate::ui;
use ide_core::explain::Explained;

pub(super) fn fill(tab: &AgentTab, open: &Open, backend: &dyn Backend) {
    if !super::needs_session(tab, open, backend) {
        return;
    }
    open.frame.set_rows(&[rows::waiting(tab.mtm)]);
    backend.features(Box::new(answer(
        tab.mtm,
        open,
        |tab, open, result: Result<Features, Explained>| match result {
            Ok(features) => show(tab, open, &features),
            Err(why) => rows::failed(tab, open, &why.0),
        },
    )));
}

fn show(tab: &AgentTab, open: &Open, features: &Features) {
    let mtm = tab.mtm;
    let mut views: Vec<Retained<NSView>> = Vec::new();
    if features.session_only {
        views.push(rows::text(mtm, t("Gilt bis zum Ende dieser Sitzung.")));
    }
    if features.features.is_empty() {
        views.push(rows::text(mtm, t("Keine experimentellen Funktionen.")));
    }
    for feature in &features.features {
        let text = rows::lines(
            mtm,
            rows::BESIDE_ONE,
            &feature.shown,
            true,
            &[&feature.stage, &feature.description],
        );
        let switched = feature.clone();
        let switch = rows::switch(
            mtm,
            open,
            feature.enabled,
            &tf("{} eingeschaltet", &[&feature.shown]),
            feature.blocked,
            move |tab, on| {
                let switched = switched.clone();
                super::change(tab, move |backend, done| backend.set_feature(&switched, on, done));
            },
        );
        views.push(ui::view(&ui::row(mtm, 8.0, &[&text, &ui::spacer(mtm), &switch])));
    }
    open.frame.set_rows(&views);
}
