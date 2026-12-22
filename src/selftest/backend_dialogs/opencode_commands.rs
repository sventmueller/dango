//! OpenCode's own commands, which the AI tab mirrors as overlays or actions (E203), against the stand-in server: `/btw`
//! through `generate`, the read-only `/skills`, `/plugins` with its update, the saved permissions, the actions and
//! server commands that go to OpenCode's routes instead of the model, and signing out of a provider, which ends the
//! session.

use objc2_app_kit::NSAlertFirstButtonReturn;
use splat_i18n::t;

use super::{Then, WAIT, Walk};
use crate::selftest::{check, helpers};

/// From `/btw` to the server's own commands, then `then`.
pub(super) fn run(walk: Walk, then: Then) {
    walk.open("/btw what changed", ide_opencode::test_server::GENERATED, move || {
        check(
            "OpenCode answers /btw from the session's context through generate",
            !walk
                .sent(&[r#""method":"POST""#, "/generate", "what changed"])
                .is_empty(),
            walk.said(),
        );
        walk.dismiss();
        skills(walk, then);
    });
}

fn skills(walk: Walk, then: Then) {
    walk.open("/skills", "Reviews the changes of a branch", move || {
        check(
            "OpenCode's /skills lists its skills and says why they cannot be switched here",
            walk.shows("notes") && walk.greyed_for(t("OpenCode schaltet Skills nur in seiner Konfiguration.")),
            walk.said(),
        );
        walk.dismiss();
        plugins(walk, then);
    });
}

fn plugins(walk: Walk, then: Then) {
    walk.open("/plugins", ide_opencode::test_server::PLUGIN, move || {
        check(
            "OpenCode's /plugins shows each plugin's state, a failed one with its error, after checking for updates",
            walk.shows("SyntaxError")
                && !walk.sent(&[r#""method":"POST""#, "/api/plugin/check"]).is_empty()
                && walk.greyed_for(t("OpenCode verwaltet seine Plugins in opencode.json.")),
            walk.said(),
        );
        let updated: &'static [&'static str] = &[r#""method":"POST""#, "/api/plugin/update", "opencode-wakatime"];
        walk.change(
            (updated, ide_opencode::test_server::PLUGIN),
            || walk.press(t("Neue Version holen")),
            move |done| {
                check(
                    "updating a package plugin asks OpenCode to update it",
                    done,
                    walk.said(),
                );
                walk.dismiss();
                permissions(walk, then);
            },
        );
    });
}

fn permissions(walk: Walk, then: Then) {
    walk.open("/permissions", "git status *", move || {
        helpers::answer_when_shown(NSAlertFirstButtonReturn, None);
        let removed: &'static [&'static str] = &[r#""method":"DELETE""#, "/api/permission/saved/psv_1"];
        walk.change(
            (removed, "src/*"),
            || walk.press(t("Entfernen")),
            move |done| {
                check(
                    "OpenCode's /permissions lists the saved permissions and removes one",
                    done,
                    walk.said(),
                );
                walk.dismiss();
                actions(walk, then);
            },
        );
    });
}

/// Signing out ends the session, so the scenario does it last.
pub(super) fn sign_out(walk: Walk, then: Then) {
    walk.open("/logout", t("Angemeldet"), move || {
        helpers::answer_when_shown(NSAlertFirstButtonReturn, None);
        let removed: &'static [&'static str] = &[r#""method":"DELETE""#, "/api/credential/cred_1"];
        let before = walk.sent(removed).len();
        let pressed = walk.press(t("Abmelden"));
        helpers::wait_within(
            WAIT,
            move || walk.sent(removed).len() > before,
            move |gone| {
                check(
                    "signing out of OpenCode removes the active provider's credential after a confirmation",
                    pressed && gone && walk.sent(&["/api/credential/cred_2"]).is_empty(),
                    format!("{:?} {:?}", helpers::answered(), walk.said()),
                );
                walk.dismiss();
                then();
            },
        );
    });
}

/// `/compact`, `/rename` and a command of the server's list each reach their route, not the model.
fn actions(walk: Walk, then: Then) {
    let Some(tab) = crate::selftest::agent::tab_of(walk.key) else {
        return crate::selftest::give_up_saying(walk.name, "the AI tab is open", "/compact");
    };
    ide_ui_agent::probe::tab(&tab).type_and_send("/compact");
    helpers::wait_within(
        WAIT,
        move || !walk.sent(&[r#""method":"POST""#, "/compact"]).is_empty(),
        move |compacted| {
            if let Some(tab) = crate::selftest::agent::tab_of(walk.key) {
                ide_ui_agent::probe::tab(&tab).type_and_send("/rename Shipping notes");
            }
            helpers::wait_within(
                WAIT,
                move || !walk.sent(&[r#""method":"PATCH""#, "Shipping notes"]).is_empty(),
                move |renamed| {
                    if let Some(tab) = crate::selftest::agent::tab_of(walk.key) {
                        ide_ui_agent::probe::tab(&tab).type_and_send("/hello world");
                    }
                    helpers::wait_within(
                        WAIT,
                        move || {
                            !walk
                                .sent(&[r#""method":"POST""#, "/command", "hello", "world"])
                                .is_empty()
                        },
                        move |ran| {
                            check(
                                "/compact, /rename and a command OpenCode lists go to OpenCode's routes",
                                compacted && renamed && ran,
                                format!("{compacted} {renamed} {ran}"),
                            );
                            then();
                        },
                    );
                },
            );
        },
    );
}
