//! What the hub keeps of the Mac's sources (docs/phase-44.md, E640–E642): the program that reads them, what the central
//! workspace's automations may read and the drafts; `mac_sources` works on it.

use std::sync::{Arc, Mutex, OnceLock};

use ide_core::LockRepairing;
use ide_mac_sources::Helper;
use ide_mac_sources::draft::MessageDraft;
use ide_mac_sources::settings::{AutomationReach, ReachChange};
use ide_mac_sources::wire::Refused;
use ide_secrets::SecretStore;

/// Where what the automations may read is kept.
const ACCOUNT: &str = "mac-sources.automations";
/// How many drafts wait for the user, the oldest leaving first.
pub(crate) const DRAFTS: usize = 20;

/// What the server keeps of the Mac's sources; nothing until it knows the program that reads them.
#[derive(Default)]
pub(crate) struct MacSources {
    kept: OnceLock<Kept>,
    /// In memory alone, as they quote what others wrote.
    drafts: Mutex<Vec<MessageDraft>>,
}

struct Kept {
    helper: Arc<dyn Helper>,
    secrets: Arc<dyn SecretStore>,
}

impl MacSources {
    pub(crate) fn keep(&self, helper: Arc<dyn Helper>, secrets: Arc<dyn SecretStore>) {
        drop(self.kept.set(Kept { helper, secrets }));
    }

    pub(crate) fn are_kept(&self) -> bool {
        self.kept.get().is_some()
    }

    pub(crate) fn helper(&self) -> Result<&dyn Helper, Refused> {
        self.kept.get().map(|kept| &*kept.helper).ok_or(Refused::Away)
    }

    /// What the automations may read; nothing where that cannot be read.
    pub(crate) fn reach(&self) -> AutomationReach {
        let Some(kept) = self.kept.get() else {
            return AutomationReach::default();
        };
        let told = |why: &dyn std::fmt::Display| ide_core::diag::report("what automations read of the Mac", why);
        match kept.secrets.get(ACCOUNT) {
            Ok(Some(text)) => serde_json::from_str(&text)
                .inspect_err(|why| told(why))
                .unwrap_or_default(),
            Ok(None) => AutomationReach::default(),
            Err(why) => {
                told(&why);
                AutomationReach::default()
            }
        }
    }

    pub(crate) fn change_reach(&self, change: ReachChange) -> Result<(), Refused> {
        let kept = self.kept.get().ok_or(Refused::Away)?;
        let _turn = kept.secrets.turn(ACCOUNT);
        let text = serde_json::to_string(&change.apply(self.reach())).map_err(|_| Refused::NotKept)?;
        kept.secrets.set(ACCOUNT, &text).map_err(|_| Refused::NotKept)
    }

    pub(crate) fn add_draft(&self, draft: MessageDraft) {
        let mut drafts = self.drafts();
        drafts.push(draft);
        let over = drafts.len().saturating_sub(DRAFTS);
        drafts.drain(..over);
    }

    pub(crate) fn drafts(&self) -> std::sync::MutexGuard<'_, Vec<MessageDraft>> {
        self.drafts.lock_repairing("the drafts of messages", |_| {})
    }
}
