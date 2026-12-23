//! What a scenario of the self-test reports about itself.

use serde::Deserialize;

/// What the app writes to `IDE_SELFTEST_REPORT` at the end of a scenario.
#[derive(Debug, Deserialize)]
pub(crate) struct Report {
    pub(crate) scenario: String,
    pub(crate) ending: Ending,
    pub(crate) checks: Vec<Check>,
    /// `light` or `dark`, which the window pictures were taken in, with `-dictation` from a build with dictation.
    #[serde(default)]
    pub(crate) appearance: Option<String>,
}

/// How a scenario ended, as `finish`, `skip` and `give_up` in `src/selftest.rs` tell.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Ending {
    /// It ran to its end.
    Ran,
    /// It ended before its end on purpose, for the reason given.
    Skipped(String),
    /// It ended before its end because something it needed was missing, which a failed check names.
    GaveUp(String),
}

/// One thing a scenario checked.
#[derive(Debug, Deserialize)]
pub(crate) struct Check {
    pub(crate) name: String,
    pub(crate) ok: bool,
    pub(crate) detail: String,
}

/// The report of `scenario` from what the app wrote, if it wrote anything. A report without checks or without how
/// the scenario ended is refused, since it would pass a run that checked nothing or stopped halfway.
pub(crate) fn parse_report(scenario: &str, written: Option<&[u8]>) -> Result<Report, String> {
    let written = written.ok_or("the app wrote no report")?;
    let report: Report = serde_json::from_slice(written).map_err(|e| format!("the report is unreadable: {e}"))?;
    if report.scenario != scenario {
        return Err(format!("the report is of scenario {:?}", report.scenario));
    }
    if report.checks.is_empty() {
        return Err("the report lists no checks".into());
    }
    Ok(report)
}
