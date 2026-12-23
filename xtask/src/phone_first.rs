//! The iPhone goes first where a release breaks with the protocol of the one before (R173 in docs/phase-32.md): a
//! released iPhone app cannot reach such a Mac, so `deploy` refuses until the app that can was uploaded to TestFlight
//! and the owner said it is installed.

use std::path::Path;

use crate::git::Git;
use crate::*;

/// The flag with which the owner says the uploaded app is on the iPhone.
pub(crate) const INSTALLED: &str = "--iphone-installed";

/// In `dist/`: the checksums of the recorded messages the last iPhone app on TestFlight was built with.
const UPLOADED: &str = "iphone-protocol.txt";

/// Notes in `dist` that the iPhone app of the checkout in `dir` was uploaded.
pub(crate) fn uploaded(sh: &mut dyn Shell, dir: &Path, dist: &Path) -> Result<(), String> {
    let messages = released::messages(sh, dir)?;
    files::create_dir_all(dist)?;
    files::write(dist.join(UPLOADED), messages)
}

/// Refuses a release of `HEAD` that the iPhone app of the last one cannot talk to, unless its own app was uploaded and
/// is `installed`. `resumed` is the version of an interrupted deploy, whose tag is no release yet.
pub(crate) fn check(
    sh: &mut dyn Shell,
    git: &Git,
    dist: &Path,
    resumed: Option<&str>,
    installed: bool,
) -> Result<(), String> {
    let last = released::last(sh, git, resumed)?.ok_or(
        "no release has a tag here, so its protocol cannot be compared with this one's: run git fetch --tags origin",
    )?;
    let spoken = number(sh, git, &last, "PROTOCOL")?;
    let oldest = number(sh, git, "HEAD", "OLDEST_PROTOCOL")?;
    if spoken >= oldest {
        return Ok(());
    }
    let broken = format!(
        "the iPhone app of {last} speaks protocol {spoken} and this release takes {oldest} or later, so the iPhone \
         goes first (R173)"
    );
    let on_testflight = dist.join(UPLOADED);
    if !on_testflight.exists() || files::read_to_string(on_testflight)? != released::messages(sh, git.dir())? {
        return Err(format!(
            "{broken}: upload this content's app with cargo xtask companion --testflight and install it"
        ));
    }
    if !installed {
        return Err(format!(
            "{broken}: its app is on TestFlight; once the owner has it installed, run make deploy ARGS={INSTALLED}"
        ));
    }
    Ok(())
}

/// Where the protocol's numbers stand, in the releases up to 1.0.53 and in those after it.
const PROTOCOL: [&str; 2] = ["crates/ide-wire/src", "crates/ide-wire-types/src"];

/// The number `name` of the protocol at `rev`.
fn number(sh: &mut dyn Shell, git: &Git, rev: &str, name: &str) -> Result<u32, String> {
    let start = format!("pub const {name}: u32 = ");
    let [until_1_0_53, since] = PROTOCOL;
    let line = git.output(sh, &["grep", "-h", "-F", &start, rev, "--", until_1_0_53, since])?;
    let value = line.trim().strip_prefix(&start).and_then(|rest| rest.strip_suffix(';'));
    value
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| format!("{name} of the protocol at {rev} reads {line:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::fake::{Answer, Fake, scratch};

    /// Git and shasum of a checkout whose releases are v1.0.9 and v1.0.8, which spoke `spoken`, and which takes
    /// protocol 6 at the oldest.
    fn checkout(spoken: u32) -> Fake<impl FnMut(&std::process::Command, &str) -> Answer> {
        Fake::new(move |_: &std::process::Command, line: &str| match line {
            l if l.contains(" tag --list ") => (0, "v1.0.9\nv1.0.8\n".into()),
            l if l.contains("pub const PROTOCOL: u32 =  v1.0.8 ") => {
                (0, format!("pub const PROTOCOL: u32 = {spoken};\n"))
            }
            l if l.contains("pub const PROTOCOL: u32 =  v1.0.9 ") => (0, "pub const PROTOCOL: u32 = 6;\n".into()),
            l if l.contains("OLDEST_PROTOCOL") => (0, "pub const OLDEST_PROTOCOL: u32 = 6;\n".into()),
            l if l.starts_with("shasum") => (0, "sum  6/calls.json\n".into()),
            _ => (1, String::new()),
        })
    }

    #[test]
    fn only_a_break_with_the_last_release_needs_the_iphones_app_uploaded_and_installed_first() {
        let dir = scratch("phone-first");
        let dist = dir.join("dist");
        std::fs::create_dir_all(dir.join(released::FILE).with_file_name("6")).unwrap();
        let git = Git::at(&dir);
        let at = |spoken, resumed, installed| check(&mut checkout(spoken), &git, &dist, resumed, installed);
        at(4, None, false).expect("v1.0.9 speaks protocol 6 already");
        let resumed = Some("1.0.9");
        at(6, resumed, false).unwrap();

        let error = at(4, resumed, true).unwrap_err();
        assert!(
            error.contains("v1.0.8 speaks protocol 4") && error.contains("--testflight"),
            "{error}"
        );
        uploaded(&mut checkout(4), &dir, &dist).unwrap();
        assert!(at(4, resumed, false).unwrap_err().contains(INSTALLED));
        at(4, resumed, true).unwrap();
        std::fs::write(dist.join(UPLOADED), "other  6/calls.json\n").unwrap();
        let error = at(4, resumed, true).unwrap_err();
        assert!(error.contains("upload this content's app"), "{error}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_checkout_without_release_tags_compares_nothing_and_says_so() {
        let mut sh = Fake::new(|_: &std::process::Command, _: &str| (0, String::new()));
        let error = check(&mut sh, &Git::at(Path::new("/repo")), Path::new("/dist"), None, true).unwrap_err();
        assert!(error.contains("git fetch --tags"), "{error}");
    }
}
