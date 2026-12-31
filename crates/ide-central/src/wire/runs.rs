//! What ran by itself: the automations of the central workspace and of the visible projects with their kept runs.

use ide_automations::Run;
use ide_automations::wire::ListedAutomation;
use serde::{Deserialize, Serialize};

use super::ProjectRef;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutomationRuns {
    /// Minutes the server's local time is ahead of UTC.
    pub offset: i32,
    /// Whether the schedules of the projects are held.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
    pub automations: Vec<RunsOf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunsOf {
    /// None for one of the central workspace itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectRef>,
    pub listed: ListedAutomation,
    /// Its kept runs that go on or ended after the time asked for, the latest first, each with the end of its output
    /// alone.
    pub runs: Vec<Run>,
}
