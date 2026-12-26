//! Reading the planner's specification (E178): Markdown with the sections Criteria, Path scope and Risk.

use crate::station::RiskClass;

/// What the factory takes from a specification.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpecParts {
    /// The criteria, one per list item of the section "Criteria".
    pub criteria: Vec<String>,
    /// The path scope, one pattern per list item or path on a line of its own in the section "Path scope".
    pub scope: Vec<String>,
    /// The proposed risk class from the section "Risk".
    pub risk: Option<RiskClass>,
}

/// The parts of `markdown` the factory uses; sections are told by their heading, whatever its level.
pub fn read_spec(markdown: &str) -> SpecParts {
    let mut parts = SpecParts::default();
    let mut section = String::new();
    for line in markdown.lines() {
        let trimmed = line.trim();
        if let Some(heading) = trimmed.strip_prefix('#') {
            section = heading.trim_start_matches('#').trim().to_ascii_lowercase();
            continue;
        }
        let item = trimmed
            .strip_prefix("- [ ]")
            .or_else(|| trimmed.strip_prefix("- "))
            .or_else(|| trimmed.strip_prefix("* "))
            .map(|s| s.trim().trim_matches('`').to_string());
        match section.as_str() {
            s if s.starts_with("criteria") || s.starts_with("acceptance") => {
                if let Some(item) = item.filter(|i| !i.is_empty()) {
                    parts.criteria.push(item);
                }
            }
            s if s.starts_with("path scope") || s == "scope" => {
                if let Some(item) = item.or_else(|| plain_pattern(trimmed)).filter(|i| !i.is_empty()) {
                    parts.scope.push(item);
                }
            }
            s if s.starts_with("risk") && parts.risk.is_none() => {
                let lower = trimmed.to_ascii_lowercase();
                parts.risk = ["high", "medium", "low"]
                    .into_iter()
                    .find(|word| lower.split(|c: char| !c.is_ascii_alphabetic()).any(|w| w == *word))
                    .and_then(RiskClass::from_key);
            }
            _ => {}
        }
    }
    parts
}

/// The path pattern `line` holds without a list mark; `None` for prose, which as a pattern would match no file and keep
/// the order from changing any.
fn plain_pattern(line: &str) -> Option<String> {
    if let Some(quoted) = line.strip_prefix('`').and_then(|rest| rest.strip_suffix('`')) {
        return Some(quoted.trim_matches('`').trim().to_string());
    }
    let path = line.contains(['/', '*']) || line.trim_end_matches('.').contains('.');
    let prose = line.contains(char::is_whitespace) || line.eq_ignore_ascii_case("n/a");
    (path && !prose).then(|| line.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn criteria_scope_and_risk_come_from_their_sections() {
        let spec = "# CSV export\n\n## Goal\nExport.\n\n## Criteria\n- exports CSV\n- keeps the header\n\n\
                    ## Test plan\n- unit tests\n\n## Path scope\n- `src/export/**`\n\n## Risk\nMedium, it touches IO.\n";
        let parts = read_spec(spec);
        assert_eq!(parts.criteria, ["exports CSV", "keeps the header"]);
        assert_eq!(parts.scope, ["src/export/**"]);
        assert_eq!(parts.risk, Some(RiskClass::Medium));
        assert_eq!(read_spec("no sections"), SpecParts::default());
    }

    #[test]
    fn a_path_scope_without_list_marks_counts_too() {
        let parts = read_spec("## Path scope\nsrc/export/**\n`docs/**`\n\n## Risk\nlow\n");
        assert_eq!(parts.scope, ["src/export/**", "docs/**"]);
    }

    #[test]
    fn prose_in_the_path_scope_is_no_pattern() {
        for prose in [
            "None.",
            "n/a",
            "No limit, see src/export and docs/.",
            "```\n```",
            "Whole repository",
        ] {
            let parts = read_spec(&format!("## Path scope\n{prose}\n"));
            assert_eq!(parts.scope, [""; 0], "{prose}");
        }
    }
}
