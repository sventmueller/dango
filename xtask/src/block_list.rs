//! `cargo xtask block-list`: the list of blocked connectors (E605) from a TOML file, signed with the key of the update
//! feed. It publishes nothing.

use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ide_product::{LONGEST_BLOCK_LIST, UPDATE_PUBLIC_KEY};
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::{Deserialize, Serialize};

use crate::{Shell, USAGE, files, updates};

/// As `ide_connectors::blocks` reads it, whose tests this file's hold it against.
const PURPOSE: &str = "connector-block-list";
const FILE: &str = "blocked-connectors.json";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    number: u64,
    #[serde(default)]
    blocked: Vec<Blocked>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Blocked {
    recipe: String,
    /// None for every version, so an empty list is refused as unclear.
    #[serde(skip_serializing_if = "Option::is_none")]
    versions: Option<Vec<u32>>,
    why: String,
}

#[derive(Serialize)]
struct List {
    purpose: &'static str,
    number: u64,
    blocked: Vec<Blocked>,
}

pub(crate) fn block_list(args: &[String]) -> Result<(), String> {
    let [source] = args else {
        return Err(format!("block-list needs one TOML file\n{USAGE}"));
    };
    let sh = &mut crate::System;
    let text = files::read_to_string(source)?;
    // Before Sparkle is fetched and the keychain asked.
    let list = list(&text)?;
    let sparkle = updates::sparkle(sh)?;
    let out = crate::target_dir().join("block-list");
    let (file, signature) = signed(sh, &sparkle, &list, &out, UPDATE_PUBLIC_KEY)?;
    println!("{}\n{}", file.display(), signature.display());
    println!("Publish both together; servers take the list only if its number is higher than every one before.");
    Ok(())
}

/// The bytes to sign for what `source` says.
fn list(source: &str) -> Result<Vec<u8>, String> {
    let Source { number, blocked } = toml::from_str(source).map_err(|e| e.to_string())?;
    for one in &blocked {
        let recipe = &one.recipe;
        if one.why.trim().is_empty() {
            return Err(format!("{recipe}: why it is blocked is missing"));
        }
        if one.versions.as_ref().is_some_and(Vec::is_empty) {
            return Err(format!("{recipe}: leave `versions` out to block every one"));
        }
        let is_plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        if recipe.is_empty() || !recipe.chars().all(is_plain) {
            return Err(format!("{recipe:?} is no id of a recipe"));
        }
        // An older version may have had it, which the list has to reach as well.
        let known = crate::root().join(format!("crates/ide-connectors/recipes/{recipe}.toml"));
        if !known.exists() {
            eprintln!("warning: this version has no recipe {recipe}");
        }
    }
    let list = List {
        purpose: PURPOSE,
        number,
        blocked,
    };
    let mut bytes = serde_json::to_vec_pretty(&list).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    if bytes.len() as u64 > LONGEST_BLOCK_LIST {
        let long = bytes.len();
        return Err(format!(
            "the list has {long} bytes, and servers read no more than {LONGEST_BLOCK_LIST}"
        ));
    }
    Ok(bytes)
}

/// Writes `list` and its signature into `out`, once the signature fits the key `public` that servers have.
fn signed(
    sh: &mut dyn Shell,
    sparkle: &Path,
    list: &[u8],
    out: &Path,
    public: &str,
) -> Result<(PathBuf, PathBuf), String> {
    files::create_dir_all(out)?;
    let (file, beside) = (out.join(FILE), out.join(format!("{FILE}.sig")));
    if beside.exists() {
        files::remove_file(&beside)?;
    }
    files::write(&file, list)?;
    let printed = updates::sign_update(sh, sparkle, &file)?;
    let signature = printed
        .split_once("sparkle:edSignature=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(signature, _)| signature)
        .ok_or_else(|| format!("sign_update printed {printed:?}"))?;
    if files::read(&file)? != list {
        return Err(format!("sign_update changed {}", file.display()));
    }
    check(list, signature, public)?;
    files::write(&beside, format!("{signature}\n"))?;
    Ok((file, beside))
}

fn check(list: &[u8], signature: &str, public: &str) -> Result<(), String> {
    let decoded = |text: &str| STANDARD.decode(text).map_err(|e| format!("{text:?}: {e}"));
    UnparsedPublicKey::new(&ED25519, decoded(public)?)
        .verify(list, &decoded(signature)?)
        .map_err(|_| "the signature does not fit UPDATE_PUBLIC_KEY, so no server would take the list".into())
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use ide_connectors::blocks;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    use super::*;
    use crate::shell::fake::{Answer, Fake, arg, scratch};

    const SOURCE: &str = "number = 4\n[[blocked]]\nrecipe = \"linear\"\nversions = [1, 2]\nwhy = \"It leaks\"\n\
                          [[blocked]]\nrecipe = \"sentry\"\nwhy = \"Gone\"\n";

    fn pair() -> Ed25519KeyPair {
        Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap()
    }

    /// `sign_update` with a key of the test's own.
    fn sign(cmd: &Command, _: &str) -> Answer {
        let file = std::fs::read(arg(cmd, None)).unwrap();
        let signature = STANDARD.encode(pair().sign(&file));
        let length = file.len();
        (0, format!("sparkle:edSignature=\"{signature}\" length=\"{length}\"\n"))
    }

    #[test]
    fn a_server_reads_what_was_signed_here() {
        let dir = scratch("block-list");
        let list = list(SOURCE).unwrap();
        let mut sh = Fake::new(sign);
        let public = STANDARD.encode(pair().public_key());
        let (file, beside) = signed(&mut sh, Path::new("/sparkle"), &list, &dir, &public).unwrap();
        assert_eq!(sh.of("/sparkle/bin/sign_update").len(), 1);
        assert_eq!(
            format!("{}{}", file.display(), blocks::SIGNATURE_ENDING),
            beside.display().to_string()
        );
        let signature = std::fs::read_to_string(&beside).unwrap();
        let read = blocks::read(&std::fs::read(&file).unwrap(), &signature, &public).unwrap();
        assert_eq!((read.number, read.blocked.len()), (4, 2));
        let [linear, sentry] = read.blocked.as_slice() else {
            panic!("{read:?}");
        };
        assert_eq!(
            (linear.versions.as_slice(), linear.why.as_str()),
            (&[1, 2][..], "It leaks")
        );
        assert!(sentry.versions.is_empty());

        // An earlier signature does not stay beside a list it is not for.
        let refused = signed(&mut sh, Path::new("/sparkle"), &list, &dir, UPDATE_PUBLIC_KEY).unwrap_err();
        assert!(refused.contains("UPDATE_PUBLIC_KEY") && !beside.exists(), "{refused}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_list_longer_than_servers_read_is_not_signed() {
        let source = |why: usize| {
            let why = "x".repeat(why);
            format!("number = 1\n[[blocked]]\nrecipe = \"linear\"\nwhy = \"{why}\"\n")
        };
        let most = usize::try_from(LONGEST_BLOCK_LIST).unwrap();
        let around = list(&source(1)).unwrap().len() - 1;
        assert_eq!(list(&source(most - around)).unwrap().len(), most);
        let refused = list(&source(most - around + 1)).unwrap_err();
        assert!(refused.contains("servers read no more"), "{refused}");
    }

    #[test]
    fn a_source_that_is_unclear_is_not_signed() {
        for (source, why) in [
            ("[[blocked]]\nrecipe = \"linear\"\nwhy = \"x\"\n", "number"),
            ("number = 1\n[[blocked]]\nrecipe = \"linear\"\n", "why"),
            (
                "number = 1\n[[blocked]]\nrecipe = \"linear\"\nwhy = \" \"\n",
                "is missing",
            ),
            (
                "number = 1\n[[blocked]]\nrecipe = \"linear\"\nversions = []\nwhy = \"x\"\n",
                "leave `versions` out",
            ),
            ("number = 1\n[[blocked]]\nrecipe = \"../x\"\nwhy = \"x\"\n", "no id"),
            (
                "number = 1\n[[block]]\nrecipe = \"linear\"\nwhy = \"x\"\n",
                "unknown field",
            ),
        ] {
            let refused = list(source).unwrap_err();
            assert!(refused.contains(why), "{source}: {refused}");
        }
    }
}
