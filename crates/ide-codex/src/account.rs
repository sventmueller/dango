//! The account Codex is signed in with.

use crate::protocol::AccountInfo;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Account {
    ApiKey,
    /// With a ChatGPT account, whose plan sets the usage limits.
    ChatGpt {
        email: Option<String>,
        /// The plan, such as `plus` or `pro`.
        plan: String,
    },
    /// Through a cloud provider, such as `amazonBedrock` or `gcp`.
    Provider(String),
}

impl Account {
    /// The account an `account/read` answer's `account` stands for.
    pub(crate) fn from_info(info: &AccountInfo) -> Option<Account> {
        Some(match info.kind.as_deref()? {
            "apiKey" => Account::ApiKey,
            "chatgpt" => Account::ChatGpt {
                email: info.email.clone(),
                plan: info.plan_type.clone().unwrap_or_default(),
            },
            other => Account::Provider(other.to_string()),
        })
    }

    /// Whether use counts against a plan's limits rather than being billed per token (E57).
    pub fn is_subscription(&self) -> bool {
        matches!(self, Account::ChatGpt { .. })
    }
}
