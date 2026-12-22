//! The context and cost step of the `agent` scenario (I3): a recording with two turns, each followed by the CLI's
//! context answer, shows the session's and the last turn's cost in the status line; the gauge opens the breakdown
//! only once the CLI answered (E21); the AI panel's session row shows the cost, and before the first session the
//! panel says there is none. Pictures in light and dark.

use std::path::PathBuf;

use ide_ui_agent::AgentKey;
use objc2_app_kit::{NSAppearanceNameAqua, NSAppearanceNameDarkAqua};
use splat_i18n::t;

use super::agent::{appearance, controller_of, picture, view_picture, when_drawn};
use super::{check, give_up, helpers};
use crate::util::constant;
use crate::window::Panel;

const NAME: &str = "agent";
const CONTEXT: &str = include_str!("../../crates/ide-claude/tests/fixtures/context_cost.ndjson");

/// Plays the recording up to its first turn's end, before any context answer, then goes on with `then`.
pub(crate) fn run(root: PathBuf, then: fn(PathBuf)) {
    let Some(controller) = controller_of(&root) else {
        return give_up(NAME, "the folder's window is open");
    };
    let Some(tab) = ide_ui_agent::probe::open_replay(&controller) else {
        return give_up(NAME, "the AI tab opens");
    };
    let lines: Vec<&str> = CONTEXT.lines().collect();
    let first_end = lines
        .iter()
        .position(|l| l.contains(r#""type":"result""#))
        .map_or(lines.len(), |n| n + 1);
    ide_ui_agent::probe::tab(&tab).feed(&lines[..first_end].join("\n"));
    let key = tab.key;
    let thread = tab.snapshot();
    let (cost, _) = ide_ui_agent::probe::cost_text(thread.usage());
    let status = ide_ui_agent::probe::tab(&tab).inspect().status;
    check(
        "after a turn the status line shows the session's and the turn's cost",
        !cost.is_empty() && thread.usage().last_turn().is_some_and(|t| t.cost_usd.is_some()) && status.contains(&cost),
        status.join(" | "),
    );
    check(
        "without the CLI's context answer the gauge opens no breakdown",
        !ide_ui_agent::probe::context_seen(key).offered,
        "",
    );
    ide_ui_agent::probe::tab(&tab).feed(&lines[first_end..].join("\n"));
    let seen = ide_ui_agent::probe::context_seen(key);
    check("the CLI's answer lets the gauge open the breakdown", seen.offered, "");
    let clicked = ide_ui_agent::probe::click_context(key);
    helpers::wait_until(
        move || ide_ui_agent::probe::context_seen(key).rows.len() == 8,
        move |_| opened(root, key, clicked, then),
    );
}

fn opened(root: PathBuf, key: AgentKey, clicked: bool, then: fn(PathBuf)) {
    let Some(controller) = controller_of(&root) else {
        return give_up(NAME, "the folder's window is open");
    };
    let seen = ide_ui_agent::probe::context_seen(key);
    let names = seen.rows.join(" | ");
    check(
        "a click on the gauge shows every row of the breakdown",
        clicked && seen.rows.len() == 8 && names.contains(t("Systemprompt")) && names.contains(t("Frei")),
        names,
    );
    picture(&controller, "agent-context");
    if let Some(view) = &seen.view {
        view_picture(view, "agent-context-popover");
    }
    ide_ui_agent::probe::close_context();
    controller.sidebar().activate_panel(Panel::Agents);
    let details = ide_ui_agent::probe::panel::session_details(&controller);
    let cost = ide_ui_agent::all()
        .into_iter()
        .find(|t| t.key == key)
        .and_then(|t| t.snapshot().usage().cost_usd);
    check(
        "the AI panel's session row leaves out what the session cost",
        cost.is_some() && !details.is_empty() && details.iter().all(|d| !d.contains('$')),
        details.join(" | "),
    );
    appearance(&controller, constant!(NSAppearanceNameDarkAqua));
    when_drawn(root, move |root| dark(root, key, then));
}

fn dark(root: PathBuf, key: AgentKey, then: fn(PathBuf)) {
    let Some(controller) = controller_of(&root) else {
        return give_up(NAME, "the folder's window is open");
    };
    controller.sidebar().activate_panel(Panel::Files);
    let clicked = ide_ui_agent::probe::click_context(key);
    helpers::wait_until(
        move || ide_ui_agent::probe::context_seen(key).view.is_some(),
        move |_| {
            if let Some(controller) = controller_of(&root) {
                picture(&controller, "agent-context-dark");
                let seen = ide_ui_agent::probe::context_seen(key);
                check(
                    "the breakdown opens in dark appearance too",
                    clicked && seen.view.is_some(),
                    "",
                );
                ide_ui_agent::probe::close_context();
                appearance(&controller, constant!(NSAppearanceNameAqua));
            }
            then(root);
        },
    );
}

/// The plan's usage windows as Claude Code answers `get_usage` on a subscription.
pub(super) fn usage_windows() -> Vec<ide_session::UsageWindow> {
    let window = |name: &str, used: f64, resets: u64| ide_session::UsageWindow {
        name: name.into(),
        utilization: Some(used),
        resets_at: Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(resets)),
    };
    vec![
        window("five_hour", 42.0, 1_794_261_600),
        window("seven_day", 79.0, 1_794_452_400),
    ]
}

/// The AI panel of a folder without a session says so; the panel shown before comes back.
pub(super) fn no_sessions_yet(controller: &crate::window::WindowController) {
    let shown = crate::probe::inspect(controller).panel;
    let empty = shown.is_some_and(|shown| {
        controller.sidebar().activate_panel(Panel::Agents);
        let seen = ide_ui_agent::probe::panel::inspect(controller);
        controller.sidebar().activate_panel(shown);
        seen.is_some_and(|seen| seen.empty_state)
    });
    check(
        "the AI panel of a folder without a session says so",
        empty,
        format!("sidebar showed {shown:?}"),
    );
}
