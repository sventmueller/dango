//! What of a command's output reaches the builder, its vendor and the evidence: its end (I8), without a line that holds a
//! secret (C50).

use ide_process::Supervisor;

use super::job::Job;

/// How many lines of the end of a gate's output the builder and the evidence get.
const EXCERPT_LINES: usize = 200;

/// What stands in a gate's output for a line with a secret; for the model and the evidence, so not translated.
const REMOVED: &str = "[secret removed]";

/// The last lines of `output`.
pub(super) fn excerpt(output: &str) -> String {
    let lines: Vec<&str> = output.lines().collect();
    lines[lines.len().saturating_sub(EXCERPT_LINES)..].join("\n")
}

/// `text` with every line gitleaks finds a secret on replaced by [`REMOVED`], before it reaches the builder, its
/// vendor and the evidence, with the order's frozen `rules`, never a configuration in the worktree; withheld whole when
/// the check fails, as it then cannot tell.
pub(super) fn without_secrets(text: String, env: &[(String, String)], rules: &ide_git::FrozenRules) -> String {
    filtered(text, env, rules, false)
}

/// Container logs can contain credentials even when the host has no scanner.
pub(super) fn service_error(mut text: String, job: &Job) -> String {
    for value in job.run.services.iter().flat_map(|service| service.env.values()) {
        if !value.is_empty() {
            text = text.replace(value, REMOVED);
        }
    }
    filtered(text, &job.env, &job.rules, true)
}

fn filtered(text: String, env: &[(String, String)], rules: &ide_git::FrozenRules, require_scan: bool) -> String {
    if text.trim().is_empty() {
        return text;
    }
    let git = ide_git::Git::new(Supervisor::global(), env.to_vec());
    match git.scan_text_frozen(&text, rules) {
        Ok(ide_git::SecretScan::Found(findings)) => removed(&text, &findings),
        Ok(ide_git::SecretScan::NotInstalled) if require_scan => {
            "[Docker output withheld: gitleaks unavailable]".into()
        }
        Ok(ide_git::SecretScan::Clean | ide_git::SecretScan::NotInstalled) => text,
        Err(error) if require_scan => {
            ide_core::diag::report("checking the output of a test service for secrets", error);
            "[Docker output withheld: secrets check failed]".into()
        }
        Err(error) => format!("[output withheld: the secrets check of it failed: {error}]"),
    }
}

/// `text` with the lines of `findings`, counted from 1, replaced by [`REMOVED`].
fn removed(text: &str, findings: &[ide_git::Finding]) -> String {
    text.lines()
        .zip(1u32..)
        .map(|(line, number)| {
            if findings
                .iter()
                .any(|f| (f.line..=f.end_line.max(f.line)).contains(&number))
            {
                REMOVED
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;

    fn finding(line: u32, end_line: u32) -> ide_git::Finding {
        ide_git::Finding {
            rule: "github-pat".into(),
            description: String::new(),
            file: PathBuf::new(),
            line,
            end_line,
            commit: None,
        }
    }

    #[test]
    fn the_lines_of_a_finding_are_removed_and_the_rest_stays() {
        let text = "compiling\nTOKEN=a\n-----BEGIN KEY\nb\n-----END KEY\ndone";
        assert_eq!(
            removed(text, &[finding(2, 2), finding(3, 5)]),
            "compiling\n[secret removed]\n[secret removed]\n[secret removed]\n[secret removed]\ndone"
        );
        assert_eq!(removed(text, &[]), text);
    }

    #[test]
    fn a_token_a_gate_printed_does_not_reach_the_builder() {
        let Some(dir) = ["/opt/homebrew/bin", "/usr/local/bin"]
            .into_iter()
            .find(|d| Path::new(d).join("gitleaks").exists())
        else {
            eprintln!("gitleaks is not installed here; only the removal of found lines is checked");
            return;
        };
        let env = vec![("PATH".to_string(), format!("{dir}:/usr/bin:/bin"))];
        let token = ["ghp_", "1234567890abcdefghij", "ABCDEFGHIJ123456"].concat();
        let own = ["ORDER", "_SECRET_", "424242"].concat();
        let output = format!("running 1 test\nleaked = \"{token}\"\nalso {own}\ntest result: ok. 1 passed\n");
        let frozen = ide_core::testing::scratch("gate-frozen-rules");
        std::fs::write(
            frozen.join(".gitleaks.toml"),
            "[extend]\nuseDefault = true\n[[rules]]\nid = \"order-secret\"\nregex = '''ORDER_SECRET_[0-9]{6}'''\n",
        )
        .unwrap();
        let rules = crate::freeze::frozen_rules(&frozen).unwrap();
        let cleaned = without_secrets(output.clone(), &env, &rules);
        assert_eq!(filtered(output.clone(), &env, &rules, true), cleaned);
        assert!(!cleaned.contains(&token) && !cleaned.contains(&own), "{cleaned}");
        assert!(
            cleaned.contains(REMOVED) && cleaned.contains("test result: ok"),
            "{cleaned}"
        );
        let by_default = without_secrets(output.clone(), &env, &ide_git::FrozenRules::default());
        assert!(
            by_default.contains(&own),
            "the order's own rule comes only from its frozen rules: {by_default}"
        );

        std::fs::write(frozen.join(".gitleaks.toml"), "[[rules]\nnot toml").unwrap();
        let withheld = without_secrets(output, &env, &rules);
        assert!(
            withheld.starts_with("[output withheld") && !withheld.contains(&token),
            "{withheld}"
        );
    }

    #[test]
    fn the_excerpt_is_the_end_of_the_output() {
        let long: String = (0..500).map(|n| format!("line {n}\n")).collect();
        let cut = excerpt(&long);
        assert!(cut.starts_with("line 300") && cut.ends_with("line 499"));
    }
}
