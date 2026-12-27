//! A launch of a tab's session that is out in the registry. One is out at a time: the server keeps one session for a
//! tab, so a newer launch would join the session of the one it overtakes.

use std::rc::Rc;

use ide_core::Cancel;
use ide_session::{Batch, LaunchError};

use crate::driven::Driven;
use crate::parts::launcher::Launcher;
use crate::source::Source;
use crate::tab::AgentTab;
use crate::tab_ref::TabRef;

type Outcome = Result<(Driven, Option<Batch>), LaunchError>;

pub(crate) struct LaunchOut {
    tab: TabRef,
    cancel: Cancel,
    sandbox: bool,
    out: Rc<()>,
}

impl Launcher {
    /// Notes that the launch of `tab` for the start `cancel` stops goes out with `sandbox`; `None` while another one
    /// is out, whose outcome starts the tab anew.
    pub(crate) fn goes_out(&self, tab: &AgentTab, cancel: Cancel, sandbox: bool) -> Option<LaunchOut> {
        if self.out.borrow().upgrade().is_some() {
            return None;
        }
        let out = Rc::new(());
        *self.out.borrow_mut() = Rc::downgrade(&out);
        Some(LaunchOut {
            tab: TabRef::of(tab),
            cancel,
            sandbox,
            out,
        })
    }
}

impl LaunchOut {
    /// The tab with its launch's `outcome`; `None` where the tab is gone or no longer wants this session, which then
    /// ends, and a start that waited for this outcome begins.
    pub(crate) fn settle(self, outcome: Outcome) -> Option<(Rc<AgentTab>, Outcome)> {
        drop(self.out);
        let tab = self.tab.get();
        let stale = self.cancel.is_cancelled();
        let wanted = tab
            .as_ref()
            .is_some_and(|tab| !stale && (outcome.is_err() || tab.state.borrow().sandbox() == self.sandbox));
        if wanted {
            return tab.map(|tab| (tab, outcome));
        }
        if let Ok((driven, _)) = outcome {
            driven.leave();
        }
        let tab = tab?;
        let waits = matches!(tab.state.borrow().source(), Source::Starting(_));
        if !stale || waits {
            tab.launcher.start(&tab);
        }
        None
    }
}
