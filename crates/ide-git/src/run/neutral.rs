//! What [`Git`] asks git itself before a command in an untrusted folder or without hooks, for the settings of
//! [`crate::untrusted`] and [`crate::config_hooks`].

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ide_core::LockIgnoringPoison;
use ide_git_files::Found;

use super::{Call, GITLINKS_KEPT, Git, failure};
use crate::config_hooks::{self, Setting, Switch};
use crate::error::{Error, Result};
use crate::untrusted::{self, Policy, UserConfig};

const READING: &str = "reading the user's git configuration";

impl Git {
    /// The settings `call` needs besides [`config_hooks::off`] so that no hook of any configuration git reads for it runs.
    pub(super) fn named_hooks_off(&self, call: &Call<'_>) -> Result<Vec<Setting>> {
        match self.hook_switch(call.dir)? {
            Switch::Names => self.configured_hooks(call),
            Switch::None | Switch::Events => Ok(Vec::new()),
        }
    }

    /// How the hooks of this git's configuration are switched off, asked once.
    fn hook_switch(&self, dir: &Path) -> Result<Switch> {
        if let Some(switch) = self.inner.hook_switch.get() {
            return Ok(*switch);
        }
        // On this Mac in a folder of no project, as its broken configuration would fail this too.
        let dir = if self.is_there() { dir } else { Path::new("/") };
        let output = self.run_as_is(Call::new(dir, ["help", "--config"], Policy::Trusted))?;
        let switch = if output.code == 0 {
            Switch::told_by(&String::from_utf8_lossy(&output.stdout))
        } else {
            Switch::Names
        };
        Ok(*self.inner.hook_switch.get_or_init(|| switch))
    }

    /// The settings that switch off every hook named in the configuration git reads for `call`.
    fn configured_hooks(&self, call: &Call<'_>) -> Result<Vec<Setting>> {
        let mut asked = Call::new(
            call.dir,
            [
                "config",
                "--includes",
                "-z",
                "--name-only",
                "--get-regexp",
                r"^hook\..*\.(event|command)$",
            ],
            Policy::Trusted,
        );
        // The trace tells which hook of the call itself failed.
        let kept = call.env.iter().filter(|(name, _)| name != "GIT_TRACE2_EVENT");
        asked.env.extend(kept.cloned());
        let output = self.run_as_is(asked)?;
        match output.code {
            0 => {}
            // No key matches.
            1 => return Ok(Vec::new()),
            _ => return Err(failure(&output)),
        }
        let mut settings: Vec<Setting> = output
            .stdout
            .split(|&byte| byte == 0)
            .filter_map(config_hooks::name_off)
            .collect();
        settings.sort();
        settings.dedup();
        Ok(settings)
    }

    /// Fails for a git that ignores the settings [`Policy::Untrusted`] relies on.
    pub(super) fn check_takes_settings(&self, dir: &Path) -> Result<()> {
        if self.inner.takes_settings.get().is_some() {
            return Ok(());
        }
        let probe = [
            ("GIT_CONFIG_COUNT", "1"),
            ("GIT_CONFIG_KEY_0", "ide.probe"),
            ("GIT_CONFIG_VALUE_0", "1"),
        ]
        .map(|(name, value)| (OsString::from(name), OsString::from(value)));
        // In a folder of no project, as its broken configuration would fail this too.
        let root = Path::new("/");
        let output = self.run(Call::new(root, ["config", "--get", "ide.probe"], Policy::Trusted).envs(&probe))?;
        if output.stdout.trim_ascii() != b"1" {
            // `config --get` says 1 and nothing else for a key that is not set.
            if output.code != 1 || !output.stderr.is_empty() {
                return Err(failure(&output));
            }
            return Err(Error::UncheckedConfig {
                path: dir.to_path_buf(),
                why: untrusted::IGNORES_SETTINGS,
            });
        }
        let _ = self.inner.takes_settings.set(());
        Ok(())
    }

    /// The user's system and global configuration as git reads it in `dir`, where conditional includes may apply.
    pub(super) fn users(&self, dir: &Path) -> UserConfig {
        let read = |scope: &str| {
            let call = Call::new(dir, ["config", "--includes", "-z", "--list", scope], Policy::Trusted)
                .envs(&untrusted::fixed_environment());
            let output = self
                .run(call)
                .inspect_err(|error| ide_core::diag::report(READING, error))
                .ok()?;
            if output.code == 0 {
                return Some(output.stdout);
            }
            // Git fails where the file is missing as well, which is no news.
            if output.stderr.contains("bad config") {
                ide_core::diag::report(READING, output.stderr);
            }
            None
        };
        UserConfig::parse(&[read("--system"), read("--global")])
    }

    /// The submodules the index of `found` records, as paths below its working tree; git's own reading of the index
    /// with the settings that hold whatever the repository configures, as `ls-files` runs nothing else.
    pub(super) fn gitlinks(&self, found: &Found) -> Result<Vec<PathBuf>> {
        let stamp = std::fs::metadata(found.git_dir.join("index"))
            .ok()
            .and_then(|meta| Some((meta.modified().ok()?, meta.len())));
        if let Some((known, links)) = self.inner.gitlinks.lock_ignoring_poison().get(&found.git_dir)
            && *known == stamp
            && stamp.is_some()
        {
            return Ok(links.clone());
        }
        let call = Call::new(&found.root, ["ls-files", "--stage", "-z"], Policy::Trusted)
            .envs(&untrusted::fixed_environment());
        let output = self.run(call)?;
        if output.code != 0 {
            return Err(Error::UncheckedConfig {
                path: found.git_dir.join("index"),
                why: "an index git cannot list, so its submodules cannot be checked",
            });
        }
        let links = untrusted::gitlinks(&output.stdout);
        let mut known = self.inner.gitlinks.lock_ignoring_poison();
        if known.len() >= GITLINKS_KEPT {
            known.clear();
        }
        known.insert(found.git_dir.clone(), (stamp, links.clone()));
        Ok(links)
    }
}
