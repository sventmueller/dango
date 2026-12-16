//! Handing the iPhone the servers this Mac is connected to (E304): once per server, the Mac has it make a device for
//! the iPhone and leaves the device's key in the encrypted field of an `Access` record, from which the iPhone takes the
//! server into its list and then reaches it directly over the tailnet, without a pairing code. A server the iPhone
//! holds a record for gets no second device, so one the user revoked stays revoked.

use std::sync::Arc;

use ide_cloud::{Cloud, CloudError, Fields, Priority};
use ide_companion::{GRANT_FIELD, GRANT_TYPE, Grant, grant_record, granted_fingerprint, to_json};
use ide_core::explain::Explained;
use ide_core::settings::Settings;
use ide_remote::Connection;

/// Hands the iPhone this Mac's own server, reached through `client`, known by the computer's name `name`.
pub(crate) fn local(client: Arc<ide_server::Client>, name: String) {
    hand_on("this Mac's server", move |granted| {
        ide_server::grant::grant(&client, &name, granted).map_err(|error| Explained(error.to_string()))
    });
}

/// Hands the iPhone the server of a remote host, reached through `connection`; a server too old for `grant` is left out.
pub(crate) fn remote(connection: Arc<Connection>) {
    hand_on("a remote server", move |granted| {
        let script = ide_remote::with_server(r#""$_ide_server" grant"#);
        let printed = super::served::run(&connection, &script, Some(&to_json(&granted)))?;
        Ok(parsed(&printed))
    });
}

/// The grant `ide-server grant` printed, `None` when it printed none.
fn parsed(printed: &str) -> Option<Grant> {
    ide_companion::from_json(printed.trim())
}

/// Reads which servers the iPhone holds grants for, then has `make` make a device for this one unless it is among
/// them, and saves what it made; `what` names the server in diagnostics.
fn hand_on(what: &'static str, make: impl FnOnce(&[String]) -> Result<Option<Grant>, Explained> + Send + 'static) {
    if !super::entitled() || !Settings::load_user().get(&super::ENABLED) {
        return;
    }
    let cloud = Cloud::new(ide_product::ICLOUD_CONTAINER).at(Priority::Control);
    let saver = cloud.clone();
    cloud.query(GRANT_TYPE, &[], move |found| {
        let granted = match held(found) {
            Ok(granted) => granted,
            Err(why) => return ide_core::diag::report("reading what the iPhone may reach directly", why),
        };
        ide_core::thread::detach_or_run("making a device for the iPhone", move || {
            let grant = match make(&granted) {
                Ok(Some(grant)) => grant,
                Ok(None) => return,
                Err(why) => {
                    return ide_core::diag::report("making a device for the iPhone", format!("{what}: {}", why.0));
                }
            };
            let record = grant_record(&grant.credentials.fingerprint);
            saver.save_secret(GRANT_TYPE, &record, GRANT_FIELD, &to_json(&grant), move |done| {
                if let Err(why) = done {
                    ide_core::diag::report("handing the iPhone a server", why);
                }
            });
        });
    });
}

/// The fingerprints of the servers the iPhone holds grants for, from the grant records `found`.
fn held(found: Result<Vec<(String, Fields)>, CloudError>) -> Result<Vec<String>, CloudError> {
    match found {
        Ok(records) => Ok(fingerprints(records.iter().map(|(name, _)| name.as_str()))),
        // Before the first grant the development schema lacks the record type.
        Err(why) if why.description().contains("record type") => Ok(Vec::new()),
        Err(why) => Err(why),
    }
}

/// The fingerprints the grant records named `names` carry.
fn fingerprints<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    names.filter_map(granted_fingerprint).map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_servers_the_iphone_holds_are_read_from_the_record_names() {
        let names = ["access-aa", "mac-x", "access-bb"];
        assert_eq!(fingerprints(names.into_iter()), ["aa", "bb"]);
    }

    #[test]
    fn a_server_that_made_no_device_printed_nothing() {
        assert_eq!(parsed(""), None);
        assert_eq!(parsed("usage: ide-server serve"), None);
        let printed = r#"{"name":"evo-1","addresses":["100.64.0.1:7341"],"credentials":{"device":"d","key":"k","fingerprint":"f"}}"#;
        assert_eq!(
            parsed(&format!("{printed}\n")).map(|grant| grant.name),
            Some("evo-1".into())
        );
    }

    #[test]
    fn the_servers_held_come_from_the_records_and_a_missing_record_type_means_none() {
        let records = vec![
            ("access-aa".to_owned(), Fields::new()),
            ("mac-x".to_owned(), Fields::new()),
        ];
        assert_eq!(held(Ok(records)), Ok(vec!["aa".to_owned()]));
        let unknown = CloudError::CloudKit {
            code: 12,
            description: "Did not find record type: Access".into(),
        };
        assert_eq!(held(Err(unknown)), Ok(Vec::new()));
        let offline = CloudError::Other {
            domain: "NSURLErrorDomain".into(),
            code: -1009,
            description: "The Internet connection appears to be offline.".into(),
        };
        assert_eq!(held(Err(offline.clone())), Err(offline));
    }

    #[test]
    fn a_mac_without_the_iphone_entitlement_hands_on_no_server() {
        assert!(
            !super::super::entitled(),
            "a test binary carries no provisioning profile"
        );
        let dir = ide_core::testing::Scratch::new("grant-unentitled");
        let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        let hub = ide_server::Hub::new("9.9.9", |_| {});
        ide_server::serve(endpoint.listen().unwrap(), Arc::clone(&hub)).unwrap();
        let client = Arc::new(ide_server::Client::connect(&endpoint, ide_wire::ClientKind::Mac, "1").unwrap());
        local(Arc::clone(&client), "Mac".to_owned());
        assert_eq!(
            Arc::strong_count(&client),
            1,
            "no work kept the client to make a device"
        );
        let target = ide_remote::Target {
            host: "box".into(),
            port: None,
            user: None,
            folder: String::new(),
        };
        let options = vec!["-F".to_owned(), "/dev/null".to_owned()];
        let connection = Connection::with_options(target, dir.path().join("c"), Vec::new(), options, None);
        remote(Arc::clone(&connection));
        assert_eq!(
            Arc::strong_count(&connection),
            1,
            "no work kept the connection to ask the remote server"
        );
    }
}
