//! The own agent's settings and what a thread of it starts with (E6, E99): the endpoints with their keys in the keychain,
//! the default model, the user's prices, the rules stored per project and the folders its sandbox allows.
//!
//! Rules live in the user's settings, keyed by project, never in the project folder: a repository must not be able
//! to allow its own commands.

use ide_core::LockIgnoringPoison;
use ide_core::explain::{Explain, Explained};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use ide_agent::{
    ApiKey, Approval, Config, Endpoint, Http, Memory, ModelInfo, Policy, PriceTable, Profile, Provider, ProviderKind,
    Rule, SecretStore, Workspace,
};
use ide_core::settings::{Key, Settings};
use ide_process::Supervisor;
use ide_thread::ThreadId;

use ide_ui_common::util::main_soon;
use splat_i18n::t;

mod buffers;
pub mod host;

pub use buffers::EditorBuffers;
pub use host::{OwnAgentHost, install};

pub use ide_agent::words::load_error;
pub use ide_agent::words::{provider_error, rule_text};

/// The settings of the own agent, for the app's registry of every setting.
pub const SETTINGS: &[ide_core::settings::Declared] = &[
    ENDPOINTS.declared(),
    MODEL.declared(),
    EFFORT.declared(),
    PRICES.declared(),
    RULES.declared(),
    ALLOWED.declared(),
];

/// The endpoints the user added, and the addresses they gave the services, by endpoint id.
pub const ENDPOINTS: Key<Vec<Endpoint>> = Key::user("agentEndpoints", ide_core::settings::Sharing::PerMac, Vec::new);
/// The model new threads start with.
pub const MODEL: Key<Option<ModelChoice>> = Key::user("agentModel", ide_core::settings::Sharing::Shared, || None);
/// How hard the model thinks in new threads; the provider's default when not set.
pub const EFFORT: Key<Option<String>> = Key::user("agentEffort", ide_core::settings::Sharing::Shared, || None);
/// The prices the user entered.
pub const PRICES: Key<PriceTable> = Key::user("agentPrices", ide_core::settings::Sharing::Shared, PriceTable::default);
/// The rules the user stored, by project folder.
pub const RULES: Key<BTreeMap<String, Vec<Rule>>> =
    Key::user("agentRules", ide_core::settings::Sharing::PerMac, BTreeMap::new);
/// Folders besides the project that the sandbox lets the agent reach.
pub const ALLOWED: Key<Vec<PathBuf>> = Key::user("agentAllowedFolders", ide_core::settings::Sharing::PerMac, Vec::new);

/// The effort levels offered, besides the provider's default.
pub const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

pub use ide_agent::ModelChoice;

/// The services with the addresses the user gave them, then the endpoints the user added.
pub fn endpoints() -> Vec<Endpoint> {
    listed(Settings::load_user().get(&ENDPOINTS))
}

/// The endpoints there are when `stored` is what the settings keep.
fn listed(stored: Vec<Endpoint>) -> Vec<Endpoint> {
    let mut out: Vec<Endpoint> = ProviderKind::ALL
        .iter()
        .filter_map(|kind| Endpoint::preset(*kind))
        .map(|preset| stored.iter().find(|e| e.id == preset.id).cloned().unwrap_or(preset))
        .collect();
    out.extend(
        stored
            .into_iter()
            .filter(|e| ProviderKind::from_id(&e.id).is_none_or(|kind| kind.default_base().is_none())),
    );
    out
}

pub fn endpoint(id: &str) -> Option<Endpoint> {
    endpoints().into_iter().find(|e| e.id == id)
}

/// Keeps `endpoint`: an added one, or a service at another address.
pub fn save_endpoint(endpoint: Endpoint) {
    let id = endpoint.id.clone();
    change_endpoint(&id, Some(endpoint));
}

/// Stores `endpoint` as the one called `id`, or none. A consent the user gave under that id was for the place it led
/// to, so it goes first where the id leads elsewhere from now on or leads nowhere yet.
fn change_endpoint(id: &str, endpoint: Option<Endpoint>) {
    let mut settings = Settings::load_user();
    let mut stored = settings.get(&ENDPOINTS);
    let place = |stored: &[Endpoint]| {
        let found = listed(stored.to_vec()).into_iter().find(|e| e.id == id);
        found.map(|e| (e.kind, e.base_url))
    };
    let before = place(&stored);
    stored.retain(|e| e.id != id);
    stored.extend(endpoint);
    let same = before.is_some() && before == place(&stored);
    let forgotten = same
        || ide_ui_common::unsaved::kept(
            "taking back the consents for an endpoint",
            ide_writer::consent::forget(&mut settings, id),
        );
    if forgotten {
        ide_ui_common::unsaved::kept("saving the agent's endpoints", settings.set(&ENDPOINTS, &stored));
    }
}

/// Forgets the endpoint `id` the user added with its key, or the address the user gave a service, which keeps its key.
pub fn remove_endpoint(id: &str) {
    if ProviderKind::from_id(id).is_none()
        && let Some(endpoint) = endpoint(id)
        && let Err(error) = secrets().delete(&ide_agent::keys::account(&endpoint))
    {
        ide_ui_common::diag::report("removing an agent key", &error);
        let why = error.explain();
        ide_ui_common::util::main_soon(move || {
            if let Some(mtm) = ide_core::main_thread::marker() {
                let title = t("Der Schlüssel ließ sich nicht aus dem Schlüsselbund entfernen.");
                ide_ui_common::alert::notice(mtm, "key-not-removed", title, &why);
            }
        });
    }
    change_endpoint(id, None);
}

/// A new id for an endpoint the user adds.
pub fn new_endpoint_id() -> String {
    let taken: Vec<String> = endpoints().into_iter().map(|e| e.id).collect();
    (1..)
        .map(|n| format!("custom-{n}"))
        .find(|id| !taken.contains(id))
        .unwrap_or_default()
}

static STORE: OnceLock<Arc<dyn SecretStore>> = OnceLock::new();

/// Keeps the keys in `store`, the app's one store of secrets; once, before the first key is read.
pub fn use_secrets(store: Arc<dyn SecretStore>) {
    let _ = STORE.set(store);
}

/// Where the keys are: the store the app handed over; before that one that refuses, or memory in unit tests.
pub fn secrets() -> Arc<dyn SecretStore> {
    if cfg!(test) {
        return STORE.get_or_init(|| Arc::new(Memory::default())).clone();
    }
    STORE.get().cloned().unwrap_or_else(|| {
        ide_ui_common::diag::report("reading an agent key", "the store of secrets was not handed over yet");
        Arc::new(ide_agent::NotReady)
    })
}

/// The key kept for `endpoint`.
pub fn key(endpoint: &Endpoint) -> Option<ApiKey> {
    ide_agent::keys::key_for(&*secrets(), endpoint).unwrap_or_else(|error| {
        ide_ui_common::diag::report("reading an agent key", error);
        None
    })
}

/// Whether a key is kept for `endpoint`, for what only shows that; the key itself stays in the keychain. An error,
/// already logged, says that the keychain gave no answer.
pub fn key_is_kept(endpoint: &Endpoint) -> Result<bool, ide_agent::SecretError> {
    ide_agent::keys::has_key(&*secrets(), endpoint)
        .inspect_err(|error| ide_ui_common::diag::report("reading an agent key", error))
}

/// Whether `endpoint` can be used with its key: [`key_is_kept`], where a keychain without an answer counts as none.
pub fn has_key(endpoint: &Endpoint) -> bool {
    matches!(key_is_kept(endpoint), Ok(true))
}

/// Keeps `text` as the key of `endpoint`, or forgets its key when `text` is blank.
pub fn set_key(endpoint: &Endpoint, text: &str) -> Result<(), ide_agent::SecretError> {
    let account = ide_agent::keys::account(endpoint);
    let result = match ApiKey::new(text) {
        Some(key) => secrets().set(&account, key.expose()),
        None => secrets().delete(&account),
    };
    forget_models(&endpoint.id);
    result
}

/// Whether `endpoint` can be asked: it has a key, or needs none.
pub fn usable(endpoint: &Endpoint) -> bool {
    !endpoint.kind.takes_key() || has_key(endpoint) || !endpoint.is_first_party()
}

fn models_cache() -> &'static Mutex<HashMap<String, Vec<ModelInfo>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Vec<ModelInfo>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The models `endpoint` listed when last asked.
pub fn models(endpoint: &str) -> Vec<ModelInfo> {
    models_cache()
        .lock_ignoring_poison()
        .get(endpoint)
        .cloned()
        .unwrap_or_default()
}

fn forget_models(endpoint: &str) {
    models_cache().lock_ignoring_poison().remove(endpoint);
}

/// Asks `endpoint` for its models off the main thread and tells `done` on it.
pub fn load_models(endpoint: Endpoint, done: impl FnOnce(Result<Vec<ModelInfo>, Explained>) + Send + 'static) {
    if let Err((done, why)) = ide_ui_common::util::spawn_with("agent-models", done, move |done| {
        // The keychain answers through another process, so the key is read here rather than on the main thread.
        let key = key(&endpoint);
        let result = Provider::new(endpoint.clone(), key, Http::new()).models();
        if let Ok(models) = &result {
            models_cache()
                .lock_ignoring_poison()
                .insert(endpoint.id.clone(), models.clone());
        }
        main_soon(move || done(result.map_err(|e| Explained(provider_error(&e)))));
    }) {
        done(Err(why));
    }
}

/// The model a new thread starts with: the user's choice, else the first usable service's own default.
pub fn default_choice() -> Option<ModelChoice> {
    if let Some(choice) = Settings::load_user().get(&MODEL)
        && endpoint(&choice.endpoint).is_some()
    {
        return Some(choice);
    }
    endpoints()
        .into_iter()
        .filter(|e| e.is_first_party() && e.kind.takes_key() && has_key(e))
        .find_map(|e| {
            Some(ModelChoice {
                model: e.kind.default_model()?.to_string(),
                endpoint: e.id,
            })
        })
}

pub fn rules(root: &Path) -> Vec<Rule> {
    Settings::load_user()
        .get(&RULES)
        .remove(&root.display().to_string())
        .unwrap_or_default()
}

pub fn add_rule(root: &Path, rule: Rule) {
    change_rules(|all| keep_rule(all, &root.display().to_string(), rule));
}

/// Forgets `rule` of the project `project`.
pub fn remove_rule(project: &str, rule: &Rule) {
    change_rules(|all| drop_rule(all, project, rule));
}

fn keep_rule(all: &mut BTreeMap<String, Vec<Rule>>, project: &str, rule: Rule) {
    let rules = all.entry(project.to_string()).or_default();
    if !rules.contains(&rule) {
        rules.push(rule);
    }
}

fn drop_rule(all: &mut BTreeMap<String, Vec<Rule>>, project: &str, rule: &Rule) {
    if let Some(rules) = all.get_mut(project) {
        rules.retain(|kept| kept != rule);
        if rules.is_empty() {
            all.remove(project);
        }
    }
}

fn change_rules(change: impl FnOnce(&mut BTreeMap<String, Vec<Rule>>)) {
    let mut settings = Settings::load_user();
    let mut all = settings.get(&RULES);
    change(&mut all);
    ide_ui_common::unsaved::kept("saving the agent's rules", settings.set(&RULES, &all));
}

/// Where a thread's conversation is kept.
pub fn store_path(thread: &ThreadId) -> PathBuf {
    ide_core::paths::data_dir()
        .join("agent-threads")
        .join(format!("{}.json", thread.as_str()))
}

/// The folders the sandbox lets the agent reach besides the project: the temporary folders and the user's.
fn allowed_folders(environment: &[(String, String)]) -> Vec<PathBuf> {
    let temporary = environment
        .iter()
        .find(|(name, _)| name == "TMPDIR")
        .map_or_else(std::env::temp_dir, |(_, value)| PathBuf::from(value));
    let mut folders = vec![temporary, PathBuf::from("/private/tmp")];
    folders.extend(Settings::load_user().get(&ALLOWED));
    folders
}

/// What a thread of `choice` in `root` starts with; `cancel` stops the folder's direnv or mise it may run (E376).
pub fn config(
    thread: ThreadId,
    root: &Path,
    choice: &ModelChoice,
    sandbox: bool,
    diagnostics: Arc<dyn ide_agent::Diagnostics>,
    cancel: Option<&ide_core::Cancel>,
) -> Result<Config, Explained> {
    let endpoint = endpoint(&choice.endpoint).ok_or_else(|| {
        Explained(splat_i18n::tf(
            "Den Endpunkt „{}“ gibt es nicht mehr.",
            &[&choice.endpoint],
        ))
    })?;
    let environment = ide_ui_common::workspace_host::environment_in(root, Duration::from_secs(15), cancel);
    let http = Http::new();
    let workspace = Workspace::new(root, environment.clone(), Supervisor::global().clone(), http.clone())
        .map_err(|e| Explained(format!("{}: {}", root.display(), e.explain())))?
        .allow(&allowed_folders(&environment))
        .with_diagnostics(diagnostics);
    let listed = models(&endpoint.id).into_iter().find(|m| m.id == choice.model);
    let settings = Settings::load_user();
    Ok(Config {
        store: Some(store_path(&thread)),
        thread,
        provider: Provider::new(endpoint.clone(), key(&endpoint), http),
        model: choice.model.clone(),
        effort: settings.get(&EFFORT),
        workspace,
        policy: Policy {
            profile: Profile::Write,
            approval: Approval::Manual,
            sandbox,
            rules: rules(root),
            order: false,
            grants: Vec::new(),
        },
        prices: settings.get(&PRICES),
        listed_price: listed.as_ref().and_then(|m| m.price),
        context_size: listed.as_ref().and_then(|m| m.context),
        max_tokens: None,
        wording: Arc::new(ide_agent::words::Words),
    })
}

/// The name of an endpoint's kind, for the user.
pub fn kind_name(kind: ProviderKind) -> String {
    match kind.brand() {
        Some(brand) => brand.to_string(),
        None if kind == ProviderKind::OpenAiCompatible => splat_i18n::t("OpenAI-kompatibel").to_string(),
        None => splat_i18n::t("Anthropic-kompatibel").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(prefix: &str) -> Rule {
        Rule::Command { prefix: prefix.into() }
    }

    #[test]
    fn a_rule_is_kept_once_per_project() {
        let mut all = BTreeMap::new();
        keep_rule(&mut all, "/p", command("cargo test"));
        keep_rule(&mut all, "/p", command("cargo test"));
        keep_rule(&mut all, "/p", Rule::Edits);
        keep_rule(&mut all, "/q", command("cargo test"));
        assert_eq!(all["/p"], vec![command("cargo test"), Rule::Edits]);
        assert_eq!(all["/q"], vec![command("cargo test")]);
    }

    #[test]
    fn removing_a_rule_leaves_every_other_one_whatever_was_kept_or_removed_since() {
        let mut all = BTreeMap::new();
        keep_rule(&mut all, "/p", command("cargo test"));
        keep_rule(&mut all, "/p", Rule::Edits);
        drop_rule(&mut all, "/other", &Rule::Edits);
        assert_eq!(all["/p"].len(), 2);
        drop_rule(&mut all, "/p", &command("cargo test"));
        drop_rule(&mut all, "/p", &command("cargo test"));
        assert_eq!(all["/p"], vec![Rule::Edits]);
        drop_rule(&mut all, "/p", &Rule::Edits);
        assert!(all.is_empty());
    }

    /// The settings and keys of the tests, in a home of their own, for one test at a time while the guard lives.
    fn test_home() -> std::sync::MutexGuard<'static, ()> {
        static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let turn = TURN.lock().unwrap();
        ide_core::paths::set_home(ide_core::testing::scratch("own-agent-home").keep());
        turn
    }

    #[test]
    fn an_endpoint_is_kept_once_at_its_last_address_and_an_added_one_goes_with_its_key() {
        let _home = test_home();
        let id = new_endpoint_id();
        let added = |address: &str| Endpoint::new(&id, ProviderKind::OpenAiCompatible, "Local", address);
        save_endpoint(added("http://127.0.0.1:9/v0"));
        assert_ne!(new_endpoint_id(), id, "an id in use is not given again");
        save_endpoint(added("http://127.0.0.1:9/v1"));
        let kept: Vec<Endpoint> = endpoints().into_iter().filter(|e| e.id == id).collect();
        assert_eq!(kept, [added("http://127.0.0.1:9/v1")]);

        set_key(&kept[0], "sk-local").unwrap();
        assert_eq!(key(&kept[0]).unwrap().expose(), "sk-local");
        remove_endpoint(&id);
        assert_eq!(endpoint(&id), None);
        assert_eq!(secrets().get(&ide_agent::keys::account(&kept[0])).unwrap(), None);

        let service = Endpoint::preset(ProviderKind::OpenAi).unwrap();
        let moved = Endpoint::new(&service.id, service.kind, &service.name, "http://127.0.0.1:9/elsewhere");
        let listed = endpoints();
        set_key(&service, "sk-service").unwrap();
        save_endpoint(moved.clone());
        assert_eq!(endpoint(&service.id), Some(moved));
        assert_eq!(endpoints().len(), listed.len(), "a moved service stays one entry");
        remove_endpoint(&service.id);
        assert_eq!(endpoints(), listed);
        assert!(has_key(&service), "a service put back at its address keeps its key");
        set_key(&service, "").unwrap();
    }

    #[test]
    fn a_consent_goes_when_its_endpoint_goes_or_leads_elsewhere_and_only_then() {
        use ide_writer::consent::{COMMIT_MESSAGES, REWRITING};

        let _home = test_home();
        let allow = |id: &str| {
            let mut settings = Settings::load_user();
            settings.set(&COMMIT_MESSAGES, &vec![id.to_string()]).unwrap();
            settings.set(&REWRITING, &vec![id.to_string()]).unwrap();
        };
        let allowed = || {
            let settings = Settings::load_user();
            settings.get(&COMMIT_MESSAGES).len() + settings.get(&REWRITING).len()
        };
        let at = |id: &str, kind, address: &str| Endpoint::new(id, kind, "Proxy", address);
        let id = new_endpoint_id();
        let first = at(&id, ProviderKind::OpenAiCompatible, "https://one.example/v1");

        allow(&id);
        save_endpoint(first.clone());
        assert_eq!(
            allowed(),
            0,
            "a consent left over under a free id is none for a new endpoint"
        );
        allow(&id);
        save_endpoint(Endpoint {
            name: "Renamed".into(),
            ..first
        });
        assert_eq!(allowed(), 2, "a name leads nowhere else");
        save_endpoint(at(&id, ProviderKind::OpenAiCompatible, "https://two.example/v1"));
        assert_eq!(allowed(), 0, "another address");
        allow(&id);
        save_endpoint(at(&id, ProviderKind::AnthropicCompatible, "https://two.example/v1"));
        assert_eq!(allowed(), 0, "another kind");
        allow(&id);
        remove_endpoint(&id);
        assert_eq!(allowed(), 0, "removed");

        let service = Endpoint::preset(ProviderKind::OpenAi).unwrap();
        allow(&service.id);
        remove_endpoint(&service.id);
        assert_eq!(allowed(), 2, "a service at its usual address stays where it is");
        save_endpoint(at(&service.id, service.kind, "https://one.example/v1"));
        assert_eq!(allowed(), 0);
        allow(&service.id);
        remove_endpoint(&service.id);
        assert_eq!(
            allowed(),
            0,
            "a service put back at its usual address leads elsewhere too"
        );
    }

    #[test]
    fn without_a_chosen_model_the_service_with_a_key_gives_its_own_and_a_blank_key_is_forgotten() {
        let _home = test_home();
        let service = Endpoint::preset(ProviderKind::Anthropic).unwrap();
        let wanted = ModelChoice {
            endpoint: service.id.clone(),
            model: ProviderKind::Anthropic.default_model().unwrap().to_string(),
        };
        assert_eq!(default_choice(), None);
        set_key(&service, "sk-ant-test").unwrap();
        assert_eq!(default_choice(), Some(wanted));
        set_key(&service, "   ").unwrap();
        assert_eq!(key(&service), None);
        assert_eq!(default_choice(), None);
    }

    #[test]
    fn a_kind_is_named_by_its_brand_else_by_the_protocol_it_speaks() {
        assert_eq!(kind_name(ProviderKind::Gemini), "Google Gemini");
        assert_eq!(kind_name(ProviderKind::OpenAiCompatible), "OpenAI-kompatibel");
        assert_eq!(kind_name(ProviderKind::AnthropicCompatible), "Anthropic-kompatibel");
    }
}
