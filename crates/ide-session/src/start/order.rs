//! A work order's bounds in each path's own terms (E173 and its table per path, `crate::order`): Claude's
//! `OrderBounds`, Codex's `Confinement` and the own agent's order policy; OpenCode and ACP agents take no role.

use std::path::Path;

use crate::launch::{Common, LaunchError};
pub(crate) use crate::order::Order;
use crate::order::same_folder;
use crate::path::PathKind;

/// What an order needs that the path lacks: a list of domains it may reach, where it can only switch the network
/// on or off.
const ALLOW_LIST: &str = "network allow-list";

/// Refuses an order whose worktree is not `folder`, where its session would work.
pub(crate) fn in_worktree(order: Option<&Order>, folder: &Path) -> Result<(), LaunchError> {
    match order {
        Some(order) if !same_folder(folder, &order.worktree) => Err(LaunchError::Folder {
            folder: folder.to_path_buf(),
            worktree: order.worktree.clone(),
        }),
        _ => Ok(()),
    }
}

/// Refuses an order on `path`, which nothing bounds technically.
pub(crate) fn refuse(path: PathKind, common: &Common) -> Result<(), LaunchError> {
    match common.order {
        Some(_) => Err(LaunchError::NoRole { path }),
        None => Ok(()),
    }
}

/// The Claude launch of an order: its bounds with its frozen configuration in place of the user's choices, and no
/// Remote Control.
pub(crate) fn claude(launch: &mut ide_claude::Launch, common: &Common) -> Result<(), LaunchError> {
    common
        .order
        .as_ref()
        .map_or(Ok(()), |order| claude_order(launch, order))
}

fn claude_order(launch: &mut ide_claude::Launch, order: &Order) -> Result<(), LaunchError> {
    let frozen_settings = match &order.frozen {
        Some(frozen) => frozen_claude_settings(frozen)?,
        None => None,
    };
    launch.order = Some(ide_claude::OrderBounds {
        builds: order.role.builds(),
        asks: !order.refuse_outside,
        worktree: order.worktree.clone(),
        build_dir: order.build_dir.clone(),
        read_roots: order.read_roots.clone(),
        allowed_domains: order.allowed_domains.clone(),
        frozen: order.frozen.clone(),
        frozen_settings,
    });
    launch.permission_mode = None;
    launch.sandbox = false;
    launch.file_checkpoints = false;
    launch.allow_bypass = false;
    launch.remote_control = Some(false);
    // The factory reads an order's result when its turn ends, so the work has to end within it.
    launch.background_after = None;
    Ok(())
}

/// The Codex launch of an order: its confinement in place of the user's mode, on a server of its own.
pub(crate) fn codex(launch: &mut ide_codex::Launch, order: Option<&Order>) -> Result<(), LaunchError> {
    if let Some(order) = order {
        launch.approval = None;
        launch.sandbox = None;
        launch.shared = false;
        launch.confinement = Some(codex_order(order)?);
    }
    Ok(())
}

/// The Codex bounds of an order, or why Codex cannot hold them.
fn codex_order(order: &Order) -> Result<ide_codex::Confinement, LaunchError> {
    if !order.allowed_domains.is_empty() {
        return Err(LaunchError::Unsupported {
            path: PathKind::Codex,
            missing: ALLOW_LIST.to_owned(),
        });
    }
    let instructions = match &order.frozen {
        Some(frozen) => frozen_agents_md(frozen)?,
        None => None,
    };
    let mut untrusted = vec![order.worktree.clone()];
    untrusted.extend(order.repository.iter().cloned());
    Ok(ide_codex::Confinement {
        writes: order.role.builds(),
        write_roots: order.build_dir.iter().cloned().collect(),
        instructions,
        untrusted,
        mcp_servers: order.mcp_servers.clone(),
        barred: Some(ide_core::paths::sign_ins_dir())
            .filter(|folder| folder.exists())
            .into_iter()
            .collect(),
    })
}

/// The own agent's configuration for an order: the order's policy, the build folder reachable besides the worktree,
/// which must be the workspace's project.
#[cfg(feature = "own-agent")]
pub(crate) fn own(config: &mut ide_agent::Config, common: &Common) -> Result<(), LaunchError> {
    let Some(order) = &common.order else {
        return Ok(());
    };
    if !order.allowed_domains.is_empty() {
        return Err(LaunchError::Unsupported {
            path: PathKind::Own,
            missing: ALLOW_LIST.to_owned(),
        });
    }
    if !same_folder(config.workspace.root(), &order.worktree) {
        return Err(LaunchError::Folder {
            folder: config.workspace.root().to_path_buf(),
            worktree: order.worktree.clone(),
        });
    }
    config.policy = ide_agent::Policy::order(order.role.builds());
    let mut allowed = config.workspace.allowed().to_vec();
    allowed.extend(order.build_dir.iter().cloned());
    let mut workspace = config.workspace.clone().allow(&allowed);
    if let Some(frozen) = &order.frozen {
        workspace = workspace.rules_from(frozen);
    }
    if order.refuse_outside {
        workspace = workspace.checkpointed();
    }
    config.workspace = workspace;
    Ok(())
}

/// The text of the frozen file at `path`, `None` without one or when it is blank.
fn frozen_text(path: &Path) -> Result<Option<String>, LaunchError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text).filter(|text| !text.trim().is_empty())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(unreadable(path, &error)),
    }
}

/// Why an order does not start without what the frozen file at `path` bounds it by.
fn unreadable(path: &Path, why: &dyn std::fmt::Display) -> LaunchError {
    LaunchError::Start(splat_i18n::tf(
        "„{}“ ließ sich nicht lesen: {}",
        &[&path.display().to_string(), &why.to_string()],
    ))
}

/// The frozen project settings of Claude: `.claude/settings.json` with `.claude/settings.local.json` over it. One that
/// cannot be read is an error, as the order would run without the rules it denies by.
fn frozen_claude_settings(frozen: &Path) -> Result<Option<serde_json::Value>, LaunchError> {
    let mut rules: [Vec<serde_json::Value>; 2] = [Vec::new(), Vec::new()];
    let mut found = false;
    for name in ["settings.json", "settings.local.json"] {
        let path = frozen.join(".claude").join(name);
        let Some(text) = frozen_text(&path)? else { continue };
        let settings: serde_json::Value = serde_json::from_str(&text).map_err(|error| unreadable(&path, &error))?;
        found = true;
        for (list, key) in rules.iter_mut().zip(["deny", "ask"]) {
            list.extend(settings["permissions"][key].as_array().cloned().unwrap_or_default());
        }
    }
    let [deny, ask] = rules;
    Ok(found.then(|| serde_json::json!({"permissions": {"deny": deny, "ask": ask}})))
}

/// The frozen `AGENTS.md` at the project's root, where Codex reads it for a session in the worktree's root; its
/// `AGENTS.override.md` first, as Codex prefers it, and the `CLAUDE.md` of a project that has neither.
fn frozen_agents_md(frozen: &Path) -> Result<Option<String>, LaunchError> {
    for name in ["AGENTS.override.md", "AGENTS.md", "CLAUDE.md"] {
        if let Some(text) = frozen_text(&frozen.join(name))? {
            return Ok(Some(text));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::order::Role;

    fn scratch(name: &str) -> ide_core::testing::Scratch {
        let dir = ide_core::testing::scratch(&format!("session-start-{name}"));
        std::fs::create_dir_all(dir.join(".claude")).unwrap();
        dir
    }

    fn order(frozen: Option<&Path>) -> Order {
        Order {
            order: "o-1".into(),
            role: Role::Builder,
            worktree: "/data/worktrees/o-1".into(),
            build_dir: None,
            read_roots: Vec::new(),
            allowed_domains: Vec::new(),
            refuse_outside: true,
            frozen: frozen.map(Path::to_path_buf),
            repository: Some("/work/shop".into()),
            mcp_servers: Vec::new(),
        }
    }

    #[test]
    fn claude_takes_the_frozen_folder_with_the_rules_of_its_settings() {
        let frozen = scratch("claude");
        std::fs::write(
            frozen.join(".claude/settings.json"),
            r#"{"permissions": {"allow": ["Bash"], "deny": ["Read(./.env)"]}, "hooks": {}}"#,
        )
        .unwrap();
        std::fs::write(
            frozen.join(".claude/settings.local.json"),
            r#"{"permissions": {"ask": ["Bash(npm publish:*)"]}}"#,
        )
        .unwrap();
        let mut launch = ide_claude::Launch::new("/bin/claude", Vec::new(), "/data/worktrees/o-1");
        claude_order(&mut launch, &order(Some(&frozen))).unwrap();
        let bounds = launch.order.clone().unwrap();
        assert_eq!(bounds.frozen.as_deref(), Some(&*frozen));
        assert_eq!(
            bounds.frozen_settings,
            Some(serde_json::json!({"permissions": {"deny": ["Read(./.env)"], "ask": ["Bash(npm publish:*)"]}}))
        );
        assert!(!bounds.asks, "O1 refuses instead of asking");
        assert_eq!(frozen_claude_settings(&scratch("empty")).unwrap(), None);
    }

    #[test]
    fn an_order_does_not_start_without_the_frozen_rules_it_cannot_read() {
        let frozen = scratch("damaged");
        std::fs::write(
            frozen.join(".claude/settings.json"),
            r#"{"permissions": {"deny": ["Bash""#,
        )
        .unwrap();
        let mut launch = ide_claude::Launch::new("/bin/claude", Vec::new(), "/data/worktrees/o-1");
        let refused = claude_order(&mut launch, &order(Some(&frozen)));
        assert!(matches!(refused, Err(LaunchError::Start(_))), "{refused:?}");
        std::fs::create_dir(frozen.join("AGENTS.md")).unwrap();
        assert!(codex_order(&order(Some(&frozen))).is_err());
    }

    #[test]
    fn codex_reads_the_frozen_agents_md_and_trusts_neither_the_worktree_nor_the_working_copy() {
        let frozen = scratch("codex");
        assert_eq!(codex_order(&order(Some(&frozen))).unwrap().instructions, None);
        std::fs::write(frozen.join("CLAUDE.md"), "Use tabs.\n").unwrap();
        assert_eq!(frozen_agents_md(&frozen).unwrap().as_deref(), Some("Use tabs.\n"));
        std::fs::write(frozen.join("AGENTS.md"), "Run make check.\n").unwrap();
        let bounds = codex_order(&order(Some(&frozen))).unwrap();
        assert_eq!(bounds.instructions.as_deref(), Some("Run make check.\n"));
        assert_eq!(
            bounds.untrusted,
            [
                std::path::PathBuf::from("/data/worktrees/o-1"),
                std::path::PathBuf::from("/work/shop")
            ]
        );
        std::fs::write(frozen.join("AGENTS.override.md"), "Override.\n").unwrap();
        assert_eq!(frozen_agents_md(&frozen).unwrap().as_deref(), Some("Override.\n"));
    }
}
