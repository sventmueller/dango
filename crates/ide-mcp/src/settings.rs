//! Who gets the app's tools, and which of them, as the user chose.

use ide_core::settings::{Declared, Key, Settings, Sharing, State, StateKey};

use crate::harness::Harness;
use crate::policy::Permits;

/// The settings this crate declares, for the app's registry of every setting.
pub const SETTINGS: &[Declared] = &[
    TOOLS.declared(),
    BROWSER.declared(),
    CODE.declared(),
    RUNNING.declared(),
    OUTSIDE.declared(),
];

/// Whether the agents of the app's own threads get the tools.
pub const TOOLS: Key<bool> = Key::user("appTools", Sharing::Shared, || true);

/// Whether the browser is among the tools.
pub const BROWSER: Key<bool> = Key::user("appToolsBrowser", Sharing::Shared, || true);

/// Whether the language servers are among the tools.
pub const CODE: Key<bool> = Key::user("appToolsCode", Sharing::Shared, || true);

/// Whether tests and the debugger are among the tools.
pub const RUNNING: Key<bool> = Key::user("appToolsRunning", Sharing::Shared, || true);

/// The agents outside the app that get the tools, by [`Harness::id`], installed or not.
pub const OUTSIDE: Key<Vec<String>> = Key::user("appToolsOutside", Sharing::PerMac, Vec::new);

/// Whether the user answered the question about the agents outside the app.
pub const ASKED: StateKey<bool> = StateKey::new("appToolsOutsideAsked", || false);

/// The file that holds [`PERMITS`].
pub fn permits() -> State {
    State::load_shared("agent-permits.json")
}

/// What the user allowed agents for good.
pub const PERMITS: StateKey<Permits> = StateKey::new("agentToolPermits", Permits::default);

/// The ids of the agents outside the app that get no tools, for [`crate::place::Place::off`].
pub fn off_ids(settings: &Settings) -> Vec<String> {
    let on = settings.get(&OUTSIDE);
    let ids = Harness::ALL.iter().map(|harness| harness.id().to_owned());
    ids.filter(|id| !on.contains(id)).collect()
}

/// The agents that get the tools, `on`, once `harness` does or no longer does as `wanted` says.
pub fn switched(mut on: Vec<String>, harness: Harness, wanted: bool) -> Vec<String> {
    on.retain(|id| id != harness.id());
    if wanted {
        on.push(harness.id().to_owned());
    }
    on
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_not_switched_on_is_off() {
        let folder = ide_core::testing::scratch("mcp-settings");
        let mut settings = Settings::load(folder.join("settings.json"));
        assert_eq!(off_ids(&settings), ["claude", "codex", "opencode", "antigravity"]);
        let on = switched(switched(Vec::new(), Harness::Codex, true), Harness::Claude, true);
        settings.set(&OUTSIDE, &on).unwrap();
        assert_eq!(off_ids(&settings), ["opencode", "antigravity"]);
    }

    #[test]
    fn switching_twice_changes_nothing_and_a_name_of_a_later_version_stays() {
        let on = vec!["later".to_owned(), "codex".to_owned()];
        let twice = switched(on.clone(), Harness::Codex, true);
        assert_eq!(twice, on);
        assert_eq!(switched(twice, Harness::Codex, false), ["later"]);
    }
}
