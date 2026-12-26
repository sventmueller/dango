//! The check for secrets before a request leaves the Mac: nothing goes out unless gitleaks read exactly that text and
//! found nothing in it, and what the user hears otherwise.

use ide_core::explain::{Explain, Explained};
use ide_git::{Git, Place, RequestFinding, SecretScan};
use splat_i18n::tf;

/// The command that installs gitleaks, for the user.
pub const INSTALL_GITLEAKS: &str = "brew install gitleaks";

/// A text gitleaks read and found nothing in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked(String);

impl Checked {
    pub fn text(&self) -> &str {
        &self.0
    }
}

/// Has gitleaks read `text` under its own rules, not a project's; `place` says where a line of it, from 1, comes from.
pub fn check(git: &Git, text: String, place: impl Fn(u32) -> Place) -> Result<Checked, Explained> {
    let findings = match git.scan_text(&text) {
        Ok(SecretScan::Clean) => return Ok(Checked(text)),
        Ok(SecretScan::NotInstalled) => return Err(Explained(missing())),
        Ok(SecretScan::Found(findings)) => findings,
        Err(error) => return Err(Explained(failed(&error))),
    };
    let findings: Vec<RequestFinding> = findings
        .into_iter()
        .map(|finding| RequestFinding {
            place: place(finding.line),
            rule: finding.rule,
            description: finding.description,
        })
        .collect();
    Err(Explained(found(&findings)))
}

/// Why nothing is sent without gitleaks.
pub fn missing() -> String {
    tf(
        "Nichts gesendet: Ohne gitleaks lässt sich der Text nicht auf Secrets prüfen. Installiere es mit „{}“.",
        &[INSTALL_GITLEAKS],
    )
}

/// Why nothing is sent after the check failed with `error`.
pub fn failed(error: &ide_git::Error) -> String {
    tf(
        "Nichts gesendet: Die Secrets-Prüfung ist fehlgeschlagen ({}). Prüf gitleaks oder installiere es neu mit „{}“.",
        &[&error.explain(), INSTALL_GITLEAKS],
    )
}

/// Why nothing is sent after the check found possible secrets: file and line of each, up to three.
pub fn found(findings: &[RequestFinding]) -> String {
    let places: Vec<String> = findings
        .iter()
        .take(3)
        .map(|f| match &f.place {
            Place::File { path, line } => format!("{}:{line}", path.display()),
            Place::Request { line } => tf("Zeile {} der Anfrage", &[&line.to_string()]),
        })
        .collect();
    let mut list = places.join(", ");
    if findings.len() > 3 {
        list.push_str(", …");
    }
    match findings {
        [only] => tf(
            "Nichts gesendet: Möglicherweise ein Secret in {} ({}).",
            &[&list, &only.rule],
        ),
        _ => tf("Nichts gesendet: Möglicherweise Secrets in {}.", &[&list]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn findings_name_file_and_line() {
        let finding = |place: Place| RequestFinding {
            rule: "aws-access-token".into(),
            description: String::new(),
            place,
        };
        let one = found(&[finding(Place::File {
            path: "config.env".into(),
            line: 3,
        })]);
        assert!(
            one.contains("config.env:3") && one.contains("aws-access-token"),
            "{one}"
        );
        let many = found(&[
            finding(Place::File {
                path: "a".into(),
                line: 1,
            }),
            finding(Place::Request { line: 7 }),
        ]);
        assert!(many.contains("a:1") && many.contains('7'), "{many}");
    }
}
