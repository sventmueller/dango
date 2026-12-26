//! What the agent's own CLI offers beside the settings of a session: its models, its slash commands and its output
//! styles.

use ide_core::json::{As, List, named_fields};
use serde::{Deserialize, Serialize};

/// A model the agent's own CLI offers.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ModelChoice {
    /// What switching to it takes.
    pub value: String,
    /// What the user reads.
    pub name: String,
    /// What it is good for.
    pub description: String,
    /// The effort levels it takes; none where the CLI does not say.
    pub efforts: Vec<String>,
}

named_fields! {
    /// A slash command with what it does, empty where the CLI does not say.
    pub(crate) OfferedCommand { name: String, description: String }
}

/// What the agent's own CLI offers beside the settings an ACP agent's session lists: its models, its slash commands
/// and its output styles.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Offer {
    pub models: Vec<ModelChoice>,
    /// The slash commands, by name, with what each does where the CLI says it.
    #[serde(with = "As::<List<OfferedCommand>>")]
    pub commands: Vec<(String, String)>,
    pub output_style: Option<String>,
    pub output_styles: Vec<String>,
}

impl Offer {
    pub(crate) fn of_claude(caps: ide_claude::Capabilities) -> Offer {
        let commands = if caps.commands.is_empty() {
            caps.slash_commands.into_iter().map(|c| (c, String::new())).collect()
        } else {
            caps.commands.into_iter().map(|c| (c.name, c.description)).collect()
        };
        Offer {
            models: caps
                .models
                .into_iter()
                .map(|m| ModelChoice {
                    value: m.value,
                    name: m.display_name,
                    description: m.description,
                    efforts: m.supported_effort_levels,
                })
                .collect(),
            commands,
            output_style: caps.output_style,
            output_styles: caps.output_styles,
        }
    }

    /// The output style in effect and the ones to choose from, once the CLI announced one.
    pub fn styles(&self) -> Option<(String, Vec<String>)> {
        let current = self.output_style.clone()?;
        Some((current, self.output_styles.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_commands_the_cli_describes_go_before_its_bare_list() {
        let mut caps = ide_claude::Capabilities::default();
        caps.slash_commands = vec!["compact".into()];
        assert_eq!(
            Offer::of_claude(caps.clone()).commands,
            [("compact".to_string(), String::new())]
        );
        let mut review = ide_claude::control::CommandInfo::default();
        review.name = "review".into();
        review.description = "Reviews".into();
        caps.commands = vec![review];
        assert_eq!(
            Offer::of_claude(caps).commands,
            [("review".to_string(), "Reviews".to_string())]
        );
    }
}
