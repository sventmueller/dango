//! What the central workspace does by itself: reminders, its own automations and the time in which it keeps quiet; and
//! the lists over all projects.

use ide_automations::wire::ListedAutomation;
use ide_automations::{Automation, Moment};
use serde::{Deserialize, Serialize};

use super::{EntryPlace, ProjectRef, RunningKind, TaskState};

/// When the server keeps its notices back, but for reminders, each day in its local time; past midnight where `to` is
/// before `from`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuietHours {
    pub from: Moment,
    pub to: Moment,
}

impl QuietHours {
    pub fn is_valid(&self) -> bool {
        let is_time = |moment: Moment| moment.hour() < 24;
        is_time(self.from) && is_time(self.to) && self.from != self.to
    }

    /// Whether the time of day `now` lies in it.
    pub fn holds(&self, now: Moment) -> bool {
        if self.from.0 <= self.to.0 {
            (self.from.0..self.to.0).contains(&now.0)
        } else {
            now.0 >= self.from.0 || now.0 < self.to.0
        }
    }
}

/// Every automation the central workspace knows of.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plans {
    /// Minutes the server's local time is ahead of UTC.
    pub offset: i32,
    /// Its own: reminders and reports for the user alone. One that waits for the user's yes is a proposal of the agent.
    pub own: Vec<ListedAutomation>,
    /// What the user can set up with one step, switched off as it stands here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub templates: Vec<PlanTemplate>,
    /// Those of the visible projects.
    pub projects: Vec<ProjectPlans>,
    /// Whether the schedules of the projects are held.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanTemplate {
    pub name: String,
    /// What it does, in one line.
    pub about: String,
    /// To be set as it is, or changed before.
    pub automation: Automation,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectPlans {
    pub project: ProjectRef,
    pub automations: Vec<ListedAutomation>,
}

/// The threads and orders of all visible projects, those that wait first, then those that failed,
/// those that run and the rest.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tasks {
    pub tasks: Vec<TaskLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskLine {
    /// Stays while the entry does, as in the overview.
    pub id: String,
    pub what: RunningKind,
    pub title: String,
    /// What it said or does last.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    pub state: TaskState,
    /// Since when it waits or runs, in seconds since 1970, where the server knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    /// Whether the central agent gave it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub given: bool,
    pub place: EntryPlace,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_hours_reach_over_midnight() {
        let at = |hour| Moment::of(hour, 0);
        let night = QuietHours {
            from: at(22),
            to: at(7),
        };
        assert!(night.holds(at(23)) && night.holds(at(3)) && night.holds(at(22)));
        assert!(!night.holds(at(7)) && !night.holds(at(12)));
        let noon = QuietHours {
            from: at(12),
            to: at(13),
        };
        assert!(noon.holds(at(12)) && !noon.holds(at(13)));
        assert!(!QuietHours { from: at(8), to: at(8) }.is_valid());
        assert!(
            !QuietHours {
                from: at(8),
                to: at(24)
            }
            .is_valid()
        );
    }
}
