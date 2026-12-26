//! The providers the user allowed to get a text to write from (E101), by endpoint id or [`CLAUDE`](crate::CLAUDE), kept
//! for each kind of text on its own. A consent is for the place an endpoint leads to, so it ends with that place.

use std::io;

use ide_core::settings::{Key, Settings, Sharing};

/// Who may get the request for a commit message (E88).
pub const COMMIT_MESSAGES: Key<Vec<String>> = Key::user("commitMessageConsent", Sharing::PerMac, Vec::new);
/// Who may get text to rewrite (E572).
pub const REWRITING: Key<Vec<String>> = Key::user("rewriteConsent", Sharing::PerMac, Vec::new);

/// Every list of consents that names endpoints.
const ALL: [Key<Vec<String>>; 2] = [COMMIT_MESSAGES, REWRITING];

/// Takes every consent for the endpoint `id` out of `settings`, as it is gone or leads somewhere else from now on.
pub fn forget(settings: &mut Settings, id: &str) -> io::Result<()> {
    for list in &ALL {
        let mut allowed = settings.get(list);
        let before = allowed.len();
        allowed.retain(|allowed| allowed != id);
        if allowed.len() < before {
            settings.set(list, &allowed)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_consents_for_one_endpoint_go_from_every_list_and_the_others_stay() {
        let dir = ide_core::testing::scratch("forget-consent");
        let mut settings = Settings::load(dir.join("settings.json"));
        let allowed = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
        settings
            .set(&COMMIT_MESSAGES, &allowed(&["custom-1", "claude"]))
            .unwrap();
        settings.set(&REWRITING, &allowed(&["openai", "custom-1"])).unwrap();
        forget(&mut settings, "custom-1").unwrap();
        assert_eq!(settings.get(&COMMIT_MESSAGES), ["claude"]);
        assert_eq!(settings.get(&REWRITING), ["openai"]);
    }
}
