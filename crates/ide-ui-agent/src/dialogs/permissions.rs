//! `/permissions`: the agent's permission rules grouped as Allow, Ask and Deny, with where each lives, the folders it
//! may work in besides its own, and adding and removing rules through the agent's own writer.

use objc2::rc::Retained;
use objc2_app_kit::NSView;
use splat_i18n::{t, tf};

use super::manage::Manage;
use super::model::{Behavior, Blocked, PermissionCaps, PermissionRule, Permissions, Scope};
use super::{Open, answer, rows};
use crate::tab::AgentTab;
use crate::ui;
use ide_core::explain::Explained;

pub(super) fn fill(tab: &AgentTab, open: &Open, backend: &dyn Manage) {
    if !super::needs_session(tab, open, backend) {
        return;
    }
    open.frame.set_waiting();
    let caps = backend.permission_caps();
    backend.permissions(Box::new(answer(
        tab.mtm,
        open,
        move |tab, open, result: Result<Permissions, Explained>| match result {
            Ok(permissions) => show(tab, open, &permissions, &caps),
            Err(why) => rows::failed(tab, open, &why.0),
        },
    )));
}

fn heading(behavior: Behavior) -> &'static str {
    match behavior {
        Behavior::Allow => t("Erlauben"),
        Behavior::Ask => t("Fragen"),
        Behavior::Deny => t("Verbieten"),
    }
}

pub(super) fn scope_name(scope: Scope) -> &'static str {
    match scope {
        Scope::Local => t("Nur dieses Projekt, nur für mich"),
        Scope::Project => t("Projekt"),
        Scope::User => t("Alle meine Projekte"),
    }
}

fn show(tab: &AgentTab, open: &Open, permissions: &Permissions, caps: &PermissionCaps) {
    let mtm = tab.mtm;
    open.clear_fields();
    let mut views: Vec<Retained<NSView>> = Vec::new();
    for behavior in Behavior::ALL {
        views.push(rows::section(mtm, heading(behavior)));
        let rules: Vec<_> = permissions.rules.iter().filter(|r| r.behavior == behavior).collect();
        if rules.is_empty() {
            views.push(rows::text(mtm, t("Keine Regeln.")));
        }
        for rule in rules {
            views.push(rule_row(tab, open, rule, caps));
        }
    }
    if !permissions.folders.is_empty() {
        views.push(rows::section(mtm, t("Weitere Ordner")));
        for folder in &permissions.folders {
            views.push(rows::pair(mtm, None, folder));
        }
    }
    open.frame.set_rows(&views);
    open.frame.offer_search(permissions.rules.len());
    let caps_for_form = caps.clone();
    let add = rows::button(mtm, open, t("Hinzufügen …"), move |tab| {
        if let Some(open) = tab.overlays.current() {
            show_form(tab, &open, &caps_for_form);
        }
    });
    rows::block(&add, caps.add);
    open.frame.set_buttons(&[ui::view(&add)]);
    let fixed = tf(
        "{} Regeln. Regeln aus der Sitzung oder von der Organisation lassen sich hier nicht ändern.",
        &[&permissions.rules.len().to_string()],
    );
    open.frame.set_notice(Some(caps.add.unwrap_or(&fixed)));
}

fn rule_row(tab: &AgentTab, open: &Open, rule: &PermissionRule, caps: &PermissionCaps) -> Retained<NSView> {
    let mtm = tab.mtm;
    // The place comes first, as a long command's wording is cut at its end.
    let detail = rule
        .wording
        .as_ref()
        .map_or_else(|| rule.place.clone(), |w| format!("{} · {w}", rule.place));
    let text = rows::entry(mtm, rows::BESIDE_ONE, &rule.rule, false, &[&detail]);
    let removed = rule.clone();
    let remove = rows::button(mtm, open, t("Entfernen"), move |tab| {
        let question = tf(
            "Regel „{}“ entfernen?",
            &[&crate::format::first_line(&removed.rule, 200)],
        );
        let removed = removed.clone();
        crate::confirm::confirm(tab, &question, t("Entfernen"), move |tab| {
            super::change(tab, move |backend, done| backend.rule_remove(&removed, done));
        });
    });
    let blocked: Blocked = if rule.editable {
        caps.remove
    } else {
        Some(t("Diese Regel lässt sich hier nicht ändern."))
    };
    rows::block(&remove, blocked);
    rows::beside(mtm, &[&text, &ui::spacer(mtm), &remove])
}

fn show_form(tab: &AgentTab, open: &Open, caps: &PermissionCaps) {
    let mtm = tab.mtm;
    open.clear_fields();
    open.frame.set_notice(None);
    let behaviors: Vec<(&str, Blocked)> = Behavior::ALL.iter().map(|b| (heading(*b), None)).collect();
    let refused = |scope| (!caps.scopes.contains(&scope)).then(|| t("Dieser Agent kann das hier nicht."));
    let scopes: Vec<(&str, Blocked)> = Scope::ALL.iter().map(|s| (scope_name(*s), refused(*s))).collect();
    let rule = rows::field(mtm, open, "rule", "Bash(git push *)");
    let behavior = rows::choice(mtm, open, "behavior", t("Wirkung"), &behaviors);
    let scope = rows::choice(mtm, open, "scope", t("Gilt für"), &scopes);
    open.frame.set_form(&[
        rows::section(mtm, t("Regel hinzufügen")),
        rows::labelled(mtm, t("Regel"), &rule),
        rows::labelled(mtm, t("Wirkung"), &behavior),
        rows::labelled(mtm, t("Gilt für"), &scope),
    ]);
    open.focus("rule");
    let cancel = rows::button(mtm, open, t("Abbrechen"), |tab| tab.overlays.refill(tab));
    let add = rows::button(mtm, open, t("Hinzufügen"), |tab| {
        let Some(open) = tab.overlays.current() else {
            return;
        };
        let rule = open.text("rule");
        if rule.is_empty() {
            open.frame.set_problem(t("Die Regel ist leer."));
            return;
        }
        let behavior = Behavior::ALL[open.chosen("behavior").unwrap_or(0).min(2)];
        let scope = Scope::ALL[open.chosen("scope").unwrap_or(0).min(2)];
        super::change(tab, move |backend, done| backend.rule_add(&rule, behavior, scope, done));
    });
    rows::confirms(&add);
    open.frame.set_buttons(&[ui::view(&cancel), ui::view(&add)]);
}
