use std::path::PathBuf;
use std::sync::Arc;

use super::*;

#[test]
fn a_run_that_is_gone_asks_for_a_reload_and_a_refusal_reads_as_in_the_panel() {
    assert_eq!(
        words(&Unavailable::Gone("run 8".into())),
        t("Den CI-Lauf gibt es nicht mehr. Bitte neu laden.")
    );
    let missing = ide_ci::Error::NotFound {
        what: "acme/widget".into(),
    };
    assert_eq!(
        words(&Unavailable::Failed(missing.clone())),
        crate::ci_panel::problem(&missing)
    );
}

fn client() -> Client {
    let forge = ide_ci::candidates("git@github.com:acme/widget.git", &[]).remove(0);
    Client::new(forge, None, Arc::new(ide_ci::Recorded::new()))
}

#[test]
fn the_panels_client_is_taken_as_it_is() {
    let ci = Ci {
        client: Some(client()),
        remote: true,
        at: At::of_folder(PathBuf::from("/nowhere/widget"), true),
    };
    assert_eq!(ci.client().unwrap().forge().project, "acme/widget");
}

#[test]
fn a_remote_workspace_whose_ci_the_mac_has_not_read_asks_to_open_its_panel() {
    let ci = Ci {
        client: None,
        remote: true,
        at: At::of_folder(PathBuf::from("/nowhere/widget"), true),
    };
    let Err(Explained(why)) = ci.client() else {
        panic!("no client without the panel");
    };
    assert_eq!(
        why,
        t("Der Mac hat die CI dieses Arbeitsbereichs noch nicht gelesen. Öffne ihr Panel auf dem Mac.")
    );
}
