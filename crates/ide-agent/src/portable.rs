//! A [`Config`] as data, for the server that runs the own agent's session in place of the app (docs/phase-22.md,
//! E291): the endpoint, model, policy, prices and workspace cross as they are, while the HTTP client, the supervisor,
//! the wording and the diagnostics are the receiving process's own.
//!
//! The key crosses too: the server is another app for the keychain, so reading the item itself would make macOS ask
//! the user (R126); the socket it crosses is the user's own (E293).

use std::path::PathBuf;
use std::sync::Arc;

use ide_core::json::{As, List, NameValue};
use ide_process::Supervisor;
use ide_thread::ThreadId;
use serde::{Deserialize, Serialize};

use crate::workspace::{Buffers, Diagnostics};
use crate::{ApiKey, Config, Endpoint, Http, Policy, Price, PriceTable, Provider, Wording, Workspace};

/// A configuration of the own agent without the objects of the process that built it.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PortableConfig {
    pub thread: ThreadId,
    pub endpoint: Endpoint,
    key: Option<String>,
    pub model: String,
    pub effort: Option<String>,
    pub root: PathBuf,
    pub allowed: Vec<PathBuf>,
    #[serde(with = "As::<List<NameValue>>")]
    pub environment: Vec<(String, String)>,
    pub rules_from: Option<PathBuf>,
    pub checkpointed: bool,
    /// Whether the sender's workspace read the language servers' diagnostics, which the receiver then asks for.
    pub diagnostics: bool,
    /// Where the app gives its own tools, if it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_tools: Option<crate::AppTools>,
    pub policy: Policy,
    pub prices: PriceTable,
    pub listed_price: Option<Price>,
    pub context_size: Option<u64>,
    pub max_tokens: Option<u64>,
    pub store: Option<PathBuf>,
}

impl std::fmt::Debug for PortableConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PortableConfig")
            .field("thread", &self.thread)
            .field("endpoint", &self.endpoint.id)
            .field("key", &self.key.as_ref().map(|_| "…"))
            .field("model", &self.model)
            .field("root", &self.root)
            .finish_non_exhaustive()
    }
}

impl Config {
    /// The configuration as data.
    pub fn portable(&self) -> PortableConfig {
        let workspace = &self.workspace;
        PortableConfig {
            thread: self.thread.clone(),
            endpoint: self.provider.endpoint().clone(),
            key: self.provider.key.as_ref().map(|key| key.expose().to_string()),
            model: self.model.clone(),
            effort: self.effort.clone(),
            root: workspace.root().to_path_buf(),
            allowed: workspace.allowed().to_vec(),
            environment: workspace.environment().to_vec(),
            rules_from: workspace.rules_from_folder().map(std::path::Path::to_path_buf),
            checkpointed: workspace.is_checkpointed(),
            diagnostics: workspace.diagnostics().is_some(),
            app_tools: workspace.app_tools().map(|app| app.given.clone()),
            policy: self.policy.clone(),
            prices: self.prices.clone(),
            listed_price: self.listed_price,
            context_size: self.context_size,
            max_tokens: self.max_tokens,
            store: self.store.clone(),
        }
    }
}

impl PortableConfig {
    /// The configuration again, with this process's `supervisor` and `wording`, and `diagnostics` where the sender's
    /// workspace had them, and `buffers`, which knows what the editors hold unsaved; fails when the project folder is not there.
    pub fn into_config(
        self,
        supervisor: Supervisor,
        wording: Arc<dyn Wording>,
        diagnostics: Option<Arc<dyn Diagnostics>>,
        buffers: Option<Arc<dyn Buffers>>,
    ) -> std::io::Result<Config> {
        let http = Http::new();
        let mut workspace =
            Workspace::new(&self.root, self.environment, supervisor, http.clone())?.allow(&self.allowed);
        if let Some(folder) = &self.rules_from {
            workspace = workspace.rules_from(folder);
        }
        if self.checkpointed {
            workspace = workspace.checkpointed();
        }
        if let Some(diagnostics) = diagnostics.filter(|_| self.diagnostics) {
            workspace = workspace.with_diagnostics(diagnostics);
        }
        if let Some(buffers) = buffers {
            workspace = workspace.with_buffers(buffers);
        }
        if let Some(tools) = self.app_tools {
            workspace = workspace.with_app_tools(tools);
        }
        let key = self.key.as_deref().and_then(ApiKey::new);
        Ok(Config {
            thread: self.thread,
            provider: Provider::new(self.endpoint, key, http),
            model: self.model,
            effort: self.effort,
            workspace,
            policy: self.policy,
            prices: self.prices,
            listed_price: self.listed_price,
            context_size: self.context_size,
            max_tokens: self.max_tokens,
            store: self.store,
            wording,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Approval, Profile, ProviderKind, Rule};

    struct NoDiagnostics;

    impl Diagnostics for NoDiagnostics {
        fn diagnostics(&self, _: Option<&std::path::Path>) -> Option<Vec<crate::Diagnostic>> {
            None
        }
    }

    struct AllUnsaved;

    impl Buffers for AllUnsaved {
        fn unsaved(&self, _: &std::path::Path) -> Option<bool> {
            Some(true)
        }
    }

    fn config(root: &std::path::Path) -> Config {
        let http = Http::new();
        let endpoint = Endpoint::new(
            "local",
            ProviderKind::OpenAiCompatible,
            "Local",
            "http://127.0.0.1:1/v1",
        );
        let workspace = Workspace::new(
            root,
            vec![("HOME".into(), "/h".into())],
            Supervisor::new(),
            http.clone(),
        )
        .expect("the folder")
        .allow(&[root.join("allowed")])
        .with_diagnostics(Arc::new(NoDiagnostics))
        .checkpointed();
        Config {
            thread: ThreadId::from("t1"),
            provider: Provider::new(endpoint, ApiKey::new("sk-secret"), http),
            model: "m".into(),
            effort: Some("high".into()),
            workspace,
            policy: Policy {
                profile: Profile::Write,
                approval: Approval::Edits,
                sandbox: true,
                rules: vec![Rule::Edits],
                order: false,
                grants: Vec::new(),
            },
            prices: PriceTable::default(),
            listed_price: None,
            context_size: Some(1000),
            max_tokens: None,
            store: Some(root.join("t1.json")),
            wording: Arc::new(crate::Plain),
        }
    }

    #[test]
    fn a_configuration_crosses_with_its_key_but_never_shows_it() {
        let root = ide_core::testing::scratch("portable-config");
        let portable = config(&root).portable();
        assert!(!format!("{portable:?}").contains("sk-secret"));
        let text = serde_json::to_string(&portable).expect("serializes");
        let back: PortableConfig = serde_json::from_str(&text).expect("reads back");
        assert_eq!(back, portable);
        let again = back
            .into_config(
                Supervisor::new(),
                Arc::new(crate::Plain),
                Some(Arc::new(NoDiagnostics)),
                Some(Arc::new(AllUnsaved)),
            )
            .expect("the folder is there");
        assert_eq!(again.provider.key.as_ref().map(ApiKey::expose), Some("sk-secret"));
        assert_eq!(again.policy.approval, Approval::Edits);
        assert_eq!(again.effort.as_deref(), Some("high"));
        assert_eq!(again.workspace.unsaved(&root.join("a.rs")), Some(true));
        assert!(again.workspace.is_checkpointed() && again.workspace.diagnostics().is_some());
        assert_eq!(again.workspace.allowed().len(), 1);
    }

    #[test]
    fn a_workspace_without_diagnostics_stays_without() {
        let root = ide_core::testing::scratch("portable-config-plain");
        let mut portable = config(&root).portable();
        portable.diagnostics = false;
        let again = portable
            .into_config(
                Supervisor::new(),
                Arc::new(crate::Plain),
                Some(Arc::new(NoDiagnostics)),
                None,
            )
            .expect("the folder is there");
        assert!(again.workspace.diagnostics().is_none());
    }
}
