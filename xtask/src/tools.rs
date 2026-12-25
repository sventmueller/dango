//! `cargo xtask tools`: which of the tools the app installs, each pinned in `crates/ide-tools`, and whether the pinned
//! Node.js have newer releases (R201). Run by hand, as it asks the network; the crate's README says how a pin moves.

use std::process::Command;

use ide_tools::{Origin, Pin, Tool, Upstream};
use serde_json::Value;

use crate::*;

/// The source that pins Node.js.
const NODE: &str = "crates/ide-net/src/node.rs";

/// Prints every pin that is behind its project's newest release; the error names those that could not be asked for.
pub(crate) fn tools(args: &[String]) -> Result<(), String> {
    flags(args, [])?;
    let node = pinned_node(&files::read_to_string(root().join(NODE))?)?;
    let (report, failed) = report(&mut System, &node);
    print!("{report}");
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!("no newest release known of: {}", failed.join(", ")))
    }
}

/// A line for each tool, and the names of those whose newest release could not be found.
fn report(sh: &mut dyn Shell, node: &str) -> (String, Vec<String>) {
    let mut lines = String::new();
    let mut failed = Vec::new();
    let mut add = |name: &str, pinned: &str, newest: Result<String, String>| {
        lines += &match newest {
            Ok(newest) if newest == pinned => format!("  {name} {pinned}\n"),
            Ok(newest) => format!("! {name} {pinned} -> {newest}\n"),
            Err(why) => {
                failed.push(name.to_string());
                format!("? {name} {pinned}: {why}\n")
            }
        };
    };
    for tool in Tool::ALL {
        let pin = tool.pin();
        add(pin.id, pin.version, newest(sh, pin));
        // The gems a gem needs are pinned beside it.
        if let Origin::Gems(gems) = &pin.origin {
            for gem in gems.iter().filter(|gem| gem.name != pin.id) {
                add(gem.name, gem.version, newest_of_major(sh, gem.name, gem.version));
            }
        }
    }
    add("node", node, newest_node(sh, node));
    (lines, failed)
}

/// The newest release of what `pin` installs, as its project announces it.
fn newest(sh: &mut dyn Shell, pin: &Pin) -> Result<String, String> {
    match (&pin.upstream, &pin.origin) {
        (Upstream::GitHub { repository, prefix }, _) => {
            let latest = format!("repos/{repository}/releases/latest");
            let tag = sh.stdout(Command::new("gh").args(["api", &latest, "--jq", ".tag_name"]))?;
            let tag = tag.trim();
            tag.strip_prefix(prefix)
                .map(str::to_string)
                .ok_or_else(|| format!("the tag {tag} does not start with {prefix}"))
        }
        (Upstream::Eclipse, _) => {
            let list = page(sh, "https://download.eclipse.org/jdtls/milestones/")?;
            newest_milestone(&list).ok_or_else(|| "the list of milestones names none".into())
        }
        (Upstream::Registry, Origin::Npm { package, .. }) => sh
            .stdout(Command::new("npm").args(["view", package, "version"]))
            .map(|version| version.trim().to_string()),
        (Upstream::Registry, Origin::Go { module, .. }) => {
            let answer = json(sh, &format!("https://proxy.golang.org/{module}/@latest"))?;
            text(&answer["Version"])
        }
        (Upstream::Registry, Origin::Gems(_)) => newest_gem(sh, pin.id),
        (Upstream::Registry, Origin::Nuget { package, .. }) => {
            let answer = json(
                sh,
                &format!("https://api.nuget.org/v3-flatcontainer/{package}/index.json"),
            )?;
            let versions = answer["versions"].as_array().into_iter().flatten();
            versions
                .filter_map(Value::as_str)
                .rfind(|version| !version.contains('-'))
                .map(str::to_string)
                .ok_or_else(|| "no released version".into())
        }
        (Upstream::Registry, Origin::Archive { .. } | Origin::Source(_)) => {
            Err("no registry has a file of a release".into())
        }
    }
}

fn newest_gem(sh: &mut dyn Shell, name: &str) -> Result<String, String> {
    text(&json(sh, &format!("https://rubygems.org/api/v1/gems/{name}.json"))?["version"])
}

/// The newest release of the gem `name` with the major version of `pinned`; the gem that needs it takes no later one.
fn newest_of_major(sh: &mut dyn Shell, name: &str, pinned: &str) -> Result<String, String> {
    let releases = json(sh, &format!("https://rubygems.org/api/v1/versions/{name}.json"))?;
    let major = pinned.split('.').next();
    releases
        .as_array()
        .into_iter()
        .flatten()
        .filter(|release| release["prerelease"] == false)
        .filter_map(|release| release["number"].as_str())
        .filter(|version| version.split('.').next() == major)
        .filter_map(|version| Some((numbers(version)?, version)))
        .max()
        .map(|(_, version)| version.to_string())
        .ok_or_else(|| "no released version".into())
}

/// The numbers of a version made of nothing else.
fn numbers(version: &str) -> Option<Vec<u32>> {
    version.split('.').map(|part| part.parse().ok()).collect()
}

/// The newest release of the major version of Node.js that `pinned` has.
fn newest_node(sh: &mut dyn Shell, pinned: &str) -> Result<String, String> {
    let major = pinned.split('.').next().unwrap_or(pinned);
    let releases = json(sh, "https://nodejs.org/dist/index.json")?;
    let of_major = |version: &&str| version.split('.').next() == Some(major);
    releases
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|release| release["version"].as_str())
        .find(of_major)
        .map(str::to_string)
        .ok_or_else(|| format!("no release of {major}"))
}

/// The version of Node.js the source text `node` pins.
fn pinned_node(node: &str) -> Result<String, String> {
    node.lines()
        .find_map(|line| line.strip_prefix("pub const VERSION: &str = \"")?.strip_suffix("\";"))
        .map(str::to_string)
        .ok_or_else(|| format!("{NODE} names no VERSION"))
}

/// The highest version among the folders the list of milestones links to.
fn newest_milestone(list: &str) -> Option<String> {
    list.split(['/', '"', '\'', '<', '>'])
        .filter(|part| part.split('.').count() == 3)
        .filter_map(|part| Some((numbers(part)?, part)))
        .max()
        .map(|(_, version)| version.to_string())
}

fn text(value: &Value) -> Result<String, String> {
    value
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| "the answer names no version".into())
}

fn page(sh: &mut dyn Shell, url: &str) -> Result<String, String> {
    sh.stdout(Command::new("curl").args(["-fsSL", "--max-time", "60", url]))
}

fn json(sh: &mut dyn Shell, url: &str) -> Result<Value, String> {
    serde_json::from_str(&page(sh, url)?).map_err(|error| format!("{url}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::fake::Fake;

    #[test]
    fn each_pin_is_compared_with_the_newest_release_where_its_project_announces_it() {
        let mut sh = Fake::new(|_: &Command, line: &str| {
            let answer = if line.contains("repos/tamasfe/taplo/") {
                "99.0.0\n"
            } else if line.contains("repos/astral-sh/ruff/") {
                return (1, String::new());
            } else if line.starts_with("npm view oxlint ") {
                "99.1.0\n"
            } else if line.contains("proxy.golang.org") {
                r#"{"Version":"v99.2.0"}"#
            } else if line.contains("rubygems.org/api/v1/versions/") {
                r#"[{"number":"99.0.0","prerelease":false},{"number":"1.99.0.rc","prerelease":true},
                    {"number":"1.9.9","prerelease":false},{"number":"1.98.0","prerelease":false}]"#
            } else if line.contains("rubygems.org") {
                r#"{"version":"99.3.0"}"#
            } else if line.contains("nuget.org") {
                r#"{"versions":["1.0.0","99.4.0","99.5.0-beta"]}"#
            } else if line.contains("eclipse.org") {
                "<a href='/jdtls/milestones/1.9.0'>1.9.0</a><a href='/jdtls/milestones/99.6.0'>99.6.0</a>"
            } else if line.contains("nodejs.org") {
                r#"[{"version":"v27.1.0"},{"version":"v26.99.0"},{"version":"v26.1.0"}]"#
            } else {
                "unlike-any-pin"
            };
            (0, answer.into())
        });
        let (report, failed) = report(&mut sh, "v26.1.0");
        for newer in ["99.0.0", "99.1.0", "v99.2.0", "99.3.0", "99.4.0", "99.6.0", "v26.99.0"] {
            assert!(report.contains(&format!(" -> {newer}\n")), "{newer}: {report}");
        }
        assert!(
            report.contains("! logger 1.7.0 -> 1.98.0\n"),
            "within its major version: {report}"
        );
        assert!(failed.contains(&"ruff".to_string()), "{failed:?}");
        assert!(
            report.lines().all(|line| ["! ", "? "].contains(&&line[..2])),
            "{report}"
        );
    }

    #[test]
    fn a_pin_at_the_newest_release_is_no_news() {
        let version = Tool::Oxlint.pin().version;
        let mut sh = Fake::new(move |_: &Command, _: &str| (0, format!("{version}\n")));
        assert_eq!(newest(&mut sh, Tool::Oxlint.pin()), Ok(version.to_string()));
        assert_eq!(sh.commands, ["npm view oxlint version"]);
    }

    #[test]
    fn the_pinned_node_is_read_from_its_source() {
        let source = files::read_to_string(root().join(NODE)).unwrap();
        assert!(pinned_node(&source).unwrap().starts_with('v'));
        assert!(pinned_node("").is_err());
    }
}
