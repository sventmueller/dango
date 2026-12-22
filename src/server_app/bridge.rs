//! The iPhone bridge in the server app (docs/phase-22.md, stage 5): the rounds of `ide_server::bridge` over the server
//! app's own CloudKit container, so the iPhone keeps seeing this Mac after the app quit. The server writes under the
//! instance prefix the app used (hardware UUID, bundle id, instance slot), and while it writes the app does not; a push
//! about a command starts the next round at once.

use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use ide_cloud::{Cloud, CloudError, DatedRecord, InstanceSlot, Priority, Push};
use ide_companion::COMMAND_TYPE;
use ide_server::Hub;
use ide_server::bridge::Identity;
use ide_server::cloud::{Error, Found, Save};

use super::cloud::ServerCloud;

/// How long one CloudKit request may take before the round counts it as failed.
const REQUEST: Duration = Duration::from_secs(60);

/// The server app's CloudKit container as the bridge's store: each request waits for CloudKit's answer on the bridge's
/// thread.
struct Native {
    cloud: Cloud,
    status: ServerCloud,
}

fn wait<T: Send + 'static>(ask: impl FnOnce(Box<dyn FnOnce(Result<T, Error>) + Send>)) -> Result<T, Error> {
    let (tell, heard) = mpsc::channel();
    ask(Box::new(move |result| {
        let _ = tell.send(result);
    }));
    match heard.recv_timeout(REQUEST) {
        Ok(result) => result,
        Err(_) => Err(Error::Failed("CloudKit did not answer in time".to_owned())),
    }
}

/// `done` as CloudKit's callbacks take it, its words as the store's error.
fn failed<T>(done: Box<dyn FnOnce(Result<T, Error>) + Send>) -> impl FnOnce(Result<T, CloudError>) + Send {
    move |result| done(result.map_err(|why| Error::Failed(why.to_string())))
}

fn found(kind: &str, records: Vec<DatedRecord>) -> Vec<Found> {
    (records.into_iter())
        .map(|record| Found {
            name: record.name,
            kind: kind.to_owned(),
            modified: record.modified,
            fields: record.fields,
        })
        .collect()
}

impl ide_server::cloud::Store for Native {
    fn ready(&self) -> bool {
        self.status.status().icloud == super::cloud::Availability::Available
    }

    fn query(&self, priority: Priority, kind: &str, keys: &[&str]) -> Result<Vec<Found>, Error> {
        let cloud = self.cloud.at(priority);
        let records = wait(|done| cloud.query_modified(kind, keys, failed(done)))?;
        Ok(found(kind, records))
    }

    fn lookup(&self, priority: Priority, names: &[String], keys: &[&str]) -> Result<Vec<Found>, Error> {
        let cloud = self.cloud.at(priority);
        let records = wait(|done| cloud.fetch_modified(names, keys, failed(done)))?;
        Ok(found("", records))
    }

    fn save_all(&self, priority: Priority, records: &[Save]) -> Result<(), Error> {
        let fields: Vec<Vec<(&str, ide_cloud::Value)>> = (records.iter())
            .map(|(_, _, fields)| {
                fields
                    .iter()
                    .map(|(key, value)| (key.as_str(), value.clone()))
                    .collect()
            })
            .collect();
        let records: Vec<ide_cloud::Record<'_>> = (records.iter().zip(&fields))
            .map(|((kind, name, _), fields)| (kind.as_str(), name.as_str(), fields.as_slice()))
            .collect();
        let cloud = self.cloud.at(priority);
        wait(|done| cloud.save_all(&records, failed(done)))
    }

    fn delete_all(&self, priority: Priority, names: &[String]) -> Result<(), Error> {
        let cloud = self.cloud.at(priority);
        for name in names {
            wait(|done| cloud.delete(name, failed(done)))?;
        }
        Ok(())
    }

    fn takes_assets(&self) -> bool {
        true
    }
}

/// Who this Mac is to the iPhone as instance `number`, named as the app named itself before the server took over: the
/// hardware UUID, the bundle id in hex and the instance's number.
fn named(number: impl std::fmt::Display) -> Option<Identity> {
    let id = ide_ui_companion::host_id()?;
    let bundle: String = (ide_core::identity::identity().bundle_id.bytes())
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let name = objc2::rc::autoreleasepool(|_| ide_ui_companion::computer_name()).unwrap_or_else(|| "Mac".to_owned());
    Some(Identity {
        prefix: format!("{id}.{bundle}.{number}"),
        name,
        device: ide_companion::Device::Mac,
    })
}

/// This Mac's identity with the instance slot it keeps for as long as the server runs.
fn identity() -> Option<(Identity, InstanceSlot)> {
    let slot = InstanceSlot::reserve(&ide_core::paths::data_dir().join("companion")).ok()?;
    Some((named(slot.number)?, slot))
}

/// Starts the bridge when the server app may use iCloud, subscribed to the iPhone's commands so their pushes reach
/// it; the slot it hands back keeps the prefix reserved.
pub(crate) fn start(hub: &Arc<Hub>, status: &ServerCloud) -> Option<InstanceSlot> {
    let cloud = status.cloud()?.clone();
    let (identity, slot) = identity()?;
    let id = format!("commands-{}", identity.prefix);
    cloud.subscribe(&id, COMMAND_TYPE, Push::Silent, |done| {
        if let Err(why) = done {
            ide_core::diag::report("subscribing the server to the iPhone's commands", why);
        }
    });
    let woken = Arc::downgrade(hub);
    status.on_push(move || {
        if let Some(hub) = woken.upgrade() {
            ide_server::bridge::wake(&hub);
        }
    });
    let store = Native {
        cloud,
        status: status.clone(),
    };
    ide_server::bridge::start(hub, store, identity);
    Some(slot)
}

/// Gives the hub who this Mac is to the iPhone where the bridge does not run, for the direct way.
pub(crate) fn name_only(hub: &Hub) {
    if let Some(identity) = named(0) {
        hub.set_companion_identity(identity);
    }
}

#[cfg(test)]
mod tests {
    use ide_cloud::Value;

    use super::*;

    #[test]
    fn a_request_waits_for_cloudkits_answer_and_takes_its_words_as_the_error() {
        assert_eq!(wait::<u32>(|done| done(Ok(5))), Ok(5));
        let quota = CloudError::CloudKit {
            code: 25,
            description: "quota exceeded".to_owned(),
        };
        let refused = wait::<u32>(|done| failed(done)(Err(quota)));
        assert_eq!(refused, Err(Error::Failed("quota exceeded (code 25)".to_owned())));
        let answered = wait::<u32>(|done| {
            std::thread::spawn(move || failed(done)(Ok(7)));
        });
        assert_eq!(answered, Ok(7), "an answer from another thread");
    }

    #[test]
    fn found_records_carry_the_kind_asked_for() {
        let records = vec![DatedRecord {
            name: "tab-1".to_owned(),
            modified: Some(12.5),
            fields: vec![("title".to_owned(), Value::Text("main".to_owned()))],
        }];
        assert_eq!(
            found("Tab", records),
            vec![Found {
                name: "tab-1".to_owned(),
                kind: "Tab".to_owned(),
                modified: Some(12.5),
                fields: vec![("title".to_owned(), Value::Text("main".to_owned()))],
            }]
        );
        assert!(found("Tab", Vec::new()).is_empty());
    }

    #[test]
    fn this_mac_is_named_by_hardware_bundle_and_instance() {
        let (Some(host), Some(identity)) = (ide_ui_companion::host_id(), named(3)) else {
            return;
        };
        let bundle = identity
            .prefix
            .strip_prefix(&format!("{host}."))
            .and_then(|rest| rest.strip_suffix(".3"))
            .expect("the hardware UUID first and the instance last");
        let bytes: Vec<u8> = (0..bundle.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&bundle[at..at + 2], 16).unwrap())
            .collect();
        assert_eq!(
            String::from_utf8(bytes).unwrap(),
            ide_core::identity::identity().bundle_id
        );
        assert_eq!(identity.device, ide_companion::Device::Mac);
        assert!(!identity.name.is_empty());
    }
}
