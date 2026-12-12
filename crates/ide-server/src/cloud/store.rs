//! What the bridge needs of iCloud, so the same rounds run over CloudKit Web Services on Linux (E298) and over the
//! server app's own CloudKit container on a Mac (stage 5).

use ide_cloud::Priority;
use ide_cloud_web::{Error, Found, Save, WebCloud};

/// The private database of the container `iCloud.app.dango`, as the bridge reads and writes it, one blocking request
/// at a time from the bridge's thread.
pub trait Store: Send + 'static {
    /// Whether requests can go out: a token CloudKit takes, an iCloud account signed in.
    fn ready(&self) -> bool;
    /// Every record of type `kind`, with its fields `keys`.
    fn query(&self, priority: Priority, kind: &str, keys: &[&str]) -> Result<Vec<Found>, Error>;
    /// The records of `names` that exist, with their fields `keys`.
    fn lookup(&self, priority: Priority, names: &[String], keys: &[&str]) -> Result<Vec<Found>, Error>;
    /// Saves every record of `records` in one request.
    fn save_all(&self, priority: Priority, records: &[Save]) -> Result<(), Error>;
    /// Deletes every record of `names`; one already gone counts as deleted.
    fn delete_all(&self, priority: Priority, names: &[String]) -> Result<(), Error>;
    /// Whether a field may hold a file, as a large detail or a preview needs.
    fn takes_assets(&self) -> bool {
        false
    }
}

impl Store for WebCloud {
    fn ready(&self) -> bool {
        !self.pairing().wants_token()
    }

    fn query(&self, priority: Priority, kind: &str, keys: &[&str]) -> Result<Vec<Found>, Error> {
        WebCloud::query(self, priority, kind, keys)
    }

    fn lookup(&self, priority: Priority, names: &[String], keys: &[&str]) -> Result<Vec<Found>, Error> {
        WebCloud::lookup(self, priority, names, keys)
    }

    fn save_all(&self, priority: Priority, records: &[Save]) -> Result<(), Error> {
        WebCloud::save_all(self, priority, records)
    }

    fn delete_all(&self, priority: Priority, names: &[String]) -> Result<(), Error> {
        WebCloud::delete_all(self, priority, names)
    }
}

#[cfg(test)]
mod tests {
    use ide_cloud::Value;
    use ide_cloud_web::{Environment, TokenFile};

    use super::*;

    #[test]
    fn without_a_token_the_web_store_is_not_ready_and_sends_nothing() {
        let dir = ide_core::testing::Scratch::new("cloud-store-unpaired");
        let tokens = TokenFile::new(dir.path().join("web-token.json"));
        let cloud = WebCloud::new(tokens.clone());
        let store: &dyn Store = &cloud;
        assert!(!store.ready());
        assert!(!store.takes_assets());
        let names = vec!["r1".to_string()];
        assert_eq!(
            store.query(Priority::Control, "Device", &["name"]),
            Err(Error::Unpaired)
        );
        assert_eq!(store.lookup(Priority::State, &names, &[]), Err(Error::Unpaired));
        let record: Save = (
            "Device".into(),
            "r1".into(),
            vec![("name".into(), Value::Text("Mac".into()))],
        );
        assert_eq!(store.save_all(Priority::Watched, &[record]), Err(Error::Unpaired));
        assert_eq!(store.delete_all(Priority::Bulk, &names), Err(Error::Unpaired));
        tokens.pair(Environment::Production, "t").unwrap();
        assert!(store.ready());
    }
}
