//! What the iPhone app hands its widget: the counts and rows the widget shows, with every text already in the user's
//! language, so the widget only lays them out.

use serde::{Deserialize, Serialize};

use crate::Status;

/// How many rows the app hands over, as many as the widget's largest size shows.
pub const WIDGET_ROWS: usize = 7;

/// The widget's whole content.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WidgetState {
    /// When the app read the snapshots, in milliseconds since 1970, which the widget shows once it is old.
    pub at: u64,
    pub waiting: usize,
    pub working: usize,
    /// How many wait, such as "2 warten" or "wartet", empty when none does; the widget capitalizes what starts a line.
    pub waiting_text: String,
    /// How many work, such as "3 arbeiten", empty when none does.
    pub working_text: String,
    /// What the widget says when nothing waits, works or failed.
    pub quiet_text: String,
    /// What waits or failed first, then what works, at most [`WIDGET_ROWS`].
    pub rows: Vec<WidgetRow>,
}

/// One row: a session, or a workspace's failed pipeline.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetRow {
    pub title: String,
    /// Where it stands and what it is about.
    pub about: String,
    /// The workspace and its Mac.
    pub place: String,
    pub status: Status,
    /// What a tap opens: `<workspace>[/<session>]`, as the app's `-open` takes it.
    pub open: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_reads_back_as_written() {
        let state = WidgetState {
            at: 1,
            waiting: 1,
            working: 0,
            waiting_text: "Wartet".into(),
            working_text: String::new(),
            quiet_text: "Nichts wartet".into(),
            rows: vec![WidgetRow {
                title: "Fix".into(),
                about: "wartet".into(),
                place: "App · Mac".into(),
                status: Status::Waiting,
                open: "app/s1".into(),
            }],
        };
        let json = serde_json::to_string(&state).expect("serializes");
        assert!(
            json.contains("\"status\":\"Waiting\""),
            "the widget's Swift reads the status by this name"
        );
        assert_eq!(serde_json::from_str::<WidgetState>(&json).expect("reads"), state);
    }
}
