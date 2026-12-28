//! Which agents this Mac has, as the disk says: programs looked up in the login shell's PATH, what the app installed
//! and the registry it keeps, and whether Codex and OpenCode speak the protocols of their own. This may take seconds,
//! since a folder of the PATH may lie on a network volume and the programs are asked for their versions.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::SystemTime;

use ide_acp::Installs;
use ide_acp::launch::Origin;
use ide_acp::register::{self, PRESETS, Preset};
use ide_session::agents::{CODEX_PRESET, OPENCODE_PRESET};
use ide_session::prepare::OwnProtocol;
use ide_ui_agent::AcpAgent;

/// What the disk said when it was asked last.
#[derive(Debug, Default)]
pub(super) struct Found {
    /// Whether the login shell's environment was known, without which no program is looked for.
    pub(super) searched: bool,
    pub(super) claude: Option<PathBuf>,
    pub(super) presets: BTreeMap<&'static str, Have>,
    /// How the agents with a protocol of their own stand with it, by their presets' ids.
    pub(super) own: BTreeMap<&'static str, OwnProtocol>,
    /// The ids, names and versions of the agents installed from the registry beyond the presets.
    pub(super) installed: Vec<(String, String, String)>,
    /// How many agents the kept registry lists and from when it is.
    pub(super) register: Option<(usize, SystemTime)>,
}

/// What is there of a preset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Have {
    OnPath,
    Installed {
        version: String,
        /// The version a rollback returns to.
        previous: Option<String>,
    },
    /// It starts another way.
    Ready,
    Missing,
}

impl Found {
    /// Asks the disk, with the login shell's environment `env` if it is known; blocks.
    pub(super) fn look(env: Option<&[(String, String)]>) -> Found {
        let installs = super::installs();
        let mut found = Found {
            searched: env.is_some(),
            ..Found::default()
        };
        if let Some(env) = env {
            found.claude = ide_ui_agent::claude_program(env);
            for preset in PRESETS.iter().filter(|preset| preset.offered) {
                let have = Have::of(preset, env, &installs);
                found.presets.insert(preset.id, have);
            }
            found.own = BTreeMap::from([
                (CODEX_PRESET, OwnProtocol::of_codex(env)),
                (OPENCODE_PRESET, OwnProtocol::of_opencode(env)),
            ]);
        }
        if let Some((register, at)) = ide_session::install::cached_register() {
            found.register = Some((register.entries.len(), at));
            let others = register.entries.iter().filter(|e| register::preset(&e.id).is_none());
            found.installed = others
                .filter_map(|e| Some((e.id.clone(), e.name.clone(), installs.current(&e.id)?.0.version)))
                .collect();
        }
        found
    }
}

impl Have {
    fn of(preset: &'static Preset, env: &[(String, String)], installs: &Installs) -> Have {
        let home = ide_core::home();
        let launch = ide_session::prepare::launch_of(&AcpAgent::of_preset(preset), env, &home, true);
        match launch.map(|launch| launch.origin) {
            Some(Origin::OnPath) => Have::OnPath,
            Some(Origin::Installed { version, .. }) => Have::Installed {
                version,
                previous: installs.previous(preset.id).map(|previous| previous.version),
            },
            Some(_) => Have::Ready,
            None => Have::Missing,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn claude_is_found_on_the_login_shells_path() {
        let dir = ide_core::testing::scratch("agents-claude");
        let program = dir.join("claude");
        std::fs::write(&program, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let env = [("PATH".to_string(), dir.path().display().to_string())];
        let found = Found::look(Some(&env));
        assert_eq!(found.claude, Some(program));
        let offered = PRESETS.iter().filter(|preset| preset.offered).count();
        assert_eq!(found.presets.len(), offered, "every offered agent has a state");
        assert_eq!(found.own[CODEX_PRESET], OwnProtocol::Missing);
    }

    #[test]
    fn without_the_login_shells_environment_no_program_is_looked_for() {
        let found = Found::look(None);
        assert!(!found.searched && found.claude.is_none() && found.presets.is_empty());
    }
}
