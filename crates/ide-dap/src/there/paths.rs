//! The paths of a session whose adapter runs on a server (E216): a source the session names goes out as the file
//! there that its file of the copy stands for, and a source the adapter names comes in as the file of the copy, so
//! that a breakpoint set in the editor hits there and a stop there shows in the editor. A path outside the folder
//! there, such as of the standard library, stays as the adapter wrote it.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::There;

/// Translates the sources in the arguments of a request to the adapter into paths there.
pub(crate) fn outgoing(there: &dyn There, arguments: &mut Value) {
    walk(arguments, &|path| there.there(path));
}

/// Translates the sources in a message of the adapter into paths of the copy.
pub(crate) fn incoming(there: &dyn There, body: &mut Value) {
    walk(body, &|path| there.here(path));
}

fn walk(value: &mut Value, map: &dyn Fn(&Path) -> Option<PathBuf>) {
    match value {
        Value::Object(object) => {
            for (key, inner) in object.iter_mut() {
                match (key.as_str(), &mut *inner) {
                    ("source", Value::Object(_)) => translate(inner, map),
                    ("sources", Value::Array(list)) => list.iter_mut().for_each(|source| translate(source, map)),
                    _ => {}
                }
                walk(inner, map);
            }
        }
        Value::Array(list) => list.iter_mut().for_each(|item| walk(item, map)),
        _ => {}
    }
}

/// Translates the `path` of one source.
fn translate(source: &mut Value, map: &dyn Fn(&Path) -> Option<PathBuf>) {
    let Some(Value::String(path)) = source.get_mut("path") else {
        return;
    };
    if let Some(mapped) = map(Path::new(path.as_str())) {
        *path = mapped.to_string_lossy().into_owned();
    }
}
