//! The list as that of the automations: what of them shows, and the log or the setup a click opens.

use ide_central::model::runs::{Filter, Period, nothing, opened, page};
use ide_central::model::{Line, Page};
use ide_central::wire::{AutomationRuns, Call};
use ide_ui_common::panel::out_of_view;
use objc2::DefinedClass;
use objc2::rc::Weak;

use super::{OverviewView, Shows, now};
use crate::host::{ask, host};
use crate::log::{self, Log};

impl OverviewView {
    pub(crate) fn chosen(&self) -> (Filter, Period) {
        self.ivars().chosen.get()
    }

    pub(crate) fn choose_runs(&self, chosen: (Filter, Period)) {
        let (_, before) = self.ivars().chosen.replace(chosen);
        self.word_anew();
        if before != chosen.1 && !out_of_view(self) && !host().is_away() {
            self.read_runs();
        }
    }

    pub(super) fn read_runs(&self) {
        let turn = self.ivars().asked.get() + 1;
        self.ivars().asked.set(turn);
        let since = self.chosen().1.since(now());
        let me = Weak::from(self);
        ask::<AutomationRuns>(Call::AutomationRuns { since }, move |runs| {
            let Some(me) = me.load().filter(|me| me.ivars().asked.get() == turn) else {
                return;
            };
            match runs {
                Ok(runs) => {
                    me.ivars().runs.replace(Some(runs));
                    if me.ivars().problem.take().is_some() {
                        me.show_anew(&Page::Empty);
                    }
                    me.word_anew();
                }
                Err(why) if me.ivars().runs.borrow().is_none() => {
                    me.ivars().problem.replace(Some(why.0));
                    me.show_anew(&Page::Empty);
                }
                Err(why) => ide_core::diag::report("reading the runs of the automations", why),
            }
        });
    }

    /// None while the runs are read for the first time.
    pub(super) fn page_of_runs(&self) -> Option<Page> {
        let runs = self.ivars().runs.borrow();
        let is_away = host().is_away();
        (runs.is_some() || is_away).then(|| page(runs.as_ref().filter(|_| !is_away), self.chosen(), now()))
    }

    /// Why the list is empty.
    pub(super) fn without_runs(&self) -> &'static str {
        nothing(self.ivars().runs.borrow().as_ref(), self.chosen().0)
    }

    /// Shows the log of the run that `line` names; whether it names one.
    pub(super) fn open_log(&self, line: &Line) -> bool {
        if self.ivars().shows != Shows::Runs {
            return false;
        }
        let runs = self.ivars().runs.borrow();
        let Some((of, runs, at)) = runs.as_ref().and_then(|runs| opened(runs, line)) else {
            return false;
        };
        if let Some(window) = self.window().filter(|window| window.attachedSheet().is_none()) {
            let log = Log::of_run(
                self.ivars().workspace,
                (of, line),
                runs.into_iter().cloned().collect(),
                at,
            );
            log::show(&window, log);
        }
        true
    }
}
