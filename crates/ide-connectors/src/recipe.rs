//! What is known of a service before anyone connects it (docs/phase-42.md, E604): where it is, how one signs in, what
//! it costs, and of each action what it does, whose text it brings and where its arguments end up. Data, no code. An
//! action no recipe judges counts as one that writes, with the user's own and strangers' content, to anyone.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::news::Trigger;

const RECIPES: [&str; 22] = [
    include_str!("../recipes/airtable.toml"),
    include_str!("../recipes/atlassian.toml"),
    include_str!("../recipes/calendly.toml"),
    include_str!("../recipes/cloudflare.toml"),
    include_str!("../recipes/context7.toml"),
    include_str!("../recipes/datadog.toml"),
    include_str!("../recipes/figma.toml"),
    include_str!("../recipes/firecrawl.toml"),
    include_str!("../recipes/gitlab.toml"),
    include_str!("../recipes/grafana.toml"),
    include_str!("../recipes/linear.toml"),
    include_str!("../recipes/microsoft-learn.toml"),
    include_str!("../recipes/neon.toml"),
    include_str!("../recipes/pagerduty.toml"),
    include_str!("../recipes/resend.toml"),
    include_str!("../recipes/semgrep.toml"),
    include_str!("../recipes/sentry.toml"),
    include_str!("../recipes/stripe.toml"),
    include_str!("../recipes/supabase.toml"),
    include_str!("../recipes/todoist.toml"),
    include_str!("../recipes/trello.toml"),
    include_str!("../recipes/vercel.toml"),
];

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub id: String,
    /// Counted up with every change a block list has to tell apart.
    #[serde(default = "first")]
    pub version: u32,
    /// Whether it signed in, read and, where offered, wrote with a real account.
    #[serde(default)]
    pub checked: bool,
    /// Whether it was offered before a check was required and stays so without one.
    #[serde(default)]
    early: bool,
    pub name: String,
    pub address: String,
    pub topic: Topic,
    /// What agents are told it is good for, in a few English words.
    pub purpose: String,
    pub sign_in: SignIn,
    /// The rights a sign-in asks for, the fewest that will do.
    #[serde(default)]
    pub scopes: Vec<String>,
    pub cost: Cost,
    #[serde(default)]
    actions: BTreeMap<String, Judged>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    Code,
    Tickets,
    Operations,
    Data,
    Mail,
    Research,
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignIn {
    None,
    /// Through the browser.
    Oauth,
    /// With a key the user types.
    Key,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cost {
    Free,
    /// It needs an account with the service.
    Account,
    /// The service itself has to be paid for.
    Paid,
    /// Every call costs.
    Call,
    #[serde(other)]
    Unknown,
}

/// What an action does at the service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    Read,
    /// Also what no recipe judges.
    Write,
    /// Deletes, pays or gives rights away; also what a newer version names otherwise.
    #[serde(other)]
    Delete,
}

/// Where what stands in an argument ends up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    /// A number, a state or a span of time, which carries nothing out.
    Plain,
    /// Free text that stays in the user's own account.
    Own,
    /// What a database is to do, in its own language: it stays in the user's account, but no automation leaves it to
    /// an agent.
    Statement,
    /// What a changing action writes, for others to read; it says nothing of where that goes.
    Text,
    /// Free text that others or the public get. In a changing action it says where or to whom.
    Others,
    /// The address of the service to be asked, which is the target.
    Address,
}

/// Whether text a model wrote may stand in an argument of a changing action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wording {
    /// It is what the action writes.
    Content,
    /// No recipe says what the argument is.
    Unjudged,
    /// It says where or to whom, or is a statement; only the user may write it. Also what a newer version names
    /// otherwise.
    #[serde(other)]
    Target,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Judged {
    class: Class,
    /// Whether it brings content of the user's.
    #[serde(default)]
    private: bool,
    /// Whether it brings content that strangers can write.
    #[serde(default)]
    foreign: bool,
    #[serde(default)]
    fields: BTreeMap<String, Field>,
    #[serde(default)]
    trigger: Option<Trigger>,
}

/// A tool as a service lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub name: String,
    pub title: Option<String>,
    pub description: String,
    pub schema: Value,
    /// Whether the service itself says that it only reads, which is no more than a hint.
    pub says_it_reads: bool,
}

/// An action of a connected service, with what is known of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Action {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub description: String,
    pub schema: Value,
    pub class: Class,
    pub private: bool,
    pub foreign: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, Field>,
    /// How the server tells what is new in its answer; none for one that cannot start an automation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<Trigger>,
    /// Whether a recipe judges it, rather than nobody.
    pub judged: bool,
}

fn first() -> u32 {
    1
}

/// Every recipe of this build, by id, also those that are not offered yet.
pub fn all() -> &'static [Recipe] {
    static ALL: OnceLock<Vec<Recipe>> = OnceLock::new();
    ALL.get_or_init(|| {
        let read = |text: &&str| match toml::from_str::<Recipe>(text) {
            Ok(recipe) => Some(recipe),
            Err(error) => {
                ide_core::diag::report("reading a connector's recipe", error);
                None
            }
        };
        RECIPES.iter().filter_map(read).collect()
    })
}

pub fn find(id: &str) -> Option<&'static Recipe> {
    all().iter().find(|recipe| recipe.id == id)
}

impl Recipe {
    /// Whether the user can connect it.
    pub fn is_offered(&self) -> bool {
        self.checked || self.early
    }

    /// The names of the actions it judges.
    pub fn judges(&self) -> impl Iterator<Item = &str> {
        self.actions.keys().map(String::as_str)
    }
}

impl Action {
    /// `listed` as `recipe` judges it.
    pub fn judged(listed: Listed, recipe: Option<&Recipe>) -> Action {
        let known = recipe.and_then(|recipe| recipe.actions.get(&listed.name));
        Action {
            class: known.map_or(Class::Write, |known| known.class),
            private: known.is_none_or(|known| known.private),
            foreign: known.is_none_or(|known| known.foreign),
            fields: known.map(|known| known.fields.clone()).unwrap_or_default(),
            trigger: known.and_then(|known| known.trigger.clone()),
            judged: known.is_some(),
            name: listed.name,
            title: listed.title,
            description: listed.description,
            schema: listed.schema,
        }
    }

    /// The mark of what the service says the action is and how it is judged; an agreement holds for this alone.
    pub fn print(&self) -> String {
        let fields: Vec<_> = self.fields.iter().collect();
        let whole = serde_json::json!([
            self.name,
            self.description,
            sorted(&self.schema),
            self.class,
            self.private,
            self.foreign,
            fields,
            self.trigger
        ]);
        mark(&whole.to_string())
    }

    /// The widest any of `arguments` reaches. What no recipe judges reaches others, but for numbers and switches.
    pub fn reach(&self, arguments: &Value) -> Field {
        let given = arguments.as_object().into_iter().flatten();
        given
            .filter(|(_, value)| !value.is_null())
            .map(|(name, value)| match self.fields.get(name) {
                Some(Field::Text) => Field::Others,
                Some(field) => *field,
                None if value.is_number() || value.is_boolean() => Field::Plain,
                None => Field::Others,
            })
            .max()
            .unwrap_or(Field::Plain)
    }

    /// Whether text a model wrote may go into `argument`.
    pub fn wording(&self, argument: &str) -> Wording {
        match self.fields.get(argument) {
            Some(Field::Text) if self.judged => Wording::Content,
            // Values only fill in what the statement, which the user fixes, leaves open.
            Some(Field::Own) if self.takes_statement() => Wording::Content,
            Some(_) => Wording::Target,
            None => Wording::Unjudged,
        }
    }

    /// Whether an argument says in a language of its own what is to be done.
    pub fn takes_statement(&self) -> bool {
        self.fields.values().any(|field| *field == Field::Statement)
    }

    /// Whether such an argument is not among the `fixed` ones, so that somebody other than the user would write it.
    pub fn leaves_statement_open(&self, fixed: &serde_json::Map<String, Value>) -> bool {
        let mut fields = self.fields.iter();
        fields.any(|(name, field)| *field == Field::Statement && !fixed.contains_key(name))
    }

    /// Whether it can be called with neither free text nor an address, as an order has to.
    pub fn is_wordless(&self) -> bool {
        let required = self.schema.get("required").and_then(Value::as_array);
        let mut required = required.into_iter().flatten().filter_map(Value::as_str);
        required.all(|name| match self.fields.get(name) {
            Some(field) => *field == Field::Plain,
            None => {
                let kind = self
                    .schema
                    .pointer("/properties")
                    .and_then(|all| all.get(name)?.get("type"));
                matches!(kind.and_then(Value::as_str), Some("integer" | "number" | "boolean"))
            }
        })
    }

    /// The host an argument names as the service to ask; none where the connection's own is asked.
    pub fn target(&self, arguments: &Value) -> Option<String> {
        let (name, _) = self.fields.iter().find(|(_, field)| **field == Field::Address)?;
        let (origin, _) = crate::address::split(arguments.get(name)?.as_str()?)?;
        Some(origin)
    }
}

/// A short mark that no other text has.
pub fn mark(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().take(16).map(|byte| format!("{byte:02x}")).collect()
}

/// `value` with the fields of its objects in order, as services list them in any.
fn sorted(value: &Value) -> Value {
    match value {
        Value::Object(fields) => {
            let mut fields: Vec<_> = fields.iter().map(|(key, value)| (key.clone(), sorted(value))).collect();
            fields.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Array(
                fields
                    .into_iter()
                    .map(|(key, value)| serde_json::json!([key, value]))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
        value => value.clone(),
    }
}

#[cfg(test)]
mod tests;
