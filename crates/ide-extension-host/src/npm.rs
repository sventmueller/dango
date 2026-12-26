//! npm packages for an extension. npm runs in a folder of the app's own, since a `.npmrc` or `package.json` the
//! extension wrote could name other packages and registries than the user allowed; what it installs is then copied into
//! the work folder. Scripts of packages do not run (E551).

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use ide_core::Cancel;
use ide_extension_wire::FileError;
use ide_net::node::Node;
use ide_process::complete::{Limits, Run};
use ide_process::{Kind, Supervisor};

use crate::error::Reason;
use crate::fetch::Fetch;
use crate::folder::Folder;

/// The registry packages come from; the right to a package covers it.
pub(crate) const REGISTRY: &str = "registry.npmjs.org";

const MODULES: &str = "node_modules";

/// How long npm may take.
const TIME: Duration = Duration::from_secs(10 * 60);

/// `package` if it is the name of a package: npm would take an address or a folder as well.
pub(crate) fn checked(package: &str) -> Result<&str, Reason> {
    let fits = |part: &str| {
        !part.is_empty()
            && !part.starts_with(['.', '-', '_'])
            && part.chars().all(|c| c.is_ascii_alphanumeric() || "-._~".contains(c))
    };
    let fine = package.len() <= 214
        && match package.strip_prefix('@') {
            Some(scoped) => scoped
                .split_once('/')
                .is_some_and(|(scope, name)| fits(scope) && fits(name)),
            None => fits(package),
        };
    if fine {
        Ok(package)
    } else {
        Err(Reason(format!("{package:?} is no name of an npm package")))
    }
}

/// `version` if it is a version or a tag of a package, and no range, address or alias.
fn checked_version(version: &str) -> Result<&str, Reason> {
    let fits = |c: char| c.is_ascii_alphanumeric() || "-.+".contains(c);
    if version.starts_with(|c: char| c.is_ascii_alphanumeric()) && version.len() <= 100 && version.chars().all(fits) {
        Ok(version)
    } else {
        Err(Reason(format!("{version:?} is no version of an npm package")))
    }
}

pub(crate) fn latest(fetch: &Fetch, package: &str) -> Result<String, Reason> {
    let name = checked(package)?.replace('/', "%2F");
    let found = fetch.json(&format!("https://{REGISTRY}/{name}/latest"))?;
    let version = found.get("version").and_then(serde_json::Value::as_str);
    version
        .map(str::to_string)
        .ok_or_else(|| Reason(format!("the registry names no version of {package}")))
}

/// The version of `package` in the work folder.
pub(crate) fn installed(folder: &Folder, package: &str) -> Result<Option<String>, Reason> {
    let path = format!("{MODULES}/{}/package.json", checked(package)?);
    let bytes = match folder.read_file(&path) {
        Ok(bytes) => bytes,
        Err(FileError::Missing) => return Ok(None),
        Err(error) => return Err(Reason(format!("{path} cannot be read: {error:?}"))),
    };
    let found: serde_json::Value = serde_json::from_slice(&bytes).map_err(Reason::of)?;
    Ok(found
        .get("version")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string))
}

/// Installs `package` with those installed before into `staging`, and copies them all into the work folder.
pub(crate) fn install(
    cancel: &Cancel,
    supervisor: &Supervisor,
    node: &Node,
    env: &[(String, String)],
    staging: &Path,
    folder: &Folder,
    (package, version): (&str, &str),
) -> Result<(), Reason> {
    let wanted = format!("{}@{}", checked(package)?, checked_version(version)?);
    let npm = node.npm.as_ref().ok_or("there is no npm beside node")?;
    fs::create_dir_all(staging)?;
    let run = Run {
        supervisor,
        limits: Limits::new(TIME),
        cancel: Some(cancel),
    };
    let start = |program: &Path, args: &[&str]| {
        let mut command = Command::new(program);
        command.args(args).current_dir(staging).env_clear().envs(node.env(env));
        let label = program.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let finished = run.command(command, Kind::Tool, label, None).map_err(Reason::of)?;
        if finished.succeeded() {
            Ok(())
        } else {
            Err(Reason(format!(
                "{} failed: {}",
                program.display(),
                finished.stderr.text.trim()
            )))
        }
    };
    let prefix = staging.to_string_lossy();
    let flags = ["--ignore-scripts", "--no-audit", "--no-fund", "--save-exact"];
    let mut args = vec!["install", "--prefix", &prefix];
    args.extend(flags);
    args.extend(["--", &wanted]);
    start(npm, &args)?;
    let fresh = ide_process::private_dir::PrivateDir::new_in(staging, "copy")?;
    let copy = fresh.path().join(MODULES);
    let (from, to) = (staging.join(MODULES), copy.to_string_lossy().into_owned());
    // `-c` clones, so the copy takes no space of its own.
    start(Path::new("/bin/cp"), &["-Rc", &from.to_string_lossy(), &to])?;
    let target = folder.root().join(MODULES);
    match fs::symlink_metadata(&target) {
        Ok(found) if found.is_dir() => fs::remove_dir_all(&target)?,
        Ok(_) => fs::remove_file(&target)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    Ok(fs::rename(&copy, &target)?)
}

#[cfg(test)]
mod tests {
    use ide_core::testing::{scratch, write};

    use super::*;

    #[test]
    fn a_package_whose_description_cannot_be_read_is_not_one_that_is_missing() {
        let dir = scratch("npm-installed");
        let folder = Folder::new(&dir).unwrap();
        assert_eq!(installed(&folder, "one").unwrap(), None);
        let description = dir.join(MODULES).join("one/package.json");
        write(&description, r#"{"version": "1.2.3"}"#);
        assert_eq!(installed(&folder, "one").unwrap().as_deref(), Some("1.2.3"));
        fs::remove_file(&description).unwrap();
        fs::create_dir(&description).unwrap();
        assert!(installed(&folder, "one").is_err());
    }

    #[test]
    fn only_names_and_versions_reach_npm() {
        for good in ["intelephense", "@vue/language-server", "a.b"] {
            assert!(checked(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "-g",
            "../x",
            "a/b",
            "@a",
            "@a/b/c",
            "git+https://x",
            "a@1",
            "file:x",
            "a b",
            "@/x",
            ".bin",
        ] {
            assert!(checked(bad).is_err(), "{bad}");
        }
        assert!(checked_version("1.2.3-beta.1+x").is_ok() && checked_version("latest").is_ok());
        for bad in [
            "",
            "-1",
            "npm:other@1",
            "https://x/y.tgz",
            "file:../x",
            ">=1",
            "^1",
            "1 2",
        ] {
            assert!(checked_version(bad).is_err(), "{bad}");
        }
    }
}
