//! `/skills`: the skills the agent offers, with where each comes from and what its listing costs, switched on and off.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use splat_i18n::{t, tf};

use super::listing::Item;
use super::manage::Manage;
use super::model::{Blocked, Skill};
use super::{Open, answer, rows};
use crate::tab::AgentTab;
use crate::ui;
use ide_core::explain::Explained;

pub(super) fn fill(tab: &AgentTab, open: &Open, backend: &dyn Manage) {
    if !super::needs_session(tab, open, backend) {
        return;
    }
    open.frame.set_waiting();
    let blocked = backend.skills_blocked();
    backend.skills(Box::new(answer(
        tab.mtm,
        open,
        move |tab, open, result: Result<Vec<Skill>, Explained>| match result {
            Ok(skills) => show(tab, open, skills, blocked),
            Err(why) => rows::failed(tab, open, &why.0),
        },
    )));
}

fn show(tab: &AgentTab, open: &Open, skills: Vec<Skill>, blocked: Blocked) {
    let mtm = tab.mtm;
    if skills.is_empty() {
        return open.frame.set_rows(&[rows::text(mtm, t("Keine Skills."))]);
    }
    let me = open.tab.clone();
    let items = skills
        .into_iter()
        .map(|skill| {
            let me = me.clone();
            let texts = [skill.shown.clone(), skill.source.clone(), skill.description.clone()];
            Item::new(&texts.each_ref().map(String::as_str), move || {
                match me.upgrade().and_then(|tab| tab.overlays.current()) {
                    Some(open) => row(mtm, &open, &skill, blocked),
                    None => rows::text(mtm, &skill.shown),
                }
            })
        })
        .collect();
    open.frame.set_items(items);
}

fn row(mtm: MainThreadMarker, open: &Open, skill: &Skill, blocked: Blocked) -> Retained<NSView> {
    let mut detail = skill.source.clone();
    if let Some(tokens) = skill.tokens {
        detail = format!("{detail} · {}", tf("etwa {} Tokens", &[&tokens.to_string()]));
    }
    let text = rows::entry(
        mtm,
        rows::BESIDE_ONE,
        &skill.shown,
        true,
        &[&detail, &skill.description],
    );
    let switched = skill.clone();
    let switch = rows::switch(
        mtm,
        open,
        skill.enabled,
        &tf("{} eingeschaltet", &[&skill.shown]),
        blocked,
        move |tab, on| {
            let switched = switched.clone();
            super::change(tab, move |backend, done| backend.set_skill(&switched, on, done));
        },
    );
    rows::beside(mtm, &[&text, &ui::spacer(mtm), &switch])
}
