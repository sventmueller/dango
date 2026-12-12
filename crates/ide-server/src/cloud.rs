//! The Linux server's own way to the iPhone through iCloud (E298), for when the iPhone cannot reach it directly: a
//! Mac hands it a web auth token over ssh (`ide-server cloud-token`), and the bridge then writes the server's state
//! as a device beside the Macs, reads the commands addressed to it and answers them, all through CloudKit Web
//! Services. Without a token CloudKit takes, `ide-server cloud-status` says so and the next Mac that connects pairs
//! again.

pub(crate) mod bridge;
pub(crate) mod carry;
pub(crate) mod catalogue;
mod changes;
pub(crate) mod ci;
mod files;
pub(crate) mod fresh;
mod git;
pub(crate) mod images;
mod open;
pub(crate) mod orders;
pub(crate) mod settings;
pub(crate) mod snapshot;
pub(crate) mod state;
mod store;
pub(crate) mod view;

pub use store::Store;

use std::sync::Arc;

use ide_cloud_web::{Environment, Pairing, TokenFile, WebCloud};
use serde::Deserialize;

use crate::hub::Hub;

/// The variable that starts the bridge in a server off Linux too, as a test of it on a Mac does.
pub const CLOUD_VAR: &str = "IDE_SERVER_CLOUD";

/// What a Mac hands over to pair.
#[derive(Debug, Deserialize)]
struct Handed {
    environment: String,
    token: String,
}

/// The file with the web auth token, in the server's data folder.
pub fn token_file() -> TokenFile {
    TokenFile::new(ide_core::paths::data_dir().join("cloud").join("web-token.json"))
}

/// Stores the token a Mac handed over as `{"environment": "production", "token": "…"}`, which a running bridge takes
/// up in its next round.
pub fn pair(input: &str) -> Result<(), String> {
    pair_into(&token_file(), input)
}

fn pair_into(tokens: &TokenFile, input: &str) -> Result<(), String> {
    let handed: Handed = serde_json::from_str(input.trim()).map_err(|error| format!("not a pairing: {error}"))?;
    let environment = Environment::of(&handed.environment)
        .ok_or_else(|| format!("no CloudKit environment {:?}", handed.environment))?;
    tokens
        .pair(environment, &handed.token)
        .map_err(|error| format!("the token was not stored: {error}"))
}

/// Where the pairing stands.
pub fn pairing() -> Pairing {
    token_file().pairing()
}

/// The line `ide-server cloud-status` prints: the word a Mac decides by, then why a pairing went stale.
pub fn status_line(pairing: &Pairing) -> String {
    match pairing {
        Pairing::Stale(why) => format!("{} {why}", pairing.word()),
        Pairing::Paired(environment) => format!("{} {}", pairing.word(), environment.name()),
        Pairing::Unpaired => pairing.word().to_owned(),
    }
}

/// `ide-server cloud-token`: stores the pairing a Mac writes to standard input, which keeps the token off the command
/// line.
pub fn pair_from_stdin() -> Result<(), String> {
    pair_from(&mut std::io::stdin().lock(), &token_file())
}

fn pair_from(input: &mut impl std::io::Read, tokens: &TokenFile) -> Result<(), String> {
    let mut text = String::new();
    input.read_to_string(&mut text).map_err(|error| error.to_string())?;
    pair_into(tokens, &text)
}

/// The id the iPhone knows the workspace in `folder`, relative to the home folder, by on this server.
pub fn held_id(folder: &std::path::Path) -> String {
    let ids = state::Ids {
        prefix: state::prefix(),
    };
    ids.workspace(&ide_core::home().join(folder))
}

/// `ide-server cloud-status`: prints where the pairing stands.
pub fn print_status() -> Result<(), String> {
    println!("{}", status_line(&pairing()));
    Ok(())
}

/// Keeps the workspaces in the server's state file and starts the bridge in a Linux server; a Mac's server app starts
/// its own over CloudKit (`crate::bridge::start`).
pub fn start(hub: &Arc<Hub>) {
    hub.keep_tabs(crate::state_file());
    if !cfg!(target_os = "linux") && std::env::var_os(CLOUD_VAR).is_none() {
        return;
    }
    crate::bridge::start(hub, WebCloud::new(token_file()), crate::bridge::Identity::here());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(dir: &ide_core::testing::Scratch) -> TokenFile {
        TokenFile::new(dir.path().join("cloud").join("web-token.json"))
    }

    #[test]
    fn a_pairing_names_its_environment_and_token() {
        let dir = ide_core::testing::Scratch::new("cloud-pair-wrong");
        let tokens = tokens(&dir);
        let wrong = pair_into(&tokens, "{\"environment\":\"staging\",\"token\":\"t\"}").unwrap_err();
        assert!(wrong.contains("no CloudKit environment"), "{wrong}");
        let garbled = pair_into(&tokens, "token").unwrap_err();
        assert!(garbled.starts_with("not a pairing"), "{garbled}");
        let empty = pair_into(&tokens, "{\"environment\":\"production\",\"token\":\" \"}").unwrap_err();
        assert!(empty.starts_with("the token was not stored"), "{empty}");
        assert_eq!(tokens.pairing(), Pairing::Unpaired);
        assert_eq!(status_line(&Pairing::Unpaired), "unpaired");
        assert_eq!(status_line(&Pairing::Stale("gone".into())), "stale gone");
        assert_eq!(
            status_line(&Pairing::Paired(Environment::Production)),
            "paired production"
        );
    }

    #[test]
    fn a_handed_token_is_stored_and_tells_the_pairing() {
        let dir = ide_core::testing::Scratch::new("cloud-pair");
        let tokens = tokens(&dir);
        pair_into(&tokens, "  {\"environment\":\"development\",\"token\":\"t1\"}\n").unwrap();
        assert_eq!(tokens.pairing(), Pairing::Paired(Environment::Development));
        assert_eq!(status_line(&tokens.pairing()), "paired development");
    }

    #[test]
    fn the_pairing_is_read_whole_from_its_input() {
        let dir = ide_core::testing::Scratch::new("cloud-pair-input");
        let tokens = tokens(&dir);
        let mut input = std::io::Cursor::new(b"{\"environment\":\"production\",\n\"token\":\"t2\"}\n".to_vec());
        pair_from(&mut input, &tokens).unwrap();
        assert_eq!(tokens.pairing(), Pairing::Paired(Environment::Production));
        assert!(pair_from(&mut std::io::Cursor::new(vec![0xff, 0xfe]), &tokens).is_err());
    }

    #[test]
    fn the_token_lies_in_the_cloud_folder_of_the_data_folder() {
        let file = token_file();
        assert!(file.path().starts_with(ide_core::paths::data_dir()));
        assert!(file.path().ends_with("cloud/web-token.json"));
    }
}
