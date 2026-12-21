//! The test services of `[[gates.service]]` (E492), such as a database: containers the app starts for each gate command
//! and removes after it. The file names an image and never a command, since a command would run outside the gate
//! sandbox.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use toml_edit::{Item, TableLike};

use super::WorkflowErrorKind;
use super::read::{Reader, join};

/// A container the gate commands reach at a local port.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TestService {
    /// Its name in messages; the image when the file names none.
    pub name: String,
    pub image: String,
    /// The port it listens on inside the container.
    pub port: u16,
    /// The variable that gives gate commands the port on this host.
    pub variable: String,
    /// The container's environment.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// A shell command run inside the container that succeeds once the service takes work; without one, an open port
    /// counts.
    #[serde(default)]
    pub ready: Option<String>,
}

const PATH: &str = "gates.service";

pub(super) fn read(r: &mut Reader<'_>, gates: &dyn TableLike) -> Vec<TestService> {
    let mut services: Vec<TestService> = Vec::new();
    for item in r.tables(gates, "gates", "service") {
        let Some(table) = item.as_table_like() else { continue };
        r.known(table, PATH, &["name", "image", "port", "variable", "env", "ready"]);
        // An image that starts with a dash would reach docker as an option.
        let image = r
            .text(table, PATH, "image")
            .filter(|image| !image.trim().is_empty() && !image.starts_with('-'));
        let port = r.count(table, PATH, "port").and_then(|port| u16::try_from(port).ok());
        let variable = r.text(table, PATH, "variable");
        let mut missing = |key: &str| {
            let span = table.get(key).and_then(Item::span).or_else(|| item.span());
            r.error(&join(PATH, key), span, WorkflowErrorKind::Missing);
        };
        let (Some(image), Some(port @ 1..), Some(variable)) = (&image, port, &variable) else {
            for (key, there) in [
                ("image", image.is_some()),
                ("port", port.is_some_and(|port| port > 0)),
                ("variable", variable.is_some()),
            ] {
                if !there {
                    missing(key);
                }
            }
            continue;
        };
        let name = r.text(table, PATH, "name").unwrap_or_else(|| image.clone());
        let mut env = BTreeMap::new();
        if let Some(values) = r.table(table, PATH, "env") {
            for (key, _) in values.iter() {
                check_variable(r, &join("gates.service.env", key), values.get(key), key);
                if let Some(value) = r.text(values, "gates.service.env", key) {
                    env.insert(key.to_string(), value);
                }
            }
        }
        check_variable(r, &join(PATH, "variable"), table.get("variable"), variable);
        if services.iter().any(|s| s.name == name || s.variable == *variable) {
            r.error(
                &join(PATH, "name"),
                item.span(),
                WorkflowErrorKind::DuplicateGate { name: name.clone() },
            );
        }
        let ready = r.text(table, PATH, "ready").filter(|ready| !ready.trim().is_empty());
        services.push(TestService {
            name,
            image: image.clone(),
            port,
            variable: variable.clone(),
            env,
            ready,
        });
    }
    services
}

fn check_variable(r: &mut Reader<'_>, path: &str, item: Option<&Item>, name: &str) {
    if !super::is_variable_name(name) {
        r.error(
            path,
            item.and_then(Item::span),
            WorkflowErrorKind::BadVariableName { name: name.to_string() },
        );
    }
}
