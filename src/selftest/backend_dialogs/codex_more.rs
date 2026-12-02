//! Codex's overlays and commands of E203 against the stand-in app-server: `/btw` on a side thread, the plugins,
//! the read-only hooks, permissions without rules, a goal set from the command line, and the actions that go to
//! Codex's methods instead of the model.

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
        actions(walk, then);
    });
}

/// `/compact` and `/rename` reach Codex's methods instead of the model.
fn actions(walk: Walk, then: Then) {
    let Some(tab) = crate::selftest::agent::tab_of(walk.key) else {
        return crate::selftest::give_up_saying(walk.name, "the AI tab is open", "/compact");
    };
    tab.probe().type_and_send("/compact");
    helpers::wait_within(
        WAIT,
        move || !walk.sent(&[r#""method":"thread/compact/start""#]).is_empty(),
        move |compacted| {
            if let Some(tab) = crate::selftest::agent::tab_of(walk.key) {
                tab.probe().type_and_send("/rename Shipping notes");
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
                    then();
                },
            );
        },
    );
}
