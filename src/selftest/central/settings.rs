//! The end of the `central` scenario: the page of the settings chooses what the central workspace sees and switches it
//! off, which takes its row and its windows away, and on again.

use ide_ui_central::probe as page;
use ide_ui_settings::probe::{CENTRAL_TAB, page_view, select_page, window as settings_window};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use splat_i18n::{t, tf};

use super::super::helpers::{on_screen, wait_until};
use super::super::{check, finish, snapshot};
use super::{NIGHTLY, Projects, SCENARIO, Window, count, says, texts};
use crate::window::app;

pub(super) fn shown() -> Option<Retained<NSView>> {
    page_view(CENTRAL_TAB)
}

fn is_on() -> Option<bool> {
    page::settings(&*shown()?).map(|settings| settings.on)
}

pub(super) fn picture(name: &str) {
    if let Some(window) = settings_window() {
        snapshot(&window, name);
    }
}

pub(super) fn run(of: Projects, c: Window) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    ide_ui_settings::show_central(app().settings(), mtm);
    select_page(CENTRAL_TAB);
    wait_until(
        || is_on().is_some(),
        move |_| {
            let names: Vec<String> = shown()
                .and_then(|view| page::settings(&view))
                .map(|settings| settings.choices.into_iter().map(|choice| choice.name).collect())
                .unwrap_or_default();
            check(
                "the page lists the projects and the switch is on",
                is_on() == Some(true) && names.iter().any(|name| name == "central-b"),
                format!("{names:?}"),
            );
            subscriptions(of, c);
        },
    );
}

/// Every coding agent can sign in to a subscription for the central workspace, once the server said so.
fn subscriptions(of: Projects, c: Window) {
    let offers = |agent: &str| {
        let label = tf("{}: {}", &[agent, t("Anmelden …")]);
        shown().is_some_and(|view| page::button(&view, &label).is_some())
    };
    let missing = move || {
        let mut agents = vec!["Claude", "Codex", "OpenCode"];
        agents.retain(|agent| !offers(agent));
        agents
    };
    wait_until(
        move || missing().is_empty(),
        move |all| {
            check(
                "all agents can sign in to a subscription",
                all,
                format!("{:?}", missing()),
            );
            picture("central-settings");
            quiet(of, c);
        },
    );
}

/// The quiet hours, which the server keeps and the app's own notices follow.
fn quiet(of: Projects, c: Window) {
    let pressed = shown().is_some_and(|view| page::turn_quiet(&view, true));
    let kept = || {
        shown()
            .and_then(|view| page::settings(&view))
            .and_then(|settings| settings.quiet)
    };
    wait_until(
        move || kept().is_some() && app().central().quiet.get() == kept(),
        move |on| {
            check(
                "the quiet hours are kept, and the app knows them",
                pressed && on && kept().is_some_and(|hours| hours.is_valid()),
                format!("{:?}", kept()),
            );
            if let Some(view) = shown() {
                page::show_quiet(&view);
            }
            picture("central-settings-quiet");
            if let Some(view) = shown() {
                page::turn_quiet(&view, false);
            }
            wait_until(
                move || kept().is_none() && app().central().quiet.get().is_none(),
                move |off| {
                    check("they can be switched off again", off, "");
                    exception(of, c);
                },
            );
        },
    );
}

fn exception(of: Projects, c: Window) {
    let took = shown().is_some_and(|view| page::let_see(&view, "central-b", false));
    let probe = of.a.clone();
    wait_until(
        move || !says(&probe, NIGHTLY),
        move |gone| {
            check(
                "nothing of a project that is off shows",
                took && gone,
                format!("{:?}", texts(&of.a)),
            );
            picture("central-settings-exception");
            switch_off(of, c);
        },
    );
}

fn turn(on: bool) {
    if let Some(view) = shown() {
        page::turn(&view, on);
    }
}

fn switch_off(of: Projects, c: Window) {
    turn(false);
    let probes = [of.a.clone(), c.clone()];
    wait_until(
        move || probes.iter().all(|window| on_screen(window) && count(window).is_none()),
        move |gone| {
            let left = [&of.a, &c].into_iter();
            let left = left
                .filter(|window| crate::probe::central_window(window).is_some())
                .count();
            check(
                "switching it off takes its row and its windows away, and a project shows in their place",
                gone && left == 0,
                format!("{left} left"),
            );
            picture("central-settings-off");
            turn(true);
            let probe = of.a.clone();
            wait_until(
                move || count(&probe).is_some(),
                |back| {
                    check("switching it on brings the row back", back, "");
                    finish(SCENARIO);
                },
            );
        },
    );
}
