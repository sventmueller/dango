//! The JSON of the web services: record dictionaries with typed fields, encrypted twins with `isEncrypted`, error
//! dictionaries with `serverErrorCode`, and the token that comes back with an answer.

use ide_cloud::gate::Failure;
use ide_cloud::{Fields, SEALED, Value};
use serde_json::{Map, Value as Json, json};

/// A record as an answer holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// Its name in the default zone.
    pub name: String,
    /// Its type.
    pub kind: String,
    /// When it was last written, in seconds since 1970, if the answer said.
    pub modified: Option<f64>,
    /// Its numbers and texts; a field whose encrypted twin holds a text is that text as a sealed [`Value::Private`].
    pub fields: Fields,
}

/// What the web services said about a request or one of its records.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Refusal {
    pub(crate) code: String,
    pub(crate) reason: String,
    /// The seconds to wait, if the answer said.
    pub(crate) retry_after: Option<f64>,
}

impl Refusal {
    /// The refusal an error dictionary describes, `None` for a dictionary without an error code.
    pub(crate) fn of(json: &Json) -> Option<Refusal> {
        let code = json.get("serverErrorCode")?.as_str()?.to_owned();
        Some(Refusal {
            code,
            reason: json.get("reason").and_then(Json::as_str).unwrap_or_default().to_owned(),
            retry_after: json.get("retryAfter").and_then(Json::as_f64),
        })
    }

    /// Whether the user's token is no longer taken, so only a new pairing helps.
    pub(crate) fn is_auth(&self) -> bool {
        matches!(self.code.as_str(), "AUTHENTICATION_REQUIRED" | "AUTHENTICATION_FAILED")
    }

    /// Whether the account keeps its private database off the web, which CloudKit says with a 403 and this reason.
    pub(crate) fn is_web_access_off(&self) -> bool {
        self.code == "ACCESS_DENIED" && self.reason.contains("private db access disabled")
    }

    pub(crate) fn is_missing(&self) -> bool {
        self.code == "NOT_FOUND"
    }

    /// Whether the container refused a field, as a schema without an encrypted twin does.
    pub(crate) fn is_bad_request(&self) -> bool {
        self.code == "BAD_REQUEST"
    }

    /// How long the next requests wait after this refusal.
    pub(crate) fn failure(&self) -> Failure {
        match self.code.as_str() {
            "THROTTLED" | "TRY_AGAIN_LATER" | "INTERNAL_ERROR" => Failure::Busy(self.retry_after),
            _ if self.retry_after.is_some() => Failure::Busy(self.retry_after),
            _ => Failure::Other,
        }
    }

    pub(crate) fn text(&self) -> String {
        if self.reason.is_empty() {
            self.code.clone()
        } else {
            format!("{} ({})", self.reason, self.code)
        }
    }
}

/// The error code a status stands for when the body names none, after the web services' table of error codes.
pub(crate) fn code_of_status(status: u16) -> &'static str {
    match status {
        401 => "AUTHENTICATION_FAILED",
        403 => "ACCESS_DENIED",
        404 => "NOT_FOUND",
        409 => "CONFLICT",
        412 => "VALIDATING_REFERENCE_ERROR",
        413 => "QUOTA_EXCEEDED",
        421 => "AUTHENTICATION_REQUIRED",
        429 => "THROTTLED",
        503 => "TRY_AGAIN_LATER",
        500..=599 => "INTERNAL_ERROR",
        _ => "BAD_REQUEST",
    }
}

/// `token` for a URL's query: every byte but the unreserved ones percent-encoded, which covers the `+`, `/` and `=`
/// the web services name.
pub(crate) fn encode(token: &str) -> String {
    let mut out = String::with_capacity(token.len());
    for byte in token.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The web auth token an answer carries for the next request, read where CloudKit JS reads it (`getCKSession`): the
/// web-auth-token header, else the session header, else `ckWebAuthToken` in the body.
pub(crate) fn rotated(headers: &[(String, String)], body: &Json) -> Option<String> {
    let header = |wanted: &str| {
        headers
            .iter()
            .find(|(name, value)| name.eq_ignore_ascii_case(wanted) && !value.trim().is_empty())
            .map(|(_, value)| value.trim().to_owned())
    };
    header("x-apple-cloudkit-web-auth-token")
        .or_else(|| header("x-apple-cloudkit-session"))
        .or_else(|| body.get("ckWebAuthToken")?.as_str().map(str::to_owned))
        .filter(|token| !token.is_empty())
}

/// The `fields` dictionary of a record to save: a sealed [`Value::Private`] goes into its twin with `isEncrypted`
/// while `seal` holds; files are left out, as the server saves none.
pub(crate) fn fields_json(fields: &[(String, Value)], seal: bool) -> Map<String, Json> {
    let mut out = Map::new();
    for (key, value) in fields {
        match value {
            Value::Number(number) => {
                out.insert(key.clone(), json!({ "value": number, "type": "DOUBLE" }));
            }
            Value::Text(text) | Value::Private { text, sealed: false } => {
                out.insert(key.clone(), json!({ "value": text, "type": "STRING" }));
            }
            Value::Private { text, sealed: true } if seal => {
                let twin = format!("{key}{SEALED}");
                out.insert(twin, json!({ "value": text, "type": "STRING", "isEncrypted": true }));
            }
            Value::Private { text, sealed: true } => {
                out.insert(key.clone(), json!({ "value": text, "type": "STRING" }));
            }
            Value::Asset(_) => {}
        }
    }
    out
}

/// The record a record dictionary describes, or the refusal of an error dictionary in its place.
pub(crate) fn record_of(json: &Json) -> Result<Found, Refusal> {
    if let Some(refusal) = Refusal::of(json) {
        return Err(refusal);
    }
    let text = |key: &str| json.get(key).and_then(Json::as_str).unwrap_or_default().to_owned();
    let modified = json
        .get("modified")
        .and_then(|modified| modified.get("timestamp"))
        .and_then(Json::as_f64)
        .map(|ms| ms / 1000.0);
    Ok(Found {
        name: text("recordName"),
        kind: text("recordType"),
        modified,
        fields: json
            .get("fields")
            .and_then(Json::as_object)
            .map(fields_of)
            .unwrap_or_default(),
    })
}

/// The download URLs of the asset fields of a record dictionary, by field; the web services name the file in a URL
/// with the placeholder `${f}`.
pub(crate) fn asset_urls(json: &Json) -> Vec<(String, String)> {
    (json.get("fields").and_then(Json::as_object).into_iter().flatten())
        .filter_map(|(key, field)| {
            let url = field.get("value")?.get("downloadURL")?.as_str()?;
            Some((key.clone(), url.replace("${f}", "asset")))
        })
        .collect()
}

fn fields_of(fields: &Map<String, Json>) -> Fields {
    let mut plain: Fields = Vec::new();
    let mut sealed: Fields = Vec::new();
    for (key, field) in fields {
        let value = field.get("value").unwrap_or(&Json::Null);
        match (key.strip_suffix(SEALED), value) {
            (Some(key), Json::String(text)) => sealed.push((
                key.to_owned(),
                Value::Private {
                    text: text.clone(),
                    sealed: true,
                },
            )),
            (None, Json::String(text)) => plain.push((key.clone(), Value::Text(text.clone()))),
            (None, Json::Number(number)) => {
                plain.extend(number.as_f64().map(|number| (key.clone(), Value::Number(number))));
            }
            _ => {}
        }
    }
    plain.retain(|(key, _)| !sealed.iter().any(|(twin, _)| twin == key));
    plain.extend(sealed);
    plain.sort_by(|(a, _), (b, _)| a.cmp(b));
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_encoded_for_a_query() {
        assert_eq!(encode("a+b/c=="), "a%2Bb%2Fc%3D%3D");
        assert_eq!(encode("plain_token-1.2~"), "plain_token-1.2~");
        assert_eq!(encode("x y"), "x%20y");
    }

    #[test]
    fn a_rotated_token_is_found_in_a_header_or_the_body() {
        let headers = vec![("x-apple-cloudkit-web-auth-token".to_owned(), "next".to_owned())];
        assert_eq!(rotated(&headers, &Json::Null).as_deref(), Some("next"));
        let session = vec![("X-Apple-CloudKit-Session".to_owned(), "kept".to_owned())];
        assert_eq!(rotated(&session, &Json::Null).as_deref(), Some("kept"));
        let body = json!({ "ckWebAuthToken": "from-body", "records": [] });
        assert_eq!(rotated(&[], &body).as_deref(), Some("from-body"));
        assert_eq!(rotated(&[], &json!({ "ckWebAuthToken": "" })), None);
        assert_eq!(rotated(&[("content-type".into(), "json".into())], &json!({})), None);
    }

    #[test]
    fn sealed_texts_go_into_their_encrypted_twin_unless_twins_are_refused() {
        let fields = vec![
            (
                "command".to_owned(),
                Value::Private {
                    text: "x".into(),
                    sealed: true,
                },
            ),
            ("seen".to_owned(), Value::Number(5.0)),
            ("note".to_owned(), Value::Text("n".into())),
            ("file".to_owned(), Value::Asset("/tmp/f".into())),
        ];
        let sealed = Json::Object(fields_json(&fields, true));
        assert_eq!(
            sealed,
            json!({
                "commandSealed": { "value": "x", "type": "STRING", "isEncrypted": true },
                "seen": { "value": 5.0, "type": "DOUBLE" },
                "note": { "value": "n", "type": "STRING" },
            })
        );
        let plain = fields_json(&fields, false);
        assert_eq!(plain.get("command"), Some(&json!({ "value": "x", "type": "STRING" })));
    }

    #[test]
    fn a_record_reads_its_twin_before_its_plain_field() {
        let record = json!({
            "recordName": "cmd-1",
            "recordType": "Command",
            "modified": { "timestamp": 1_700_000_000_500_u64, "userRecordName": "_x" },
            "fields": {
                "command": { "value": "old", "type": "STRING" },
                "commandSealed": { "value": "new", "type": "STRING", "isEncrypted": true },
                "seen": { "value": 3, "type": "DOUBLE" },
                "image0": { "value": { "downloadURL": "https://x" }, "type": "ASSETID" },
            }
        });
        let found = record_of(&record).unwrap();
        assert_eq!((found.name.as_str(), found.kind.as_str()), ("cmd-1", "Command"));
        assert_eq!(found.modified, Some(1_700_000_000.5));
        assert_eq!(
            found.fields,
            vec![
                (
                    "command".to_owned(),
                    Value::Private {
                        text: "new".into(),
                        sealed: true
                    }
                ),
                ("seen".to_owned(), Value::Number(3.0)),
            ]
        );
    }

    #[test]
    fn an_asset_field_names_where_its_file_is_downloaded() {
        let record = json!({
            "recordName": "cmd-1",
            "fields": {
                "image0": { "value": { "downloadURL": "https://cvws.icloud-content.com/x/${f}", "size": 4 }, "type": "ASSETID" },
                "seen": { "value": 3, "type": "DOUBLE" },
            }
        });
        assert_eq!(
            asset_urls(&record),
            vec![(
                "image0".to_owned(),
                "https://cvws.icloud-content.com/x/asset".to_owned()
            )]
        );
        assert!(asset_urls(&json!({ "recordName": "r" })).is_empty());
    }

    #[test]
    fn error_dictionaries_tell_how_long_to_wait() {
        let throttled = record_of(&json!({ "serverErrorCode": "THROTTLED", "retryAfter": 4 })).unwrap_err();
        assert_eq!(throttled.failure(), Failure::Busy(Some(4.0)));
        let auth = Refusal::of(&json!({ "serverErrorCode": "AUTHENTICATION_REQUIRED", "reason": "r" })).unwrap();
        assert!(auth.is_auth());
        assert_eq!(auth.failure(), Failure::Other);
        assert_eq!(auth.text(), "r (AUTHENTICATION_REQUIRED)");
        assert_eq!(code_of_status(421), "AUTHENTICATION_REQUIRED");
        let off =
            json!({ "serverErrorCode": "ACCESS_DENIED", "reason": "private db access disabled for this account" });
        assert!(Refusal::of(&off).unwrap().is_web_access_off());
        assert!(!auth.is_web_access_off());
        assert_eq!(code_of_status(502), "INTERNAL_ERROR");
    }
}
