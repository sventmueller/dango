//! Codex's own commands, which the AI tab mirrors as overlays or actions (E203), against the stand-in app-server:
//! `/btw` on a side thread, the plugins, the read-only hooks, permissions without rules, a goal set from the command
//! line, the apps, a feature switched on, the review of a commit, and the actions that go to Codex's methods instead of
//! the model or ask first.

use objc2_app_kit::NSAlertSecondButtonReturn;
use splat_i18n::t;

use super::{Then, WAIT, Walk};
use crate::selftest::{check, helpers};

/// From `/btw` to the actions, then `then`.
pub(super) fn run(walk: Walk, then: Then) {
    walk.open("/btw what changed", ide_codex::test_server::ASIDE_ANSWER, move || {
        let forked = !walk
            .sent(&[r#""method":"thread/fork""#, r#""ephemeral":true"#])
            .is_empty()
            || !walk
                .sent(&[r#""method":"thread/start""#, r#""ephemeral":true"#])
                .is_empty();
        check(
            "Codex answers /btw on a side thread it lets go of afterwards",
            forked && !walk.sent(&[r#""method":"thread/unsubscribe""#]).is_empty(),
            walk.said(),
        );
        walk.dismiss();
        plugins(walk, then);
    });
}

fn plugins(walk: Walk, then: Then) {
    walk.open("/plugins", "GITHUB", move || {
        check(
            "Codex's /plugins lists the marketplace's plugins and installs only for all projects",
            walk.shows("FIGMA") && !walk.sent(&[r#""method":"plugin/list""#]).is_empty(),
            walk.said(),
        );
        walk.dismiss();
        hooks(walk, then);
    });
}

fn hooks(walk: Walk, then: Then) {
    walk.open("/hooks", "./lint.sh", move || {
        check(
            "Codex's /hooks shows its hooks with their trust and warnings, read only",
            walk.shows("say done")
                && walk.shows("unknown key")
                && walk.greyed_for(t("Codex ändert Hooks nur in seinen Dateien.")),
            walk.said(),
        );
        walk.dismiss();
        permissions(walk, then);
    });
}

fn permissions(walk: Walk, then: Then) {
    walk.open("/permissions", t("Keine Regeln."), move || {
        check(
            "Codex's /permissions has no rules and greys adding and removing with the reason",
            walk.greyed_for(t(
                "Codex kennt Rechteprofile statt einzelner Regeln; das Profil steht unter /config.",
            )),
            walk.said(),
        );
        walk.dismiss();
        goal(walk, then);
    });
}

fn goal(walk: Walk, then: Then) {
    walk.open("/goal Ship the release", "Ship the release", move || {
        check(
            "/goal with an objective sets it as the user's goal and shows it",
            !walk
                .sent(&[
                    r#""method":"thread/goal/set""#,
                    "Ship the release",
                    r#""origin":"user""#,
                ])
                .is_empty(),
            walk.said(),
        );
        walk.dismiss();
        apps(walk, then);
    });
}

fn apps(walk: Walk, then: Then) {
    walk.open("/apps", "Slack", move || {
        check(
            "Codex's /apps lists the apps of every page with whether each is connected",
            walk.shows("GitHub")
                && walk.shows("Slack for Codex")
                && walk.shows(t("Verbunden"))
                && walk.sent(&[r#""method":"app/list""#]).len() >= 2,
            walk.said(),
        );
        let paged = walk.shows("Weitere anzeigen (") && !walk.shows("Directory app 2999");
        let found = walk.search("directory APP 2999") && walk.shows("Directory app 2999") && !walk.shows("Slack");
        check(
            "a directory of thousands of apps shows a page at a time, and the search finds the ones beyond it",
            paged && found,
            walk.said(),
        );
        walk.dismiss();
        features(walk, then);
    });
}

fn features(walk: Walk, then: Then) {
    walk.open("/experimental", "unified exec", move || {
        let listed = walk.shows("web search request")
            && walk.shows("Beta")
            && walk.shows(t("Gilt bis zum Ende dieser Sitzung."));
        let on: &'static [&'static str] = &[
            r#""method":"experimentalFeature/enablement/set""#,
            r#""web_search_request":true"#,
        ];
        walk.change(
            (on, "unified exec"),
            || walk.switch("web search request eingeschaltet"),
            move |done| {
                check(
                    "Codex's /experimental lists its features with their stage, and a switch turns one on for the session",
                    listed && done,
                    walk.said(),
                );
                walk.dismiss();
                review(walk, then);
            },
        );
    });
}

/// `/review` asks for what the chosen target needs, starts the review and closes as it runs in the conversation.
fn review(walk: Walk, then: Then) {
    walk.open("/review", t("Review starten"), move || {
        let chose = walk.choose(t("Prüfen"), t("Ein Commit"));
        let lacking = walk.press(t("Review starten")) && walk.shows(t("Der Commit fehlt."));
        let filled = walk.fill(t("SHA des Commits"), "abc1234");
        let started: &'static [&'static str] = &[r#""method":"review/start""#, r#""type":"commit""#, "abc1234"];
        let before = walk.sent(started).len();
        let pressed = walk.press(t("Review starten"));
        let closed = move || {
            crate::selftest::agent::tab_of(walk.key)
                .is_some_and(|tab| ide_ui_agent::probe::tab(&tab).open_overlay_command().is_none())
        };
        helpers::wait_within(
            WAIT,
            move || walk.sent(started).len() > before && closed(),
            move |done| {
                check(
                    "Codex's /review names what a commit's review lacks, then starts it and closes",
                    chose && lacking && filled && pressed && done,
                    format!(
                        "{chose} {lacking} {filled} {pressed} {:?}",
                        walk.sent(&["review/start"])
                    ),
                );
                actions(walk, then);
            },
        );
    });
}

/// `/compact` and `/rename` reach Codex's methods instead of the model.
fn actions(walk: Walk, then: Then) {
    let Some(tab) = crate::selftest::agent::tab_of(walk.key) else {
        return crate::selftest::give_up_saying(walk.name, "the AI tab is open", "/compact");
    };
    ide_ui_agent::probe::tab(&tab).type_and_send("/compact");
    helpers::wait_within(
        WAIT,
        move || !walk.sent(&[r#""method":"thread/compact/start""#]).is_empty(),
        move |compacted| {
            if let Some(tab) = crate::selftest::agent::tab_of(walk.key) {
                ide_ui_agent::probe::tab(&tab).type_and_send("/rename Shipping notes");
            }
            helpers::wait_within(
                WAIT,
                move || {
                    !walk
                        .sent(&[r#""method":"thread/name/set""#, "Shipping notes"])
                        .is_empty()
                },
                move |renamed| {
                    check(
                        "/compact and /rename go to Codex's methods, not to the model",
                        compacted && renamed && walk.sent(&["turn/start", "/compact"]).is_empty(),
                        format!("{compacted} {renamed}"),
                    );
                    asking(walk, then);
                },
            );
        },
    );
}

/// Whether a window's notice says `text`.
fn noticed(text: &str) -> bool {
    crate::probe::open_windows()
        .iter()
        .any(|window| crate::probe::notice(window).is_some_and(|notice| notice.contains(text)))
}

/// Sends `command`, declines the `question` it asks and runs `then` with whether it asked, once its sheet is gone.
fn declining(walk: Walk, command: &str, question: &'static str, then: impl FnOnce(bool) + 'static) {
    helpers::answer_when_shown(NSAlertSecondButtonReturn, None);
    if let Some(tab) = crate::selftest::agent::tab_of(walk.key) {
        ide_ui_agent::probe::tab(&tab).type_and_send(command);
    }
    let asked = move || helpers::answered().iter().any(|m| m.contains(question)) && helpers::no_alert();
    helpers::wait_within(WAIT, asked, then);
}

/// `/plan` says when this Codex cannot plan first; `/archive` and `/delete` ask first and end nothing declined.
fn asking(walk: Walk, then: Then) {
    let Some(tab) = crate::selftest::agent::tab_of(walk.key) else {
        return crate::selftest::give_up_saying(walk.name, "the AI tab is open", "/plan");
    };
    let too_old = t("Diese Codex-Version kann das nicht.");
    ide_ui_agent::probe::tab(&tab).type_and_send("/plan");
    helpers::wait_within(
        WAIT,
        move || noticed(too_old),
        move |told| {
            declining(walk, "/archive", t("Sitzung archivieren?"), move |archive| {
                declining(walk, "/delete", t("Sitzung endgültig löschen?"), move |delete| {
                    let ended = [walk.sent(&["thread/archive"]), walk.sent(&["thread/delete"])].concat();
                    check(
                        "/plan says this Codex cannot plan first, and /archive and /delete end nothing the user declined",
                        told && archive && delete && ended.is_empty(),
                        format!("{told} {:?} {ended:?}", helpers::answered()),
                    );
                    then();
                });
            });
        },
    );
}
