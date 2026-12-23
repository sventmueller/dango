//! `/hooks`: the agent's hooks by event, with what each runs and where it lives, added, changed and removed through
//! the agent's own writer. Hooks of plugins and of the organisation are shown but stay as they are.

use objc2::rc::Retained;
use objc2_app_kit::NSView;
use splat_i18n::{t, tf};

use super::manage::Manage;
use super::model::{Blocked, Hook, HookDraft, HookEvent, Hooks, Scope};
use super::{Open, answer, rows};
use crate::tab::AgentTab;
use crate::ui;
use ide_core::explain::Explained;

pub(super) fn fill(tab: &AgentTab, open: &Open, backend: &dyn Manage) {
    if !super::needs_session(tab, open, backend) {
        return;
    }
    open.frame.set_waiting();
    let blocked = backend.hooks_blocked();
    backend.hooks(Box::new(answer(
        tab.mtm,
        open,
        move |tab, open, result: Result<Hooks, Explained>| match result {
            Ok(hooks) => show(tab, open, &hooks, blocked),
            Err(why) if blocked.is_some_and(|known| known == why.0) => rows::refused(open, tab.mtm, &why.0),
            Err(why) => rows::failed(tab, open, &why.0),
        },
    )));
}

fn show(tab: &AgentTab, open: &Open, hooks: &Hooks, blocked: Blocked) {
    let mtm = tab.mtm;
    open.clear_fields();
    open.frame.set_notice(blocked);
    let mut views: Vec<Retained<NSView>> = Vec::new();
    for note in &hooks.notes {
        views.push(rows::text(mtm, note));
    }
    if hooks.hooks.is_empty() {
        views.push(rows::text(mtm, t("Keine Hooks eingerichtet.")));
    }
    let mut last_event = "";
    for hook in &hooks.hooks {
        if hook.event != last_event {
            views.push(rows::heading(mtm, &hook.event));
            last_event = &hook.event;
        }
        views.push(hook_row(tab, open, hook, &hooks.events, blocked));
    }
    open.frame.set_rows(&views);
    let events = hooks.events.clone();
    let add = rows::button(mtm, open, t("Hinzufügen …"), move |tab| {
        if let Some(open) = tab.overlays.current() {
            show_form(tab, &open, &events, None);
        }
    });
    rows::block(&add, blocked);
    open.frame.set_buttons(&[ui::view(&add)]);
}

fn hook_row(tab: &AgentTab, open: &Open, hook: &Hook, events: &[HookEvent], blocked: Blocked) -> Retained<NSView> {
    let mtm = tab.mtm;
    let kind = if hook.kind == "command" {
        t("Befehl")
    } else {
        &hook.kind
    };
    let head = if hook.matcher.is_empty() {
        kind.to_string()
    } else {
        format!("{} · {kind}", hook.matcher)
    };
    let text = rows::entry(mtm, rows::BESIDE_TWO, &head, true, &[&hook.text, &hook.place]);
    let fixed: Blocked = hook
        .definition
        .is_none()
        .then(|| t("Dieser Hook lässt sich hier nicht ändern."))
        .or(blocked);
    let (edited, catalog) = (hook.clone(), events.to_vec());
    let edit = rows::button(mtm, open, t("Bearbeiten …"), move |tab| {
        if let Some(open) = tab.overlays.current() {
            show_form(tab, &open, &catalog, Some(&edited));
        }
    });
    rows::block(&edit, fixed);
    let removed = hook.clone();
    let remove = rows::button(mtm, open, t("Entfernen"), move |tab| {
        let (question, removed) = (tf("Hook „{}“ entfernen?", &[&removed.text]), removed.clone());
        crate::confirm::confirm(tab, &question, t("Entfernen"), move |tab| {
            super::change(tab, move |backend, done| backend.hook_remove(&removed, done));
        });
    });
    rows::block(&remove, fixed);
    rows::beside(mtm, &[&text, &ui::spacer(mtm), &edit, &remove])
}

/// The form for a new hook, or for changing `old`.
fn show_form(tab: &AgentTab, open: &Open, events: &[HookEvent], old: Option<&Hook>) {
    let mtm = tab.mtm;
    open.clear_fields();
    open.frame
        .set_notice(Some(t("Ein Hook führt den Befehl mit den Rechten des Agenten aus.")));
    let names: Vec<(&str, Blocked)> = events.iter().map(|e| (e.name.as_str(), None)).collect();
    let scopes: Vec<(&str, Blocked)> = Scope::ALL
        .iter()
        .map(|s| (super::permissions::scope_name(*s), None))
        .collect();
    let event = rows::choice(mtm, open, "event", t("Ereignis"), &names);
    if let Some(index) = old.and_then(|old| events.iter().position(|e| e.name == old.event)) {
        rows::select(&event, index);
    }
    let seconds = old
        .and_then(|old| old.definition.as_ref()?["timeout"].as_u64())
        .map(|seconds| seconds.to_string())
        .unwrap_or_default();
    let (matched, runs) = old.map_or(("", ""), |old| (&old.matcher, &old.text));
    let matcher = rows::field_with(mtm, open, "matcher", "Bash", matched);
    let command = rows::field_with(mtm, open, "command", "echo check", runs);
    let timeout = rows::field_with(mtm, open, "timeout", "60", &seconds);
    let matcher = rows::labelled(mtm, t("Auswahl"), &matcher);
    let mut views = vec![
        rows::labelled(mtm, t("Ereignis"), &event),
        matcher.clone(),
        rows::labelled(mtm, t("Befehl"), &command),
        rows::labelled(mtm, t("Zeitlimit (s)"), &timeout),
    ];
    if old.is_none() {
        views.push(rows::labelled(
            mtm,
            t("Gilt für"),
            &rows::choice(mtm, open, "scope", t("Gilt für"), &scopes),
        ));
    }
    open.frame.set_form(&views);
    let matching = events
        .iter()
        .map(|e| if e.matcher { vec![matcher.clone()] } else { Vec::new() })
        .collect();
    rows::show_chosen(open, &event, matching);
    let catalog = events.to_vec();
    let old = old.cloned();
    let save = rows::button(
        mtm,
        open,
        if old.is_some() { t("Sichern") } else { t("Hinzufügen") },
        move |tab| {
            let Some(open) = tab.overlays.current() else {
                return;
            };
            let Some(draft) = draft(&open, &catalog) else {
                open.frame.set_problem(t("Der Hook braucht einen Befehl."));
                return;
            };
            match old.clone() {
                Some(old) => super::change(tab, move |backend, done| backend.hook_replace(&old, draft, done)),
                None => super::change(tab, move |backend, done| backend.hook_add(draft, done)),
            }
        },
    );
    rows::confirms(&save);
    open.focus("command");
    let cancel = rows::button(mtm, open, t("Abbrechen"), |tab| tab.overlays.refill(tab));
    open.frame.set_buttons(&[ui::view(&cancel), ui::view(&save)]);
}

/// The form's hook; none without a command.
fn draft(open: &Open, events: &[HookEvent]) -> Option<HookDraft> {
    let command = open.text("command");
    if command.is_empty() {
        return None;
    }
    let event = events.get(open.chosen("event").unwrap_or(0))?;
    Some(HookDraft {
        event: event.name.clone(),
        matcher: if event.matcher {
            open.text("matcher")
        } else {
            String::new()
        },
        command,
        timeout: open.text("timeout").parse().ok(),
        scope: Scope::ALL[open.chosen("scope").unwrap_or(0).min(2)],
    })
}
