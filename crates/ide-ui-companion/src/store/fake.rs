//! A database that keeps the requests it got and answers each at once from records the test put there.

use std::sync::{Arc, Mutex, MutexGuard};

use ide_cloud::{CloudError, Fields, Priority, Record};

use super::Store;

/// A request as the database got it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Call {
    pub(crate) op: &'static str,
    pub(crate) priority: Priority,
    /// The record type, for a save, a query or a subscription.
    pub(crate) kind: String,
    /// The record, or the subscription's id; empty for a query.
    pub(crate) name: String,
    pub(crate) fields: Fields,
}

#[derive(Default)]
struct Inner {
    calls: Vec<Call>,
    /// The records a query or a fetch finds: their type, name and fields.
    records: Vec<(String, String, Fields)>,
    refuse: Option<CloudError>,
}

#[derive(Default)]
pub(crate) struct Fake(Mutex<Inner>);

impl Fake {
    /// A new recorder and the store that writes to it with requests of [`Priority::Control`].
    pub(crate) fn store() -> (Arc<Fake>, Store) {
        let fake = Arc::new(Fake::default());
        (Arc::clone(&fake), Store::Fake(fake, Priority::Control))
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Puts record `name` of type `kind` with `fields` where queries and fetches find it.
    pub(crate) fn holds(&self, kind: &str, name: &str, fields: Fields) {
        self.inner().records.push((kind.to_owned(), name.to_owned(), fields));
    }

    /// Has every request from now on fail as CloudKit does with `code` and `why`, or go through again with `None`.
    pub(crate) fn refuse(&self, why: Option<(isize, &str)>) {
        self.inner().refuse = why.map(|(code, why)| CloudError::CloudKit {
            code,
            description: why.to_owned(),
        });
    }

    /// The requests so far, oldest first.
    pub(crate) fn calls(&self) -> Vec<Call> {
        self.inner().calls.clone()
    }

    /// The names of the requests of `op` so far, oldest first.
    pub(crate) fn names(&self, op: &str) -> Vec<String> {
        (self.calls().into_iter())
            .filter(|call| call.op == op)
            .map(|call| call.name)
            .collect()
    }

    /// The fields record `name` was last saved with.
    pub(crate) fn saved(&self, name: &str) -> Option<Fields> {
        (self.calls().into_iter().rev())
            .find(|call| call.op == "save" && call.name == name)
            .map(|call| call.fields)
    }

    fn note(
        &self,
        op: &'static str,
        priority: Priority,
        kind: &str,
        name: &str,
        fields: Fields,
    ) -> Result<(), CloudError> {
        let mut inner = self.inner();
        inner.calls.push(Call {
            op,
            priority,
            kind: kind.to_owned(),
            name: name.to_owned(),
            fields,
        });
        inner.refuse.clone().map_or(Ok(()), Err)
    }

    pub(super) fn save_all(
        &self,
        priority: Priority,
        records: &[Record<'_>],
        done: impl FnOnce(Result<(), CloudError>) + Send + 'static,
    ) {
        let mut result = Ok(());
        for (kind, name, fields) in records {
            let fields = fields.iter().map(|(key, value)| ((*key).to_owned(), value.clone()));
            result = self.note("save", priority, kind, name, fields.collect());
        }
        done(result);
    }

    pub(super) fn delete(
        &self,
        priority: Priority,
        name: &str,
        done: impl FnOnce(Result<(), CloudError>) + Send + 'static,
    ) {
        done(self.note("delete", priority, "", name, Fields::new()));
    }

    pub(super) fn query(
        &self,
        priority: Priority,
        kind: &str,
        done: impl FnOnce(Result<Vec<(String, Fields)>, CloudError>) + Send + 'static,
    ) {
        let result = self.note("query", priority, kind, "", Fields::new()).map(|()| {
            (self.inner().records.iter())
                .filter(|(of, _, _)| of == kind)
                .map(|(_, name, fields)| (name.clone(), fields.clone()))
                .collect()
        });
        done(result);
    }

    pub(super) fn fetch_all(
        &self,
        priority: Priority,
        names: &[String],
        done: impl FnOnce(Result<Vec<(String, Fields)>, CloudError>) + Send + 'static,
    ) {
        let result = self
            .note("fetch", priority, "", &names.join(" "), Fields::new())
            .map(|()| {
                (self.inner().records.iter())
                    .filter(|(_, name, _)| names.contains(name))
                    .map(|(_, name, fields)| (name.clone(), fields.clone()))
                    .collect()
            });
        done(result);
    }

    pub(super) fn subscribe(
        &self,
        priority: Priority,
        id: &str,
        kind: &str,
        done: impl FnOnce(Result<(), CloudError>) + Send + 'static,
    ) {
        done(self.note("subscribe", priority, kind, id, Fields::new()));
    }
}
