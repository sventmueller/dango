//! The secrets check before code leaves the Mac (R15, E308): a request for a provider outside the Mac goes out only
//! after gitleaks found nothing in its text, checked on a worker thread right before sending. A verdict belongs to the
//! SHA-256 of the very text it checked, and the text that goes out is that same text, so a file reopened with other
//! content at the same revision is checked anew. A file with a finding stays paused until a later check is clean;
//! without gitleaks nothing goes out until the user chose to send unchecked (B104).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use ide_core::LockRepairing;
use sha2::{Digest as _, Sha256};

use crate::{Cancel, Error, Provider, Reply, Request};

/// What the secrets check said about one text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// gitleaks found nothing.
    Clean,
    /// gitleaks is not on the login shell's PATH; nothing was checked.
    NotInstalled,
    /// gitleaks found a secret.
    Found,
    /// The check itself failed, in the user's words.
    Failed(String),
}

impl Verdict {
    /// Whether the text may go out, `unchecked` when the user chose to send it without gitleaks.
    pub(crate) fn sends(&self, unchecked: bool) -> bool {
        match self {
            Verdict::Clean => true,
            Verdict::NotInstalled => unchecked,
            Verdict::Found | Verdict::Failed(_) => false,
        }
    }
}

/// Where a request goes, which decides whether its text is checked first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// A provider on this Mac, which gets the text unchecked.
    Here,
    /// A provider outside the Mac.
    Outside {
        /// Whether the user chose to send the text there while gitleaks is missing.
        unchecked: bool,
    },
}

/// The secrets check of a text, in a folder of its own that nothing of the project's configures; gitleaks in the
/// app, a fake in tests.
pub type Scan = Arc<dyn Fn(&str) -> Verdict + Send + Sync>;

/// The SHA-256 of a checked text.
type Digest = [u8; 32];

fn digest(text: &str) -> Digest {
    Sha256::digest(text.as_bytes()).into()
}

/// The last verdict of a file, for the text it checked and the question that asked for it.
struct Checked {
    order: u64,
    digest: Digest,
    verdict: Verdict,
}

#[derive(Default)]
struct Kept {
    files: HashMap<PathBuf, Checked>,
    /// Whether the latest check that could tell found no gitleaks, with the question that asked for it.
    missing: (u64, bool),
}

/// The last verdict of each file with the text it belongs to, and whether the last check found no gitleaks, shared
/// with the worker threads. A check that ends after one asked for later leaves both as the later one set them.
#[derive(Default, Clone)]
pub struct Scans(Arc<Mutex<Kept>>);

impl Scans {
    /// The verdicts; those from before a panic stand, as each is put in whole.
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.lock_repairing("the checks for secrets", |_| {})
    }

    fn cached(&self, path: &Path, digest: &Digest) -> Option<Verdict> {
        let kept = self.kept();
        kept.files
            .get(path)
            .filter(|checked| checked.digest == *digest)
            .map(|checked| checked.verdict.clone())
    }

    fn keep(&self, path: &Path, order: u64, digest: Digest, verdict: Verdict) {
        let mut kept = self.kept();
        if order >= kept.missing.0 {
            kept.missing = (order, verdict == Verdict::NotInstalled);
        }
        if kept.files.get(path).is_some_and(|checked| checked.order > order) {
            return;
        }
        kept.files
            .insert(path.to_path_buf(), Checked { order, digest, verdict });
    }

    /// Whether the last check of `path` found a secret, which keeps its proposals paused.
    pub fn paused(&self, path: &Path) -> bool {
        let kept = self.kept();
        kept.files.get(path).is_some_and(|c| c.verdict == Verdict::Found)
    }

    /// Whether the last check found no gitleaks, which holds every request for a provider outside the Mac back until
    /// the user chooses to send unchecked.
    pub fn missing(&self) -> bool {
        self.kept().missing.1
    }
}

/// How one question's text is checked before it may leave the Mac.
#[derive(Clone)]
pub struct Check {
    /// Where the question goes.
    pub reach: Reach,
    /// The verdicts so far.
    pub scans: Scans,
    pub scan: Scan,
    /// The question's number, higher for later questions, so that a check that ends late does not overrule a later one.
    pub order: u64,
}

/// Hands `request` to `provider`, checking its text first as `check` says when the provider is outside the Mac; what
/// the check said, if one was made. Blocks for the check, so it runs on a worker thread. A request that may not go out
/// is answered [`Error::Cancelled`], so the question ends.
pub fn send(request: Request, check: &Check, provider: &dyn Provider, cancel: Cancel, reply: Reply) -> Option<Verdict> {
    let Reach::Outside { unchecked } = check.reach else {
        provider.predict(request, cancel, reply);
        return None;
    };
    let digest = digest(&request.text);
    let verdict = match check.scans.cached(&request.path, &digest) {
        Some(verdict) => verdict,
        None => {
            let verdict = (check.scan)(&request.text);
            // A failed check is tried again at the next question.
            if !matches!(verdict, Verdict::Failed(_)) {
                check.scans.keep(&request.path, check.order, digest, verdict.clone());
            }
            verdict
        }
    };
    if verdict.sends(unchecked) && !cancel.is_cancelled() {
        provider.predict(request, cancel, reply);
    } else {
        reply(Err(Error::Cancelled));
    }
    Some(verdict)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use crate::Indent;
    use crate::stub::Stub;

    use super::*;

    const TOKEN: &str = "let token = \"…\";\n";

    fn request(revision: u64, text: &str) -> Request {
        Request {
            path: PathBuf::from("/p/src/main.rs"),
            language: "rust".into(),
            text: text.into(),
            revision,
            selection: 0..0,
            indent: Indent::Spaces(4),
        }
    }

    /// A fake check answering `verdict`, and how often it ran.
    fn fake(verdict: Verdict) -> (Scan, Arc<AtomicUsize>) {
        let runs = Arc::new(AtomicUsize::new(0));
        let counted = runs.clone();
        let scan: Scan = Arc::new(move |_: &str| {
            counted.fetch_add(1, Ordering::SeqCst);
            verdict.clone()
        });
        (scan, runs)
    }

    /// A fake check that finds a secret in every text holding `secret`.
    fn finds(secret: &'static str) -> Scan {
        Arc::new(move |text: &str| {
            if text.contains(secret) {
                Verdict::Found
            } else {
                Verdict::Clean
            }
        })
    }

    const OUTSIDE: Reach = Reach::Outside { unchecked: false };

    /// Asks `stub` about `text` at `revision` as question `order`; what the check said.
    fn ask_text(
        stub: &Stub,
        reach: Reach,
        scans: &Scans,
        scan: &Scan,
        revision: u64,
        text: &str,
        order: u64,
    ) -> Option<Verdict> {
        let (tx, rx) = channel();
        let check = Check {
            reach,
            scans: scans.clone(),
            scan: scan.clone(),
            order,
        };
        let verdict = send(
            request(revision, text),
            &check,
            stub,
            Cancel::new(),
            Box::new(move |answer| tx.send(answer).unwrap()),
        );
        let answered = rx.recv_timeout(Duration::from_secs(5));
        assert!(answered.is_ok(), "the question ends with an answer");
        verdict
    }

    fn ask(stub: &Stub, reach: Reach, scans: &Scans, scan: &Scan, revision: u64) -> Option<Verdict> {
        ask_text(stub, reach, scans, scan, revision, TOKEN, revision)
    }

    #[test]
    fn a_finding_sends_nothing_and_pauses_the_file_until_a_later_revision_is_clean() {
        let stub = Stub::new(vec![], Duration::ZERO);
        let scans = Scans::default();
        let (found, _) = fake(Verdict::Found);
        assert_eq!(ask(&stub, OUTSIDE, &scans, &found, 1), Some(Verdict::Found));
        assert!(stub.asked().is_empty(), "nothing went out");
        assert!(scans.paused(Path::new("/p/src/main.rs")));
        let (clean, _) = fake(Verdict::Clean);
        assert_eq!(
            ask(&stub, OUTSIDE, &scans, &clean, 1),
            Some(Verdict::Found),
            "the same text stays found"
        );
        assert!(stub.asked().is_empty());
        let later = ask_text(&stub, OUTSIDE, &scans, &clean, 2, "let token = env();\n", 2);
        assert_eq!(later, Some(Verdict::Clean));
        assert_eq!(stub.asked().len(), 1, "a clean later revision goes out");
        assert!(!scans.paused(Path::new("/p/src/main.rs")));
    }

    #[test]
    fn a_clean_text_goes_out_and_is_checked_once() {
        let stub = Stub::new(vec![], Duration::ZERO);
        let scans = Scans::default();
        let (clean, runs) = fake(Verdict::Clean);
        ask(&stub, OUTSIDE, &scans, &clean, 4);
        ask(&stub, OUTSIDE, &scans, &clean, 4);
        assert_eq!((stub.asked().len(), runs.load(Ordering::SeqCst)), (2, 1));
    }

    #[test]
    fn the_same_path_at_the_same_revision_with_other_text_is_checked_anew() {
        let stub = Stub::new(vec![], Duration::ZERO);
        let scans = Scans::default();
        let scan = finds("ghp_");
        assert_eq!(
            ask_text(&stub, OUTSIDE, &scans, &scan, 0, "fn main() {}\n", 1),
            Some(Verdict::Clean)
        );
        assert_eq!(stub.asked().len(), 1);
        let reopened = ask_text(&stub, OUTSIDE, &scans, &scan, 0, "const KEY: &str = \"ghp_x\";\n", 2);
        assert_eq!(
            reopened,
            Some(Verdict::Found),
            "the reopened file's text has a check of its own"
        );
        assert_eq!(stub.asked().len(), 1, "the provider got nothing of it");
        assert!(stub.asked().iter().all(|asked| !asked.text.contains("ghp_")));
        assert!(scans.paused(Path::new("/p/src/main.rs")));
    }

    #[test]
    fn a_failed_check_sends_nothing() {
        let stub = Stub::new(vec![], Duration::ZERO);
        let scans = Scans::default();
        let (failed, runs) = fake(Verdict::Failed("broken".into()));
        assert_eq!(
            ask(&stub, OUTSIDE, &scans, &failed, 1),
            Some(Verdict::Failed("broken".into()))
        );
        assert!(stub.asked().is_empty());
        ask(&stub, OUTSIDE, &scans, &failed, 1);
        assert_eq!(runs.load(Ordering::SeqCst), 2, "a failed check is not kept");
    }

    #[test]
    fn a_check_that_ends_late_does_not_overrule_a_later_one() {
        let stub = Stub::new(vec![], Duration::ZERO);
        let scans = Scans::default();
        let path = Path::new("/p/src/main.rs");
        let (clean, clean_runs) = fake(Verdict::Clean);
        ask_text(&stub, OUTSIDE, &scans, &clean, 6, "let b = 2;\n", 6);
        let (found, _) = fake(Verdict::Found);
        assert_eq!(
            ask_text(&stub, OUTSIDE, &scans, &found, 5, TOKEN, 5),
            Some(Verdict::Found),
            "the earlier question still gets its own verdict"
        );
        assert_eq!(stub.asked().len(), 1, "and sends nothing");
        assert!(!scans.paused(path), "the later clean check stands");
        ask_text(&stub, OUTSIDE, &scans, &clean, 6, "let b = 2;\n", 7);
        assert_eq!(
            clean_runs.load(Ordering::SeqCst),
            1,
            "the later text's verdict is still kept"
        );
        let (missing, _) = fake(Verdict::NotInstalled);
        ask_text(&stub, OUTSIDE, &scans, &missing, 4, "let c = 3;\n", 4);
        assert!(!scans.missing(), "a late check does not say gitleaks went away");
    }

    #[test]
    fn a_provider_on_this_mac_gets_the_text_unchecked() {
        let stub = Stub::new(vec![], Duration::ZERO);
        let (found, runs) = fake(Verdict::Found);
        assert_eq!(ask(&stub, Reach::Here, &Scans::default(), &found, 1), None);
        assert_eq!((stub.asked().len(), runs.load(Ordering::SeqCst)), (1, 0));
    }

    #[test]
    fn without_gitleaks_nothing_goes_out_until_the_user_sends_unchecked_and_a_failed_check_tries_again() {
        let stub = Stub::new(vec![], Duration::ZERO);
        let scans = Scans::default();
        let (missing, runs) = fake(Verdict::NotInstalled);
        assert_eq!(ask(&stub, OUTSIDE, &scans, &missing, 1), Some(Verdict::NotInstalled));
        assert!(stub.asked().is_empty(), "nothing went out unchecked");
        assert!(scans.missing());
        let unchecked = Reach::Outside { unchecked: true };
        assert_eq!(ask(&stub, unchecked, &scans, &missing, 1), Some(Verdict::NotInstalled));
        assert_eq!((stub.asked().len(), runs.load(Ordering::SeqCst)), (1, 1));
        let (failed, runs) = fake(Verdict::Failed("broken".into()));
        let edited = "let token = \"…\";\nlet more = 1;\n";
        ask_text(&stub, unchecked, &scans, &failed, 2, edited, 2);
        ask_text(&stub, unchecked, &scans, &failed, 2, edited, 3);
        assert_eq!((stub.asked().len(), runs.load(Ordering::SeqCst)), (1, 2));
        assert!(scans.missing(), "a failed check does not say gitleaks is back");
        let (clean, _) = fake(Verdict::Clean);
        ask_text(&stub, OUTSIDE, &scans, &clean, 3, "let token = env();\n", 4);
        assert!(
            !scans.missing(),
            "once gitleaks is installed, requests go out checked again"
        );
        assert_eq!(stub.asked().len(), 2);
    }
}
