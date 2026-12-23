//! Hooks from git's configuration (`hook.<name>.command` with `hook.<name>.event`), which run whatever
//! `core.hooksPath` says. Git 2.54 switches them off one by one with `hook.<name>.enabled=false`; later ones also know
//! `hook.<event>.enabled=false` for every hook of an event, whatever its name and wherever it is configured.
#![deny(clippy::indexing_slicing)]

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;

/// Every event git knows a hook for, from githooks(5) of git 2.98.
const EVENTS: [&str; 29] = [
    "applypatch-msg",
    "pre-applypatch",
    "post-applypatch",
    "pre-commit",
    "pre-merge-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
    "pre-rebase",
    "post-checkout",
    "post-merge",
    "pre-push",
    "pre-receive",
    "update",
    "proc-receive",
    "post-receive",
    "post-update",
    "reference-transaction",
    "receive-report",
    "push-to-checkout",
    "pre-auto-gc",
    "post-rewrite",
    "sendemail-validate",
    "fsmonitor-watchman",
    "p4-changelist",
    "p4-prepare-changelist",
    "p4-post-changelist",
    "p4-pre-submit",
    "post-index-change",
];

/// A configuration key and its value, as git spells them.
pub(crate) type Setting = (Vec<u8>, Vec<u8>);

/// How a git's configured hooks can be switched off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Switch {
    /// This git runs no hooks from its configuration.
    None,
    /// Only each by its name.
    Names,
    /// All of an event at once.
    Events,
}

impl Switch {
    /// The switch of the git whose `help --config` printed `keys`.
    pub(crate) fn told_by(keys: &str) -> Switch {
        let mut switch = Switch::None;
        for key in keys.lines().map(str::trim) {
            if key == "hook.<event>.enabled" {
                return Switch::Events;
            }
            if key.starts_with("hook.") {
                switch = Switch::Names;
            }
        }
        switch
    }
}

/// The settings that switch off every event's hooks, which a git that does not know them ignores.
fn events_off() -> impl Iterator<Item = Setting> {
    EVENTS
        .iter()
        .map(|event| (format!("hook.{event}.enabled").into_bytes(), b"false".to_vec()))
}

/// The setting that switches off the hook `key` configures; `None` for a key of no named hook.
pub(crate) fn name_off(key: &[u8]) -> Option<Setting> {
    let (section, rest) = key.split_at_checked("hook.".len())?;
    let end = rest.iter().rposition(|&byte| byte == b'.')?;
    let (name, last) = rest.split_at(end);
    let names = last.eq_ignore_ascii_case(b".event") || last.eq_ignore_ascii_case(b".command");
    (section.eq_ignore_ascii_case(b"hook.") && names)
        .then(|| ([b"hook.".as_slice(), name, b".enabled"].concat(), b"false".to_vec()))
}

/// Adds `settings` to the ones `env` already hands git through `GIT_CONFIG_COUNT`.
pub(crate) fn add_settings(env: &mut Vec<(OsString, OsString)>, settings: impl IntoIterator<Item = Setting>) {
    let count = env.iter().rposition(|(name, _)| name == "GIT_CONFIG_COUNT");
    let mut next: usize = count
        .and_then(|at| env.get(at))
        .and_then(|(_, value)| value.to_str()?.parse().ok())
        .unwrap_or(0);
    for (key, value) in settings {
        env.push((format!("GIT_CONFIG_KEY_{next}").into(), OsString::from_vec(key)));
        env.push((format!("GIT_CONFIG_VALUE_{next}").into(), OsString::from_vec(value)));
        next += 1;
    }
    env.push(("GIT_CONFIG_COUNT".into(), next.to_string().into()));
}

/// The settings that switch off the hooks of a folder and of every event.
pub(crate) fn off() -> impl Iterator<Item = Setting> {
    std::iter::once((b"core.hookspath".to_vec(), b"/dev/null".to_vec())).chain(events_off())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_git_tells_how_its_hooks_are_switched_off() {
        assert_eq!(Switch::told_by("help.format\nhttp.proxy\n"), Switch::None);
        assert_eq!(
            Switch::told_by("hook.<friendly-name>.command\nhook.<friendly-name>.event\n"),
            Switch::Names
        );
        assert_eq!(
            Switch::told_by("hook.<event>.enabled\nhook.<friendly-name>.command\n"),
            Switch::Events
        );
    }

    #[test]
    fn a_hook_is_switched_off_by_the_name_git_keys_it_with() {
        let off = |key: &[u8]| name_off(key).map(|(key, _)| String::from_utf8(key).unwrap());
        assert_eq!(off(b"hook.My.Hook=x.event").as_deref(), Some("hook.My.Hook=x.enabled"));
        assert_eq!(off(b"hook..command").as_deref(), Some("hook..enabled"));
        for other in [&b"hook.jobs"[..], b"hook.x.parallel", b"core.hookspath", b"hook", b""] {
            assert_eq!(off(other), None);
        }
    }

    #[test]
    fn settings_come_after_the_ones_a_call_has() {
        let mut env = Vec::new();
        add_settings(&mut env, [(b"a.b".to_vec(), b"1".to_vec())]);
        add_settings(&mut env, [(b"c.d".to_vec(), b"2".to_vec())]);
        let last = |name: &str| env.iter().rfind(|(key, _)| key == name).map(|(_, value)| value.clone());
        assert_eq!(last("GIT_CONFIG_COUNT"), Some("2".into()));
        assert_eq!(last("GIT_CONFIG_KEY_0"), Some("a.b".into()));
        assert_eq!(last("GIT_CONFIG_KEY_1"), Some("c.d".into()));
        assert_eq!(last("GIT_CONFIG_VALUE_1"), Some("2".into()));
    }
}
