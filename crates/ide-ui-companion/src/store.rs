//! The private CloudKit database the link writes to; the unit tests put a recorder in its place, as CloudKit raises in
//! a process without the iCloud entitlements.

use ide_cloud::{Cloud, CloudError, Fields, Priority, Push, Record, Value};

#[cfg(test)]
pub(crate) mod fake;

/// The database of the link, with requests of one [`Priority`].
#[derive(Clone)]
pub(crate) enum Store {
    /// The container's private database.
    Cloud(Cloud),
    /// The recorder of the unit tests.
    #[cfg(test)]
    Fake(std::sync::Arc<fake::Fake>, Priority),
}

impl Store {
    /// The same database, with requests of `priority`.
    pub(crate) fn at(&self, priority: Priority) -> Store {
        match self {
            Store::Cloud(cloud) => Store::Cloud(cloud.at(priority)),
            #[cfg(test)]
            Store::Fake(fake, _) => Store::Fake(std::sync::Arc::clone(fake), priority),
        }
    }

    /// [`Cloud::save`].
    pub(crate) fn save(
        &self,
        kind: &str,
        name: &str,
        fields: &[(&str, Value)],
        done: impl FnOnce(Result<(), CloudError>) + Send + 'static,
    ) {
        self.save_all(&[(kind, name, fields)], done);
    }

    /// [`Cloud::save_all`].
    pub(crate) fn save_all(&self, records: &[Record<'_>], done: impl FnOnce(Result<(), CloudError>) + Send + 'static) {
        match self {
            Store::Cloud(cloud) => cloud.save_all(records, done),
            #[cfg(test)]
            Store::Fake(fake, priority) => fake.save_all(*priority, records, done),
        }
    }

    /// [`Cloud::delete`].
    pub(crate) fn delete(&self, name: &str, done: impl FnOnce(Result<(), CloudError>) + Send + 'static) {
        match self {
            Store::Cloud(cloud) => cloud.delete(name, done),
            #[cfg(test)]
            Store::Fake(fake, priority) => fake.delete(*priority, name, done),
        }
    }

    /// [`Cloud::query`].
    pub(crate) fn query(
        &self,
        kind: &str,
        keys: &[&str],
        done: impl FnOnce(Result<Vec<(String, Fields)>, CloudError>) + Send + 'static,
    ) {
        match self {
            Store::Cloud(cloud) => cloud.query(kind, keys, done),
            #[cfg(test)]
            Store::Fake(fake, priority) => fake.query(*priority, kind, done),
        }
    }

    /// [`Cloud::fetch`].
    pub(crate) fn fetch(
        &self,
        name: &str,
        keys: &[&str],
        done: impl FnOnce(Result<Option<Fields>, CloudError>) + Send + 'static,
    ) {
        self.fetch_all(&[name.to_owned()], keys, move |found| {
            done(found.map(|records| records.into_iter().next().map(|(_, fields)| fields)));
        });
    }

    /// [`Cloud::fetch_all`].
    pub(crate) fn fetch_all(
        &self,
        names: &[String],
        keys: &[&str],
        done: impl FnOnce(Result<Vec<(String, Fields)>, CloudError>) + Send + 'static,
    ) {
        match self {
            Store::Cloud(cloud) => cloud.fetch_all(names, keys, done),
            #[cfg(test)]
            Store::Fake(fake, priority) => fake.fetch_all(*priority, names, done),
        }
    }

    /// [`Cloud::subscribe`].
    pub(crate) fn subscribe(
        &self,
        id: &str,
        kind: &str,
        push: Push<'_>,
        done: impl FnOnce(Result<(), CloudError>) + Send + 'static,
    ) {
        match self {
            Store::Cloud(cloud) => cloud.subscribe(id, kind, push, done),
            #[cfg(test)]
            Store::Fake(fake, priority) => {
                let _ = push;
                fake.subscribe(*priority, id, kind, done);
            }
        }
    }
}
