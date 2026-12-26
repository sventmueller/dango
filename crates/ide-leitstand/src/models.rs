//! What names the agents' models, read for the role lists (`ide_factory::models`): the models Claude Code offered in
//! an AI tab's last session, Claude Code's settings of the project and the user and `ANTHROPIC_MODEL` of the login
//! shell, Codex's `config.toml` and the model list it caches.

use std::path::{Path, PathBuf};

use ide_factory::models::{Catalog, Sources, catalog};
use ide_factory::routing::Agent;

/// What `agent` offers for a role's entry, with the project at `root` where its settings count, the login shell's
/// environment `login` while it is known and the models Claude Code offered in an AI tab's last session as the caller
/// read them from its own state.
pub fn of(
    agent: &Agent,
    root: Option<&Path>,
    login: Option<&[(String, String)]>,
    told: Vec<(String, Vec<String>)>,
) -> Catalog {
    catalog(agent, &sources(agent, root, login, told))
}

/// The models Claude Code offered in an AI tab's last session, as this process's state holds them.
pub fn told_here() -> Vec<(String, Vec<String>)> {
    let told = ide_core::settings::State::load_user().get(&ide_session::choices::CLAUDE_MODELS);
    told.into_iter().map(|m| (m.value, m.efforts)).collect()
}

fn sources(
    agent: &Agent,
    root: Option<&Path>,
    login: Option<&[(String, String)]>,
    told: Vec<(String, Vec<String>)>,
) -> Sources {
    let env =
        |name: &str| login.and_then(|vars| vars.iter().find(|(key, _)| key == name).map(|(_, value)| value.clone()));
    let read = |path: PathBuf| {
        let text = std::fs::read_to_string(&path);
        ide_core::diag::unless_missing("reading the models an agent is set up with", &path, text)
    };
    let home = ide_core::paths::home();
    match agent {
        Agent::Claude => {
            let user = env("CLAUDE_CONFIG_DIR").map_or_else(|| home.join(".claude"), PathBuf::from);
            let mut files = Vec::new();
            if let Some(root) = root {
                files.push(root.join(".claude/settings.local.json"));
                files.push(root.join(".claude/settings.json"));
            }
            files.push(user.join("settings.json"));
            Sources {
                claude_models: told,
                claude_env_model: env("ANTHROPIC_MODEL"),
                claude_settings: files.into_iter().filter_map(read).collect(),
                ..Sources::default()
            }
        }
        Agent::Codex => {
            let codex = env("CODEX_HOME").map_or_else(|| home.join(".codex"), PathBuf::from);
            Sources {
                codex_config: read(codex.join("config.toml")),
                codex_models: read(codex.join("models_cache.json")),
                ..Sources::default()
            }
        }
        _ => Sources::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_names_its_model_in_its_config_and_claude_in_the_projects_settings() {
        ide_core::paths::set_home(ide_core::testing::scratch("leitstand-models-home").keep());
        let codex = ide_core::paths::home().join(".codex");
        std::fs::create_dir_all(&codex).unwrap();
        std::fs::write(
            codex.join("config.toml"),
            "model = \"gpt-test\"\nmodel_reasoning_effort = \"high\"\n",
        )
        .unwrap();
        let read = of(&Agent::Codex, None, None, Vec::new());
        assert_eq!(read.default_model.as_deref(), Some("gpt-test"));
        assert_eq!(read.default_effort.as_deref(), Some("high"));

        let root = ide_core::testing::scratch("leitstand-models-project");
        std::fs::create_dir_all(root.join(".claude")).unwrap();
        std::fs::write(root.join(".claude/settings.json"), r#"{"model": "opus-test"}"#).unwrap();
        assert_eq!(
            of(&Agent::Claude, Some(&root), None, Vec::new())
                .default_model
                .as_deref(),
            Some("opus-test")
        );
        assert_eq!(
            of(&Agent::Claude, None, None, Vec::new()).default_model,
            None,
            "without the project its settings do not count"
        );
        assert_eq!(of(&Agent::OpenCode, Some(&root), None, Vec::new()), Catalog::default());
    }
}
