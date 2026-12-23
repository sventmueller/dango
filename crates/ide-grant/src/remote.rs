//! What the Mac says to the server of a remote workspace's machine: programs of it run over ssh, the workspace's folder
//! as it takes it, and once that the user trusts the workspace (E209).

use std::collections::BTreeMap;
use std::time::Duration;

use ide_core::explain::Explained;
use ide_core::settings::{State, StateKey};

/// How long the machine may take for a program.
const ASK: Duration = Duration::from_secs(20);

/// The folder as the host's server takes it: one below the home folder there is relative.
pub fn folder_there(folder: &str) -> &str {
    match folder.strip_prefix("~/") {
        Some(rest) => rest,
        None if folder == "~" => "",
        None => folder,
    }
}

/// Runs `script` on the host through `connection`, writing `input` to it, and gives what it printed.
pub(crate) fn run(connection: &ide_remote::Connection, script: &str, input: &str) -> Result<String, Explained> {
    let (finished, cut_short) = connection
        .run(script, "ide-server", input.as_bytes().to_vec(), ASK)
        .map_err(|failure| Explained(failure.to_string()))?;
    match cut_short {
        _ if !finished.succeeded() => Err(Explained(format!("ended with {:?}", finished.ending))),
        Some(error) => Err(Explained(error.to_string())),
        None => Ok(String::from_utf8_lossy(&finished.stdout).into_owned()),
    }
}

/// The servers that heard this Mac's yes to a remote workspace, by [`place_of`] it, each with its certificate.
const GIVEN: StateKey<BTreeMap<String, String>> = StateKey::new("remoteTrustGiven", BTreeMap::new);

/// What tells the remote workspace of `target` from the others.
pub fn place_of(target: &ide_remote::Target) -> String {
    format!("{}:{}", target.account(), target.folder)
}

/// Keeps that the server with `certificate` heard the yes to `place`, or with `None` that none did.
pub fn keep_given(state: &mut State, place: &str, certificate: Option<String>) {
    let mut given = state.get(&GIVEN);
    let before = given.clone();
    match certificate {
        Some(certificate) => drop(given.insert(place.to_owned(), certificate)),
        None => drop(given.remove(place)),
    }
    if given != before
        && let Err(error) = state.set(&GIVEN, &given)
    {
        ide_core::diag::report("keeping which server heard that it may run programs", error);
    }
}

/// The certificate of the server that heard the yes to `place`.
pub fn given(place: &str) -> Option<String> {
    State::load_user().get(&GIVEN).remove(place)
}

/// Whether the server with `certificate` still has to hear the user's yes, where this Mac `runs` programs there and the
/// one with the certificate `given` heard it. It hears it once, so a trust the user took back on the iPhone stays
/// taken back (R141).
pub fn is_unsent(runs: bool, given: Option<&str>, certificate: &str) -> bool {
    runs && given.is_none_or(|given| !given.is_empty() && !certificate.is_empty() && given != certificate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_below_home_there_goes_to_the_server_relative() {
        assert_eq!(folder_there("~/src/app"), "src/app");
        assert_eq!(folder_there("~"), "");
        assert_eq!(folder_there("/opt/app"), "/opt/app");
        assert_eq!(folder_there("src/app"), "src/app");
    }

    /// A connection whose ssh reads no configuration and has no master to go through, so it fails at once.
    #[test]
    fn a_host_ssh_cannot_reach_gives_nothing() {
        let dir = ide_core::testing::Scratch::new("served-unreachable");
        let target = ide_remote::Target {
            host: "box".into(),
            port: None,
            user: None,
            folder: String::new(),
        };
        let options = vec!["-F".to_owned(), "/dev/null".to_owned()];
        let connection = ide_remote::Connection::with_options(target, dir.path().join("c"), Vec::new(), options, None);
        assert!(run(&connection, "ide-server version", "").is_err());
    }

    #[test]
    fn a_server_hears_the_yes_once_and_a_mere_connection_brings_no_trust_back() {
        assert!(is_unsent(true, None, "aa"), "it was out of reach when the user said so");
        assert!(!is_unsent(true, Some("aa"), "aa"), "it may have been taken back there");
        assert!(is_unsent(true, Some("aa"), "bb"), "another server never heard it");
        assert!(!is_unsent(true, Some("aa"), ""), "it does not say which it is");
        assert!(!is_unsent(true, Some(""), "aa"));
        assert!(!is_unsent(false, None, "aa"), "nobody said yes");
    }

    #[test]
    fn a_new_yes_is_sent_again_though_the_server_heard_one() {
        let dir = ide_core::testing::Scratch::new("served-given");
        let state = || State::load(dir.path().join("state.json"));
        let given = || state().get(&GIVEN).remove("me@box:app");
        keep_given(&mut state(), "me@box:app", Some("aa".into()));
        assert!(!is_unsent(true, given().as_deref(), "aa"), "also after a restart");
        keep_given(&mut state(), "me@box:app", None);
        assert!(is_unsent(true, given().as_deref(), "aa"));
    }
}
