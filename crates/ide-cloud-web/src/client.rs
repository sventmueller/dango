//! The requests of the web services on the private database's default zone: `records/query`, `records/lookup` and
//! `records/modify`, each paced by its [`Priority`] and sent with the token the last answer returned; a lookup also
//! downloads the files of the asset fields it names, from the URL the answer gives for each.

use std::sync::atomic::{AtomicU64, Ordering};

use ide_cloud::gate::Failure;
use ide_cloud::{Priority, Stats, Value};
use serde_json::{Value as Json, json};

use crate::pace::Pacer;
use crate::token::{Pairing, TokenFile, now_ms};
use crate::transport::{Transport, https};
use crate::wire::{Found, Refusal, asset_urls, code_of_status, encode, fields_json, record_of, rotated};
use crate::{API_BASE, container};

/// The most records one request names, below the web services' limit.
const BATCH: usize = 200;
/// The most pages of one query, so a type that grew without bound cannot hold the server.
const PAGES: usize = 20;
/// How long saves go plainly after the container refused an encrypted twin, as one whose schema lacks it does.
const PLAIN_FOR_MS: u64 = 60 * 60 * 1000;
/// The largest asset a lookup downloads, far above an image a prompt carries.
const ASSET_LIMIT: u64 = 64 * 1024 * 1024;

/// Why a request did not go through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// No Mac handed the server a token CloudKit still takes; nothing went out.
    Unpaired,
    /// CloudKit no longer takes the token, which is now marked stale until a Mac pairs again.
    Auth(String),
    /// The request failed otherwise, as the text says.
    Failed(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unpaired => f.write_str("no web auth token; a Mac has to pair"),
            Error::Auth(why) => write!(f, "the web auth token is no longer taken: {why}"),
            Error::Failed(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for Error {}

/// A record to save: its type, its name and the fields to write, keys not given keeping their values.
pub type Save = (String, String, Vec<(String, Value)>);

/// The private database of one container, reached through the web services with the token of a [`TokenFile`].
pub struct WebCloud {
    transport: Box<dyn Transport>,
    base: String,
    container: String,
    tokens: TokenFile,
    pacer: Pacer,
    /// Until when saves go plainly, in milliseconds since 1970.
    plain_until: AtomicU64,
    /// How many assets were downloaded, which names each copy.
    downloads: AtomicU64,
}

impl std::fmt::Debug for WebCloud {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebCloud")
            .field("base", &self.base)
            .field("container", &self.container)
            .finish_non_exhaustive()
    }
}

impl WebCloud {
    /// The compiled-in container over HTTPS, with the token in `tokens`.
    pub fn new(tokens: TokenFile) -> WebCloud {
        WebCloud::with_transport(Box::new(https()), API_BASE, &container(), tokens)
    }

    /// Container `container` at `base`, such as a test's server, through `transport`.
    pub fn with_transport(transport: Box<dyn Transport>, base: &str, container: &str, tokens: TokenFile) -> WebCloud {
        WebCloud {
            transport,
            base: base.trim_end_matches('/').to_owned(),
            container: container.to_owned(),
            tokens,
            pacer: Pacer::default(),
            plain_until: AtomicU64::new(0),
            downloads: AtomicU64::new(0),
        }
    }

    /// Where the pairing stands.
    pub fn pairing(&self) -> Pairing {
        self.tokens.pairing()
    }

    /// What the requests did so far, by priority.
    pub fn stats(&self) -> Stats {
        self.pacer.stats()
    }

    /// Every record of type `kind`, with the fields `keys`, all of them when `keys` is empty; the type's record names
    /// must be queryable in the schema.
    pub fn query(&self, priority: Priority, kind: &str, keys: &[&str]) -> Result<Vec<Found>, Error> {
        let mut found = Vec::new();
        let mut marker: Option<String> = None;
        for _ in 0..PAGES {
            let mut body = json!({
                "zoneID": { "zoneName": "_defaultZone" },
                "query": { "recordType": kind },
                "resultsLimit": BATCH,
            });
            with_keys(&mut body, keys);
            if let Some(marker) = &marker {
                body["continuationMarker"] = json!(marker);
            }
            let answer = self.send(priority, "records/query", &body)?;
            let page = records(&answer, false)?;
            self.pacer.count(priority, |counts| counts.fetched += page.len() as u64);
            found.extend(page);
            marker = answer
                .get("continuationMarker")
                .and_then(Json::as_str)
                .map(str::to_owned);
            if marker.is_none() {
                break;
            }
        }
        Ok(found)
    }

    /// The records of `names` that exist, with the fields `keys`; unlike a query it sees a record once it is saved.
    /// An asset field among `keys` is downloaded into a copy in the temporary folder, read as [`Value::Asset`] for the
    /// caller to delete, as `ide_cloud::take_asset` does; one that does not download is left out.
    pub fn lookup(&self, priority: Priority, names: &[String], keys: &[&str]) -> Result<Vec<Found>, Error> {
        let mut found = Vec::new();
        for chunk in names.chunks(BATCH) {
            let mut body = json!({
                "zoneID": { "zoneName": "_defaultZone" },
                "records": chunk.iter().map(|name| json!({ "recordName": name })).collect::<Vec<_>>(),
            });
            with_keys(&mut body, keys);
            let answer = self.send(priority, "records/lookup", &body)?;
            let mut page = records(&answer, true)?;
            self.pacer.count(priority, |counts| counts.fetched += page.len() as u64);
            self.download_assets(&answer, keys, &mut page);
            found.extend(page);
        }
        Ok(found)
    }

    /// Adds the files of the asset fields `keys` names to the records of `page`, which `answer` holds.
    fn download_assets(&self, answer: &Json, keys: &[&str], page: &mut [Found]) {
        let dictionaries = answer.get("records").and_then(Json::as_array).into_iter().flatten();
        for dictionary in dictionaries {
            let name = dictionary.get("recordName").and_then(Json::as_str).unwrap_or_default();
            let Some(record) = page.iter_mut().find(|record| record.name == name) else {
                continue;
            };
            for (key, url) in asset_urls(dictionary) {
                if !keys.is_empty() && !keys.contains(&key.as_str()) {
                    continue;
                }
                match self.download(&url) {
                    Ok(path) => record.fields.push((key, Value::Asset(path))),
                    Err(error) => eprintln!("ide-cloud-web: the asset {key} of {name} was not downloaded: {error}"),
                }
            }
        }
    }

    /// Downloads the file at `url` into a copy of its own in the temporary folder.
    fn download(&self, url: &str) -> std::io::Result<std::path::PathBuf> {
        let answer = self.transport.get(url, ASSET_LIMIT)?;
        if !(200..300).contains(&answer.status) {
            return Err(std::io::Error::other(format!("status {}", answer.status)));
        }
        let number = self.downloads.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("ckasset-web-{}-{number}", std::process::id()));
        std::fs::write(&path, &answer.body)?;
        Ok(path)
    }

    /// Saves each record of `records`, creating it or overwriting the fields given; one the container refused for an
    /// encrypted twin goes again plainly.
    pub fn save_all(&self, priority: Priority, records: &[Save]) -> Result<(), Error> {
        for chunk in records.chunks(BATCH) {
            let seal = now_ms() >= self.plain_until.load(Ordering::Relaxed);
            match self.save_chunk(priority, chunk, seal) {
                Err(Refused::Twin) if seal => {
                    self.plain_until
                        .store(now_ms().saturating_add(PLAIN_FOR_MS), Ordering::Relaxed);
                    self.save_chunk(priority, chunk, false).map_err(Refused::into_error)?;
                }
                done => done.map_err(Refused::into_error)?,
            }
        }
        Ok(())
    }

    fn save_chunk(&self, priority: Priority, chunk: &[Save], seal: bool) -> Result<(), Refused> {
        let operations: Vec<Json> = chunk
            .iter()
            .map(|(kind, name, fields)| {
                json!({
                    "operationType": "forceUpdate",
                    "record": { "recordName": name, "recordType": kind, "fields": fields_json(fields, seal) },
                })
            })
            .collect();
        let body = json!({ "zoneID": { "zoneName": "_defaultZone" }, "atomic": false, "operations": operations });
        let answer = self.send(priority, "records/modify", &body).map_err(Refused::Error)?;
        let sealed = chunk
            .iter()
            .any(|(_, _, fields)| fields.iter().any(|(_, value)| value.is_sealed()));
        if let Some(refusal) = refusals(&answer).into_iter().next() {
            if seal && sealed && refusal.is_bad_request() {
                return Err(Refused::Twin);
            }
            return Err(Refused::Error(Error::Failed(refusal.text())));
        }
        let bytes: u64 = chunk
            .iter()
            .flat_map(|(_, _, fields)| fields)
            .map(|(_, value)| text_bytes(value))
            .sum();
        self.pacer.count(priority, |counts| {
            counts.saved += chunk.len() as u64;
            counts.bytes_saved = counts.bytes_saved.saturating_add(bytes);
        });
        Ok(())
    }

    /// Deletes the records of `names`; one that does not exist counts as deleted.
    pub fn delete_all(&self, priority: Priority, names: &[String]) -> Result<(), Error> {
        for chunk in names.chunks(BATCH) {
            let operations: Vec<Json> = chunk
                .iter()
                .map(|name| json!({ "operationType": "forceDelete", "record": { "recordName": name } }))
                .collect();
            let body = json!({ "zoneID": { "zoneName": "_defaultZone" }, "atomic": false, "operations": operations });
            let answer = self.send(priority, "records/modify", &body)?;
            if let Some(refusal) = refusals(&answer).into_iter().find(|refusal| !refusal.is_missing()) {
                return Err(Error::Failed(refusal.text()));
            }
        }
        Ok(())
    }

    /// Posts `body` to `operation` once its priority's turn came, keeps the token the answer returns, and marks the
    /// token stale when CloudKit no longer takes it.
    fn send(&self, priority: Priority, operation: &str, body: &Json) -> Result<Json, Error> {
        if self.tokens.current().is_none() {
            return Err(Error::Unpaired);
        }
        self.pacer.run(priority, || {
            let Some(stored) = self.tokens.current() else {
                return (Err(Error::Unpaired), None);
            };
            let url = format!(
                "{}/database/1/{}/{}/private/{operation}?ckAPIToken={}&ckWebAuthToken={}",
                self.base,
                self.container,
                stored.environment.name(),
                encode(&crate::api_token(stored.environment)),
                encode(&stored.token),
            );
            let bytes = serde_json::to_vec(body).unwrap_or_default();
            let answer = match self.transport.post(&url, &bytes) {
                Ok(answer) => answer,
                Err(error) => return (Err(Error::Failed(error.to_string())), Some(Failure::Offline(None))),
            };
            let json: Json = serde_json::from_slice(&answer.body).unwrap_or(Json::Null);
            if let Some(next) = rotated(&answer.headers, &json)
                && next != stored.token
                && let Err(error) = self.tokens.rotate(stored.paired, &next)
            {
                eprintln!("ide-cloud-web: the next web auth token was not stored: {error}");
            }
            if (200..300).contains(&answer.status) {
                let worst = refusals(&json)
                    .iter()
                    .map(Refusal::failure)
                    .reduce(Failure::or)
                    .filter(|failure| *failure != Failure::Other);
                return (Ok(json), worst);
            }
            let refusal = Refusal::of(&json).unwrap_or_else(|| Refusal {
                code: code_of_status(answer.status).to_owned(),
                reason: format!("status {}", answer.status),
                retry_after: None,
            });
            if refusal.is_web_access_off() {
                let _ = self.tokens.mark_stale(stored.paired, crate::WEB_ACCESS_OFF);
                return (Err(Error::Auth(refusal.text())), Some(Failure::Other));
            }
            if refusal.is_auth() {
                let _ = self.tokens.mark_stale(stored.paired, &refusal.text());
                return (Err(Error::Auth(refusal.text())), Some(Failure::Other));
            }
            (Err(Error::Failed(refusal.text())), Some(refusal.failure()))
        })
    }
}

/// Why a save of a chunk failed.
enum Refused {
    /// The container refused a field while encrypted twins went out.
    Twin,
    Error(Error),
}

impl Refused {
    fn into_error(self) -> Error {
        match self {
            Refused::Twin => Error::Failed("the container refused an encrypted field".to_owned()),
            Refused::Error(error) => error,
        }
    }
}

fn with_keys(body: &mut Json, keys: &[&str]) {
    if !keys.is_empty() {
        body["desiredKeys"] = json!(keys);
    }
}

/// The records of an answer; with `missing_ok` a record that does not exist is left out, any other refusal fails.
fn records(answer: &Json, missing_ok: bool) -> Result<Vec<Found>, Error> {
    let mut found = Vec::new();
    for record in answer.get("records").and_then(Json::as_array).into_iter().flatten() {
        match record_of(record) {
            Ok(record) => found.push(record),
            Err(refusal) if missing_ok && refusal.is_missing() => {}
            Err(refusal) => return Err(Error::Failed(refusal.text())),
        }
    }
    Ok(found)
}

/// The refusals of the records of an answer.
fn refusals(answer: &Json) -> Vec<Refusal> {
    (answer.get("records").and_then(Json::as_array).into_iter().flatten())
        .filter_map(Refusal::of)
        .collect()
}

fn text_bytes(value: &Value) -> u64 {
    value.text().map_or(0, |text| text.len() as u64)
}
