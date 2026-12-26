//! How a model is asked for a commit message (E88): the settings that choose it and keep the consents, and what the
//! app knows of its providers.

use std::path::PathBuf;
use std::time::Duration;

use ide_agent::{ApiKey, Endpoint, ModelChoice, ProviderError};
use ide_core::settings::{Key, Sharing};
use ide_writer::{Purpose, Surroundings, Words};
use splat_i18n::t;

/// The model the user chose for commit messages; `claude -p` when none is chosen.
pub const MODEL: Key<Option<ModelChoice>> = Key::user("commitMessageModel", Sharing::Shared, || None);
pub use ide_writer::CLAUDE;
pub use ide_writer::consent::COMMIT_MESSAGES as CONSENT;

pub(crate) const PURPOSE: Purpose = Purpose {
    model: MODEL,
    consent: CONSENT,
    system: "You write git commit messages.",
    max_tokens: 1024,
    claude_model: super::CLAUDE_MODEL,
    label: "commit message",
    words,
};

fn words() -> Words {
    Words {
        provider_gone: t(
            "Den Anbieter für Commit-Nachrichten gibt es nicht mehr. Wähle einen in den Einstellungen unter „Agent“.",
        ),
        key_missing: t(
            "Der Anbieter für Commit-Nachrichten braucht einen Schlüssel; trag ihn in den Einstellungen unter „Agent“ ein.",
        ),
        no_model: t(
            "Kein Modell für Commit-Nachrichten: Wähle eines in den Einstellungen unter „Agent“ oder installiere claude.",
        ),
    }
}

/// The app's providers and this Mac, for any text a model writes.
pub struct Providers;

impl Surroundings for Providers {
    fn endpoint(&self, id: &str) -> Option<Endpoint> {
        crate::host::host().endpoint(id)
    }

    fn key(&self, endpoint: &Endpoint) -> Option<ApiKey> {
        crate::host::host().key(endpoint)
    }

    fn provider_error(&self, error: &ProviderError) -> String {
        crate::host::host().provider_error(error)
    }

    fn environment(&self) -> Vec<(String, String)> {
        ide_ui_common::workspace_host::environment(Duration::ZERO)
    }

    fn claude_program(&self, environment: &[(String, String)]) -> Option<PathBuf> {
        crate::host::host().claude_program(environment)
    }
}

/// Takes back the consent of every provider.
pub fn revoke_all() {
    ide_ui_common::unsaved::kept("taking back the consent for commit messages", PURPOSE.revoke_all());
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use ide_agent::stub::{Answer, Stub};
    use ide_agent::{Cancel, ProviderKind};
    use ide_git::{Git, RequestScan};
    use ide_process::Supervisor;
    use ide_writer::Source;

    use super::*;

    /// The request is checked, then the file changes on disk, then the request goes out: the stub gets the checked
    /// text and nothing of the later change.
    #[test]
    fn what_goes_out_is_the_checked_state_even_when_the_file_changes_after_the_check() {
        let Some(dir) = ["/opt/homebrew/bin", "/usr/local/bin"]
            .into_iter()
            .find(|d| Path::new(d).join("gitleaks").exists())
        else {
            eprintln!("gitleaks is not installed here; without it nothing is ever sent");
            return;
        };
        let root = ide_core::testing::scratch("checked-message");
        std::fs::create_dir_all(root.join("home")).unwrap();
        std::fs::create_dir_all(root.join("r")).unwrap();
        let environment = vec![
            ("PATH".into(), format!("{dir}:/usr/bin:/bin")),
            ("HOME".into(), root.join("home").display().to_string()),
            ("GIT_CONFIG_GLOBAL".into(), "/dev/null".into()),
            ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
        ];
        let git = Git::new(&Supervisor::new(), environment);
        let repo = git.init(&root.join("r"), ide_git::Policy::Trusted).unwrap();
        std::fs::write(repo.root().join("a.txt"), "checked line\n").unwrap();
        let request = repo.message_request().unwrap();
        let RequestScan::Clean(checked) = repo.scan_request(request).unwrap() else {
            panic!("the change holds no secret");
        };
        std::fs::write(repo.root().join("a.txt"), "changed after the check\n").unwrap();

        let stub = Stub::script(vec![Answer::events(concat!(
            r#"data: {"choices": [{"index": 0, "delta": {"content": "Add a"}}]}"#,
            "\n\n",
            r#"data: {"choices": [{"index": 0, "delta": {"content": ".txt"}, "finish_reason": "stop"}]}"#,
            "\n\ndata: [DONE]\n\n",
        ))])
        .unwrap();
        let base = format!("{}/v1", stub.url());
        let source = Source::Provider {
            endpoint: Endpoint::new("stub", ProviderKind::OpenAiCompatible, "Stub", &base),
            model: "m".into(),
            key: None,
        };
        let mut pieces = Vec::new();
        let message = source
            .send(&PURPOSE, &Providers, checked.text(), &Cancel::new(), &mut |piece| {
                pieces.push(piece.to_string());
            })
            .unwrap();
        assert_eq!((message.text.as_str(), pieces.len()), ("Add a.txt", 2));
        let seen = stub.seen();
        assert_eq!(seen.len(), 1);
        let messages = seen[0].json()["messages"].clone();
        assert_eq!(messages[0]["content"], PURPOSE.system);
        assert_eq!(messages[1]["content"], checked.text());
        assert!(seen[0].body.contains(&PURPOSE.max_tokens.to_string()));
        assert!(seen[0].body.contains("checked line") && !seen[0].body.contains("changed after"));
    }
}
