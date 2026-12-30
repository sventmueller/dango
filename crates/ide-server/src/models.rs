//! The models this server may ask by itself, without an app (docs/phase-42.md, E653): where each answers and, among the
//! server's secrets, the key for exactly that address.

use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use ide_agent::{ApiKey, Cancel, Endpoint, Http, Message, Provider, ProviderError, ProviderKind, Request, ToolSpec};
use ide_connectors::wire::{self, Ability, Call};
use ide_core::{LockRepairing, atomic_write};
use ide_secrets::{SecretError, SecretStore};
use serde::{Deserialize, Serialize};
use serde_json::json;
use splat_i18n::{t, tf};

/// A model at an endpoint, known by the endpoint's id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ServerModel {
    pub(crate) endpoint: Endpoint,
    pub(crate) model: String,
}

pub(crate) struct Models {
    file: PathBuf,
    secrets: Arc<dyn SecretStore>,
    kept: Mutex<Vec<ServerModel>>,
}

/// All that a request to a server's model takes.
#[derive(Clone)]
pub(crate) struct Access {
    pub(crate) endpoint: Endpoint,
    pub(crate) key: Option<ApiKey>,
    pub(crate) model: String,
}

impl Access {
    /// The model, ready to be asked.
    pub(crate) fn provider(self) -> (Provider, String) {
        (Provider::new(self.endpoint, self.key, Http::new()), self.model)
    }
}

/// Why a model cannot be kept or asked.
#[derive(Debug)]
pub(crate) enum NoModel {
    Gone,
    /// The service of this name needs a key.
    Keyless(String),
    Damaged,
    /// A newer app may know its kind of service.
    OtherKind,
    Incomplete,
    Secret(SecretError),
    Unwritten(serde_json::Error),
    Unkept(std::io::Error),
    Unasked(ProviderError),
}

impl From<SecretError> for NoModel {
    fn from(error: SecretError) -> NoModel {
        NoModel::Secret(error)
    }
}

impl fmt::Display for NoModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NoModel::Gone => f.write_str(t("Dieses Modell ist auf dem Server nicht mehr eingerichtet.")),
            NoModel::Keyless(name) => f.write_str(&tf("Auf dem Server fehlt der Schlüssel für {}.", &[name])),
            NoModel::Damaged => f.write_str("the kept key is damaged"),
            NoModel::OtherKind => f.write_str("this server does not know this kind of service"),
            NoModel::Incomplete => f.write_str(t("Zu einem Modell gehören eine Adresse und ein Name.")),
            NoModel::Secret(error) => error.fmt(f),
            NoModel::Unwritten(error) => error.fmt(f),
            NoModel::Unkept(error) => error.fmt(f),
            NoModel::Unasked(error) => f.write_str(&ide_agent::words::provider_error(error)),
        }
    }
}

/// A key as it is kept: with the address it was typed for, so that changing the file sends it nowhere else.
#[derive(Serialize, Deserialize)]
struct Bound {
    address: String,
    key: String,
}

fn account(id: &str) -> String {
    format!("server-model.{id}")
}

impl Models {
    pub(crate) fn open(file: PathBuf, secrets: Arc<dyn SecretStore>) -> std::io::Result<Models> {
        let kept = atomic_write::read_json(&file)?.unwrap_or_default();
        Ok(Models {
            file,
            secrets,
            kept: Mutex::new(kept),
        })
    }

    /// Carries out `call` where it is about the models.
    pub(crate) fn answer(&self, call: &Call) -> Option<Result<wire::Models, NoModel>> {
        let mut found = None;
        let done = match call {
            Call::Models {} | Call::Agents {} => Ok(()),
            Call::SetModel { model, key } => kept_as(model).and_then(|model| self.set(model, key.as_deref())),
            Call::RemoveModel { id } => self.remove(id),
            Call::CheckModel { id } => self.provider(id).and_then(|(provider, model)| {
                let ability = check(&provider, &model, &Cancel::default());
                found = Some(ability.map_err(NoModel::Unasked)?);
                Ok(())
            }),
            _ => return None,
        };
        let models = self
            .listed()
            .into_iter()
            .map(|ServerModel { endpoint, model }| wire::ServerModel {
                id: endpoint.id,
                name: endpoint.name,
                kind: endpoint.kind.id().to_owned(),
                address: endpoint.base_url,
                model,
            });
        Some(done.map(|()| wire::Models {
            models: models.collect(),
            found,
            agents: Vec::new(),
        }))
    }

    fn kept(&self) -> MutexGuard<'_, Vec<ServerModel>> {
        self.kept.lock_repairing("the server's models", |_| {})
    }

    /// Whether a key is kept; one that cannot be read is there all the same.
    pub(crate) fn holds_keys(&self) -> bool {
        let kept = self.kept();
        let has = |model: &ServerModel| !matches!(self.secrets.get(&account(&model.endpoint.id)), Ok(None));
        kept.iter().any(has)
    }

    pub(crate) fn listed(&self) -> Vec<ServerModel> {
        self.kept().clone()
    }

    /// Keeps `model` in place of the one at its endpoint, with `key` where the user typed one. A key kept before stays
    /// only while the address does.
    pub(crate) fn set(&self, model: ServerModel, key: Option<&str>) -> Result<(), NoModel> {
        let mut kept = self.kept();
        let id = model.endpoint.id.clone();
        let account = account(&id);
        let same = |other: &ServerModel| other.endpoint.id == id && other.endpoint.base_url == model.endpoint.base_url;
        let is_new = !kept.iter().any(|other| other.endpoint.id == id);
        match key.and_then(ApiKey::new) {
            Some(key) => {
                let bound = Bound {
                    address: model.endpoint.base_url.clone(),
                    key: key.expose().to_owned(),
                };
                let text = serde_json::to_string(&bound).map_err(NoModel::Unwritten)?;
                self.secrets.set(&account, &text)?;
            }
            None if kept.iter().any(same) => {}
            None => self.secrets.delete(&account)?,
        }
        let mut next = kept.clone();
        next.retain(|other| other.endpoint.id != id);
        next.push(model);
        self.save(&mut kept, next).inspect_err(|_| {
            // Without its model nobody would know of the key.
            if is_new && let Err(error) = self.secrets.delete(&account) {
                ide_core::diag::report("forgetting the key of a model that was not kept", error);
            }
        })
    }

    /// Forgets the model at endpoint `id` with its key.
    pub(crate) fn remove(&self, id: &str) -> Result<(), NoModel> {
        let mut kept = self.kept();
        self.secrets.delete(&account(id))?;
        let mut next = kept.clone();
        next.retain(|other| other.endpoint.id != id);
        self.save(&mut kept, next)
    }

    fn save(&self, kept: &mut Vec<ServerModel>, next: Vec<ServerModel>) -> Result<(), NoModel> {
        let text = serde_json::to_vec_pretty(&next).map_err(NoModel::Unwritten)?;
        atomic_write::write_private(&self.file, &text).map_err(NoModel::Unkept)?;
        *kept = next;
        Ok(())
    }

    /// The model at endpoint `id`, ready to be asked.
    pub(crate) fn provider(&self, id: &str) -> Result<(Provider, String), NoModel> {
        Ok(self.access(id)?.provider())
    }

    /// The model at endpoint `id` with its key, for the exit of a limited session.
    pub(crate) fn access(&self, id: &str) -> Result<Access, NoModel> {
        let found = self.kept().iter().find(|model| model.endpoint.id == id).cloned();
        self.access_to(found.ok_or(NoModel::Gone)?)
    }

    /// `model` with its key, whatever is kept by its id by now.
    pub(crate) fn access_to(&self, model: ServerModel) -> Result<Access, NoModel> {
        let ServerModel { endpoint, model } = model;
        let key = self.key(&endpoint)?;
        if key.is_none() && endpoint.kind.takes_key() && endpoint.is_first_party() {
            return Err(NoModel::Keyless(endpoint.name));
        }
        Ok(Access { endpoint, key, model })
    }

    fn key(&self, endpoint: &Endpoint) -> Result<Option<ApiKey>, NoModel> {
        let kept = self.secrets.get(&account(&endpoint.id))?;
        // What is wrong with it is not told, as the message could quote it.
        let bound: Option<Bound> =
            (kept.map(|kept| serde_json::from_str(&kept)).transpose()).map_err(|_| NoModel::Damaged)?;
        let bound = bound.filter(|bound| bound.address == endpoint.base_url);
        Ok(bound.and_then(|bound| ApiKey::new(&bound.key)))
    }
}

/// What the ids of subscriptions begin with.
pub(crate) const SUBSCRIPTION: &str = "subscription/";

/// Whether `id` names a subscription rather than a model of the server.
pub(crate) fn is_subscription(id: &str) -> bool {
    id.starts_with(SUBSCRIPTION)
}

fn kept_as(model: &wire::ServerModel) -> Result<ServerModel, NoModel> {
    let wire::ServerModel {
        id,
        name,
        kind,
        address,
        model,
    } = model;
    let kind = ProviderKind::from_id(kind).ok_or(NoModel::OtherKind)?;
    let is_address = ide_connectors::address::split(address).is_some();
    // The ids of subscriptions choose who gets a conversation, so no model may take one.
    if id.is_empty() || is_subscription(id) || model.trim().is_empty() || !is_address {
        return Err(NoModel::Incomplete);
    }
    Ok(ServerModel {
        endpoint: Endpoint::new(id, kind, name.trim(), address.trim()),
        model: model.trim().to_owned(),
    })
}

/// Asks `model` to call a tool that does nothing, which shows at once whether it answers and what it can do.
pub(crate) fn check(provider: &Provider, model: &str, cancel: &Cancel) -> Result<Ability, ProviderError> {
    let tools = [ToolSpec {
        name: "ready".into(),
        description: "Says that you are ready.".into(),
        schema: json!({"type": "object", "properties": {}}),
    }];
    let messages = [Message::user("Call the tool `ready` now, without any text.")];
    let request = Request {
        model,
        system: "You check a connection.",
        messages: &messages,
        tools: &tools,
        max_tokens: Some(2000),
        effort: None,
    };
    let reply = provider.stream(&request, cancel, &mut |_| {})?;
    let is_call = |block: &ide_agent::Block| matches!(block, ide_agent::Block::ToolUse { name, .. } if name == "ready");
    Ok(if reply.message.content.iter().any(is_call) {
        Ability::CallsTools
    } else {
        Ability::AnswersOnly
    })
}

#[cfg(test)]
mod tests;
