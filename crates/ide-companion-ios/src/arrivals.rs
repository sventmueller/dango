//! What reaches the app from outside, without UIKit: a widget's link, the arguments of its launch, what a push is
//! about, and the temporary files an earlier run left.

use std::time::Duration;

/// How old a temporary file left by an earlier run must be before the launch removes it.
const STALE: Duration = Duration::from_secs(24 * 60 * 60);
/// The temporary files the app writes: CloudKit's asset copies, a prompt's pictures and previews.
const TEMPORARY: [&str; 3] = ["ckasset-", "prompt-", "preview-"];

/// The `<workspace>[/<session>]` a widget's link `<own>://open/<workspace>[/<session>]` opens, given in its parts; the
/// app's links have the scheme `own`.
pub(crate) fn linked(own: &str, scheme: &str, host: &str, path: &str) -> Option<String> {
    if scheme != own || host != "open" {
        return None;
    }
    Some(path.trim_start_matches('/').to_owned()).filter(|path| !path.is_empty())
}

/// The `<workspace>[/<session>]` the launch `arguments` ask to start on after `-open`.
pub(crate) fn asked(mut arguments: impl Iterator<Item = String>) -> Option<String> {
    arguments.find(|argument| argument == "-open")?;
    arguments.next()
}

/// What the screens read again after a push.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pushed {
    /// The list, for a Mac's snapshot.
    Mac,
    /// The thread's own screen.
    Thread,
    /// Nothing, as notices and pings have their own ways.
    Nothing,
    /// Everything, as it names no record.
    All,
}

impl Pushed {
    /// What a push about `record` has read again.
    pub(crate) fn about(record: Option<&str>) -> Pushed {
        match record {
            None => Pushed::All,
            Some(record) if record.starts_with("mac-") => Pushed::Mac,
            Some(record) if record.starts_with("thread-") || record.starts_with("tail-") => Pushed::Thread,
            Some(_) => Pushed::Nothing,
        }
    }
}

/// Whether the temporary file `name`, written `age` ago, was left by an earlier run than that of `process`. A copy
/// keeps its source's time, so this run's own files are told apart by the process id in their name.
pub(crate) fn is_left_over(name: &str, age: Duration, process: u32) -> bool {
    let this_run = format!("-{process}");
    let own = name.contains(&format!("{this_run}-")) || name.ends_with(&this_run);
    !own && age >= STALE && TEMPORARY.iter().any(|prefix| name.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_widgets_link_names_what_it_opens_and_any_other_opens_nothing() {
        let link = |scheme, host, path| linked("app.example", scheme, host, path);
        assert_eq!(link("app.example", "open", "/w1/s1").as_deref(), Some("w1/s1"));
        assert_eq!(link("app.example", "open", "/w1").as_deref(), Some("w1"));
        assert_eq!(link("app.example", "open", "/"), None);
        assert_eq!(link("app.example", "pair", "/w1"), None, "of a newer widget");
        assert_eq!(link("https", "open", "/w1"), None);
    }

    #[test]
    fn a_launch_opens_what_follows_the_flag() {
        let launch = |arguments: &[&str]| asked(arguments.iter().map(|&argument| argument.to_owned()));
        assert_eq!(launch(&["app", "-demo", "-open", "w1/s1"]).as_deref(), Some("w1/s1"));
        assert_eq!(launch(&["app", "-open"]), None);
        assert_eq!(launch(&["app"]), None);
    }

    #[test]
    fn a_push_has_only_what_it_is_about_read_again() {
        assert_eq!(Pushed::about(Some("mac-1")), Pushed::Mac);
        assert_eq!(Pushed::about(Some("thread-1")), Pushed::Thread);
        assert_eq!(Pushed::about(Some("tail-1")), Pushed::Thread);
        assert_eq!(Pushed::about(Some("wait-1-2")), Pushed::Nothing);
        assert_eq!(Pushed::about(None), Pushed::All, "it may be about anything");
    }

    #[test]
    fn only_old_files_of_earlier_runs_go() {
        let hour = Duration::from_secs(60 * 60);
        let day = STALE;
        assert!(is_left_over("prompt-12-1.jpg", day, 7));
        assert!(
            !is_left_over("prompt-12-1.jpg", hour, 7),
            "another run may still send it"
        );
        assert!(
            !is_left_over("prompt-7-1.jpg", day, 7),
            "this run's, with its source's time"
        );
        assert!(!is_left_over("preview-7", day, 7));
        assert!(is_left_over("preview-77", day, 7));
        assert!(!is_left_over("com.apple.something", day, 7));
    }
}
