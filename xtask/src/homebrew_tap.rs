//! The owner's Homebrew tap beside this checkout, which gets each published release's Cask.

use std::path::Path;
use std::process::Command;

use crate::git::Git;
use crate::*;

pub(crate) const TAP: &str = "homebrew-tap";

const TAP_ORIGINS: [&str; 2] = [
    "https://github.com/sventmueller/homebrew-tap.git",
    "git@github.com:sventmueller/homebrew-tap.git",
];

/// `cargo xtask tap`: puts the Cask of the version in `Cargo.toml`, published already, into the tap.
pub(crate) fn main() -> Result<(), String> {
    let git = Git::at(&root());
    update(&mut System, &git.sibling(TAP), &root().join("dist"), &version()?)
}

/// Checks that `dist`'s Cask names `version` and the checksum GitHub serves for each of its images, then commits and pushes it
/// to `tap` after `brew style` passed; a tap that serves it already is left alone.
pub(crate) fn update(sh: &mut dyn Shell, tap: &Git, dist: &Path, version: &str) -> Result<(), String> {
    let name = cask::file_name();
    let text = files::read_to_string(dist.join(&name))?;
    let (named, checksums) = fields(&text).ok_or_else(|| format!("{name} names no version or checksum"))?;
    if named != version {
        return Err(format!("{name} is for {named}, not {version}"));
    }
    for (processor, sha256) in Processor::ALL.into_iter().zip(checksums) {
        let image = updates::image_name(version, processor);
        let served = sh.stdout(&mut github::gh(&[
            "release",
            "view",
            &format!("v{version}"),
            "--repo",
            github::REPOSITORY,
            "--json",
            "assets",
            "--jq",
            &format!(".assets[] | select(.name == \"{image}\") | .digest"),
        ]))?;
        if served.trim() != format!("sha256:{sha256}") {
            return Err(format!(
                "{name} names the checksum {sha256}, GitHub serves {} for {image}",
                served.trim()
            ));
        }
    }
    let origin = tap.output(sh, &["remote", "get-url", "origin"])?;
    if !TAP_ORIGINS.contains(&origin.trim()) {
        return Err(format!(
            "{} pushes to {}, not the tap",
            tap.dir().display(),
            origin.trim()
        ));
    }
    if !tap
        .output(sh, &["status", "--porcelain", "--untracked-files=no"])?
        .trim()
        .is_empty()
    {
        return Err(format!("{} has changes of its own", tap.dir().display()));
    }
    tap.output(sh, &["pull", "--ff-only", "--quiet", "origin", "main"])?;
    let relative = format!("Casks/{name}");
    let path = tap.dir().join(&relative);
    if std::fs::read_to_string(&path).ok().as_deref() == Some(text.as_str()) {
        println!("the tap already serves Dango {version}");
        return Ok(());
    }
    files::write(&path, &text)?;
    if let Err(fault) = sh.run(Command::new("brew").arg("style").arg(&path)) {
        if let Err(why) = tap.output(sh, &["checkout", "--", &relative]) {
            eprintln!("taking the Cask back: {why}");
        }
        return Err(fault);
    }
    tap.output(sh, &["add", "--", &relative])?;
    tap.output(sh, &["commit", "--quiet", "-m", &format!("Dango {version}")])?;
    tap.output(sh, &["push", "--quiet", "origin", "main"])?;
    println!("the tap serves Dango {version}");
    Ok(())
}

/// The version a Cask names and its checksums in the order of `Processor::ALL`.
fn fields(text: &str) -> Option<(String, [String; 2])> {
    let quoted = |key: &str| {
        text.lines()
            .map(str::trim)
            .find_map(|line| {
                let value = line.strip_prefix(key)?.trim().trim_end_matches(',');
                value.strip_prefix('"')?.strip_suffix('"')
            })
            .map(str::to_string)
    };
    Some((quoted("version ")?, [quoted("sha256 arm: ")?, quoted("intel: ")?]))
}

#[cfg(test)]
#[path = "homebrew_tap_tests.rs"]
mod tests;
