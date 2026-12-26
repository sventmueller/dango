//! The own agent in orders (E171, E173): ready when an endpoint with a model exists, as a new thread of the AI tab
//! would start with it; its vendor that of the endpoint's provider, or of its model where the endpoint serves many;
//! and what a session of an order starts with in the order's worktree. Reading the settings and the keychain blocks,
//! so all of it runs off the main thread.

use std::path::Path;
use std::sync::Arc;

use ide_agent::{Config, ModelChoice, ProviderKind};
use ide_core::explain::Explained;
use ide_factory::ids::ResumeId;
use ide_factory::routing::{Agent, AgentStatus, RankEntry, Readiness, Vendor, vendor_of_model};
use ide_thread::ThreadId;

use crate::OwnAgentHost;

/// An order's worktree has no language server of its own, so its own agent sees no diagnostics.
struct NoDiagnostics;

impl ide_agent::Diagnostics for NoDiagnostics {
    fn diagnostics(&self, _: Option<&Path>) -> Option<Vec<ide_agent::Diagnostic>> {
        None
    }
}

/// The vendor behind `model` on an endpoint of `kind`: the provider's own for its first-party API, else the model's.
pub(super) fn vendor(kind: ProviderKind, model: &str) -> Vendor {
    match kind {
        ProviderKind::Anthropic => Vendor::Anthropic,
        ProviderKind::OpenAi => Vendor::OpenAi,
        ProviderKind::Gemini => Vendor::Google,
        _ => vendor_of_model(model),
    }
}

/// What the Leitstand knows of the own agent now.
pub(super) fn status(own: &dyn OwnAgentHost) -> AgentStatus {
    let mut status = AgentStatus::ready(&Agent::Own);
    match own.own_choice() {
        Some((choice, endpoint)) => status.vendor = Some(vendor(endpoint.kind, &choice.model)),
        None => {
            status.readiness = Readiness::StartFailed(
                splat_i18n::t("Für den eigenen Agenten ist kein Modell mit Endpunkt eingerichtet.").into(),
            );
        }
    }
    status
}

/// A session of the own agent for an order.
pub(super) struct Start {
    pub(super) config: Box<Config>,
    /// The thread whose stored conversation resumes it later.
    pub(super) thread: ThreadId,
    /// Whether a stored conversation of that thread is there to resume now.
    pub(super) resumes: bool,
}

/// What the own agent starts with in `worktree` for `entry`, resuming the thread `resume` names where its
/// conversation is kept; why not, in the user's words.
pub(super) fn start(
    own: &dyn OwnAgentHost,
    worktree: &Path,
    entry: &RankEntry,
    resume: Option<&ResumeId>,
) -> Result<Start, Explained> {
    let Some((choice, _)) = own.own_choice() else {
        return Err(Explained(
            splat_i18n::t("Für den eigenen Agenten ist kein Modell mit Endpunkt eingerichtet.").into(),
        ));
    };
    let choice = ModelChoice {
        model: entry.model.clone().unwrap_or(choice.model),
        endpoint: choice.endpoint,
    };
    let thread = resume.map_or_else(ThreadId::new, |id| ThreadId::from(id.as_str()));
    let config = own.own_config(thread.clone(), worktree, &choice, Arc::new(NoDiagnostics))?;
    let resumes = resume.is_some() && config.store.as_ref().is_some_and(|store| store.exists());
    Ok(Start {
        config: Box::new(config),
        thread,
        resumes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The own agent with `choice` set up, whose sessions keep their conversation in `store`.
    struct Host {
        choice: Option<(ModelChoice, ide_agent::Endpoint)>,
        store: Option<std::path::PathBuf>,
    }

    impl OwnAgentHost for Host {
        fn own_choice(&self) -> Option<(ModelChoice, ide_agent::Endpoint)> {
            self.choice.clone()
        }

        fn own_config(
            &self,
            thread: ThreadId,
            root: &Path,
            choice: &ModelChoice,
            _: Arc<dyn ide_agent::Diagnostics>,
        ) -> Result<Config, Explained> {
            let (_, endpoint) = self.choice.clone().ok_or_else(|| Explained("no endpoint".into()))?;
            let workspace =
                ide_agent::Workspace::new(root, Vec::new(), ide_process::Supervisor::new(), ide_agent::Http::new())
                    .map_err(|error| Explained(error.to_string()))?;
            Ok(Config {
                thread,
                provider: ide_agent::Provider::new(endpoint, None, ide_agent::Http::new()),
                model: choice.model.clone(),
                effort: None,
                workspace,
                policy: ide_agent::Policy {
                    profile: ide_agent::Profile::Write,
                    approval: ide_agent::Approval::Manual,
                    sandbox: true,
                    rules: Vec::new(),
                    order: false,
                    grants: Vec::new(),
                },
                prices: ide_agent::PriceTable::default(),
                listed_price: None,
                context_size: None,
                max_tokens: None,
                store: self.store.clone(),
                wording: Arc::new(ide_agent::Plain),
            })
        }
    }

    fn openrouter() -> Option<(ModelChoice, ide_agent::Endpoint)> {
        let endpoint = ide_agent::Endpoint::new("or", ProviderKind::OpenRouter, "OpenRouter", "http://127.0.0.1:9");
        let choice = ModelChoice {
            endpoint: "or".into(),
            model: "qwen/qwen3-coder".into(),
        };
        Some((choice, endpoint))
    }

    #[test]
    fn the_own_agent_is_ready_with_a_model_and_names_its_vendor() {
        let ready = status(&Host {
            choice: openrouter(),
            store: None,
        });
        assert_eq!(
            (ready.readiness, ready.vendor),
            (Readiness::Ready, Some(Vendor::Alibaba))
        );
        let unset = status(&Host {
            choice: None,
            store: None,
        });
        assert!(matches!(unset.readiness, Readiness::StartFailed(_)), "{unset:?}");
    }

    #[test]
    fn a_session_takes_the_entrys_model_and_resumes_only_a_kept_conversation() {
        let worktree = ide_core::testing::scratch("leitstand-own-worktree");
        let store = worktree.path().join("thread.jsonl");
        std::fs::write(&store, "").unwrap();
        let host = Host {
            choice: openrouter(),
            store: Some(store.clone()),
        };
        let entry = RankEntry {
            agent: Agent::Own,
            model: Some("mistral/devstral".into()),
            effort: None,
        };
        let kept = ResumeId::new("t-kept");
        let resumed = start(&host, worktree.path(), &entry, Some(&kept)).unwrap();
        assert_eq!(
            (resumed.config.model.as_str(), resumed.thread.as_str(), resumed.resumes),
            ("mistral/devstral", "t-kept", true)
        );
        let fresh = start(
            &host,
            worktree.path(),
            &RankEntry {
                model: None,
                ..entry.clone()
            },
            None,
        )
        .unwrap();
        assert_eq!(
            (fresh.config.model.as_str(), fresh.resumes),
            ("qwen/qwen3-coder", false)
        );
        assert_ne!(fresh.thread.as_str(), "t-kept");
        std::fs::remove_file(&store).unwrap();
        assert!(!start(&host, worktree.path(), &entry, Some(&kept)).unwrap().resumes);
        let unset = Host {
            choice: None,
            store: None,
        };
        assert!(start(&unset, worktree.path(), &entry, None).is_err());
    }

    #[test]
    fn a_first_party_endpoint_names_its_vendor_and_any_other_the_model_does() {
        assert_eq!(vendor(ProviderKind::Gemini, "my-tune"), Vendor::Google);
        assert_eq!(vendor(ProviderKind::Anthropic, "anything"), Vendor::Anthropic);
        assert_eq!(vendor(ProviderKind::OpenRouter, "qwen/qwen3-coder"), Vendor::Alibaba);
        assert_eq!(vendor(ProviderKind::Ollama, "llama3.3:70b"), Vendor::Meta);
        assert_eq!(vendor(ProviderKind::OpenAiCompatible, "my-finetune"), Vendor::Unknown);
    }
}
