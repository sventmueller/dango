//! The installations that run and those that failed, one for each tool whoever asks for it (E545). Without threads or
//! windows: the caller runs what [`Installs::begin`] lets it start and reports back.
//!
//! ```
//! use std::path::Path;
//! use ide_core::explain::Explained;
//! use ide_lsp::{Begun, Install, Installs, Tool, Trigger};
//!
//! let mut installs = Installs::default();
//! let (taplo, project) = (Install::Tool(Tool::Taplo), Path::new("/project"));
//! assert!(matches!(installs.begin(taplo, project, Trigger::Opened), Begun::Started(_)));
//! assert!(matches!(installs.begin(taplo, project, Trigger::Opened), Begun::Joined));
//! installs.ended(taplo, Err(Explained("offline".into())));
//! assert!(matches!(installs.begin(taplo, project, Trigger::Opened), Begun::Refused));
//! assert!(matches!(installs.begin(taplo, project, Trigger::Click), Begun::Started(_)));
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ide_core::explain::Explained;
use ide_net::Cancel;

use crate::install::{Install, Progress};

/// What asks for an installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    /// A file was opened; what failed before is not tried again.
    Opened,
    /// The user clicked.
    Click,
}

/// What became of asking for an installation.
#[derive(Debug, Clone)]
pub enum Begun {
    /// The caller runs it now, until the cancel says otherwise.
    Started(Cancel),
    /// It runs already.
    Joined,
    /// It failed before, was done for the project and is missing again, or was removed by the user.
    Refused,
}

/// Where the installation of a tool stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    Idle,
    /// It runs, with what it last told.
    Running(Option<Progress>),
    /// Why it failed, for the user.
    Failed(String),
}

struct Running {
    cancel: Cancel,
    progress: Option<Progress>,
    project: PathBuf,
}

/// Every installation that runs or failed since the app started.
#[derive(Default)]
pub struct Installs {
    running: BTreeMap<Install, Running>,
    failed: BTreeMap<Install, String>,
    /// What was installed for which project, as a tool still missing after that would be installed forever.
    done: BTreeSet<(Install, PathBuf)>,
    /// What the user removed since the app started.
    removed: BTreeSet<Install>,
}

impl Installs {
    /// Asks for `what`, for the project at `project`.
    pub fn begin(&mut self, what: Install, project: &Path, trigger: Trigger) -> Begun {
        if self.running.contains_key(&what) {
            return Begun::Joined;
        }
        let tried = self.failed.contains_key(&what)
            || self.removed.contains(&what)
            || self.done.contains(&(what, project.to_path_buf()));
        if trigger == Trigger::Opened && tried {
            return Begun::Refused;
        }
        self.failed.remove(&what);
        self.removed.remove(&what);
        let cancel = Cancel::new();
        self.running.insert(
            what,
            Running {
                cancel: cancel.clone(),
                progress: None,
                project: project.to_path_buf(),
            },
        );
        Begun::Started(cancel)
    }

    /// The running installation of `what` told `progress`; whether that shows anything new.
    pub fn progressed(&mut self, what: Install, progress: Progress) -> bool {
        // A size that is not known says nothing.
        if matches!(
            progress,
            Progress::Bytes {
                total: None | Some(0),
                ..
            }
        ) {
            return false;
        }
        let Some(running) = self.running.get_mut(&what) else {
            return false;
        };
        let new = running.progress.as_ref() != Some(&progress);
        running.progress = Some(progress);
        new
    }

    /// The installation of `what` ended, with why it failed or was cancelled.
    pub fn ended(&mut self, what: Install, result: Result<(), Explained>) {
        let Some(running) = self.running.remove(&what) else {
            return;
        };
        match result {
            Ok(()) => {
                self.done.insert((what, running.project));
            }
            Err(why) => {
                self.failed.insert(what, why.0);
            }
        }
    }

    /// Stops the installation of `what`; it still ends through [`ended`](Self::ended).
    pub fn cancel(&self, what: Install) {
        if let Some(running) = self.running.get(&what) {
            running.cancel.cancel();
        }
    }

    pub fn standing(&self, what: Install) -> Standing {
        match (self.running.get(&what), self.failed.get(&what)) {
            (Some(running), _) => Standing::Running(running.progress.clone()),
            (None, Some(why)) => Standing::Failed(why.clone()),
            (None, None) => Standing::Idle,
        }
    }

    /// The user removed `what`: opening a file does not bring it back before the app starts again.
    pub fn removed(&mut self, what: Install) {
        self.failed.remove(&what);
        self.removed.insert(what);
    }
}

#[cfg(test)]
mod tests {
    use ide_tools::Tool;

    use super::*;
    use crate::install::Step;

    const TAPLO: Install = Install::Tool(Tool::Taplo);

    #[test]
    fn a_failure_keeps_its_cause_until_a_click_and_a_cancelled_one_counts_as_failed() {
        let mut installs = Installs::default();
        let project = Path::new("/p");
        assert_eq!(installs.standing(TAPLO), Standing::Idle);
        let Begun::Started(cancel) = installs.begin(TAPLO, project, Trigger::Opened) else {
            panic!("nothing runs yet");
        };
        installs.cancel(TAPLO);
        assert!(cancel.is_cancelled());
        installs.ended(TAPLO, Err(Explained("cancelled".into())));
        assert_eq!(installs.standing(TAPLO), Standing::Failed("cancelled".into()));
        assert!(matches!(
            installs.begin(TAPLO, Path::new("/other"), Trigger::Opened),
            Begun::Refused
        ));
        assert!(matches!(
            installs.begin(TAPLO, project, Trigger::Click),
            Begun::Started(_)
        ));
        assert_eq!(installs.standing(TAPLO), Standing::Running(None));
    }

    #[test]
    fn every_window_sees_the_progress_of_the_one_installation() {
        let mut installs = Installs::default();
        assert!(
            !installs.progressed(TAPLO, Progress::Step(Step::Running)),
            "nothing runs"
        );
        installs.begin(TAPLO, Path::new("/a"), Trigger::Opened);
        assert!(matches!(
            installs.begin(TAPLO, Path::new("/b"), Trigger::Click),
            Begun::Joined
        ));
        let half = Progress::Bytes {
            done: 1,
            total: Some(2),
        };
        assert!(installs.progressed(TAPLO, half.clone()));
        assert!(!installs.progressed(TAPLO, half.clone()), "it shows already");
        assert!(!installs.progressed(TAPLO, Progress::Bytes { done: 2, total: None }));
        assert_eq!(installs.standing(TAPLO), Standing::Running(Some(half)));
    }

    #[test]
    fn what_is_missing_after_its_installation_is_not_installed_again_unasked() {
        let mut installs = Installs::default();
        let (project, other) = (Path::new("/p"), Path::new("/other"));
        let gems = Install::Tool(Tool::RubyLsp);
        installs.begin(gems, project, Trigger::Opened);
        installs.ended(gems, Ok(()));
        assert!(matches!(installs.begin(gems, project, Trigger::Opened), Begun::Refused));
        assert!(
            matches!(installs.begin(gems, other, Trigger::Opened), Begun::Started(_)),
            "another project may have another Ruby"
        );
        installs.ended(gems, Ok(()));
    }

    #[test]
    fn what_the_user_removed_comes_back_on_a_click() {
        let mut installs = Installs::default();
        let project = Path::new("/p");
        installs.removed(TAPLO);
        assert_eq!(installs.standing(TAPLO), Standing::Idle);
        assert!(matches!(
            installs.begin(TAPLO, project, Trigger::Opened),
            Begun::Refused
        ));
        assert!(matches!(
            installs.begin(TAPLO, project, Trigger::Click),
            Begun::Started(_)
        ));
    }
}
