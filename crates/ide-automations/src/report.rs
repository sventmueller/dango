//! How an agent says what came of an automation's prompt (E599): a last line the server asks for and reads.

/// What the last line starts with.
const MARK: &str = "RESULT:";
const NOTHING: &str = "nothing";

/// What an agent's last words say of its work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Report {
    /// Nothing the user has to know.
    Nothing,
    /// What the user has to know, in a sentence.
    Finding(String),
    /// The agent did not end as it was asked to.
    Missing,
}

/// `prompt` with the request to end in the line that [`report`] reads.
pub fn asking(prompt: &str) -> String {
    format!(
        "{}\n\n---\nThis prompt runs by a schedule, and nobody may be watching. End your last message with exactly one line: `{MARK} {NOTHING}` if the user needs to know or do nothing, or else `{MARK} ` followed by one sentence that says what.",
        prompt.trim_end()
    )
}

/// What `words`, an agent's last message, report.
pub fn report(words: &str) -> Report {
    let last = words.lines().rev().map(|line| line.trim_matches(is_decoration));
    let last = last.into_iter().find(|line| !line.is_empty()).unwrap_or_default();
    let Some(said) = (last.get(..MARK.len()))
        .filter(|mark| mark.eq_ignore_ascii_case(MARK))
        .and_then(|_| last.get(MARK.len()..))
    else {
        return Report::Missing;
    };
    let said = said.trim_matches(is_decoration);
    if said.is_empty() {
        Report::Missing
    } else if said.trim_end_matches('.').eq_ignore_ascii_case(NOTHING) {
        Report::Nothing
    } else {
        Report::Finding(said.to_owned())
    }
}

/// `words` as the user reads them, without the last line, which is for the server; what that line says where nothing
/// stands above it.
pub fn readable(words: &str) -> String {
    let said = match report(words) {
        Report::Missing => return words.to_owned(),
        Report::Nothing => String::new(),
        Report::Finding(said) => said,
    };
    let marked = |line: &str| {
        line.trim_matches(is_decoration)
            .get(..MARK.len())
            .is_some_and(|mark| mark.eq_ignore_ascii_case(MARK))
    };
    let lines: Vec<&str> = words.lines().collect();
    let above = lines
        .iter()
        .rposition(|line| marked(line))
        .and_then(|at| lines.get(..at));
    let above = above.unwrap_or_default().join("\n");
    if above.trim().is_empty() {
        said
    } else {
        above.trim().to_owned()
    }
}

fn is_decoration(c: char) -> bool {
    c.is_whitespace() || matches!(c, '*' | '`' | '_' | '>')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_for_the_server_is_not_shown() {
        assert_eq!(readable("## Mail\nTwo.\n\nRESULT: Two mails\n"), "## Mail\nTwo.");
        assert_eq!(readable("RESULT: Two mails"), "Two mails");
        assert_eq!(readable("All green.\n**RESULT: nothing**\n"), "All green.");
        assert_eq!(readable("RESULT: nothing"), "");
        assert_eq!(readable(" no such line\n"), " no such line\n");
    }

    #[test]
    fn the_last_line_tells_a_finding_from_nothing_and_from_silence() {
        for nothing in [
            "All fine.\nRESULT: nothing",
            "**result: Nothing.**\n\n",
            "`RESULT: nothing`",
        ] {
            assert_eq!(report(nothing), Report::Nothing, "{nothing}");
        }
        let found = Report::Finding("Two tests fail on main.".into());
        assert_eq!(report("Looked.\n> RESULT: Two tests fail on main.\n"), found);
        for missing in ["", "done", "RESULT: nothing\nBye!", "RESULT:", "RÉSULT: nothing"] {
            assert_eq!(report(missing), Report::Missing, "{missing}");
        }
        assert!(asking("Check it.\n").starts_with("Check it.\n\n---\n"));
    }
}
