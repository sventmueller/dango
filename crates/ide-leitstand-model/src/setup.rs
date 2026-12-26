//! The setup of a project before its first order (E227): the check commands found or typed, a trial run of them on
//! the base branch in the gate sandbox, what the worktrees copy along, the sandbox level and the agents ready for
//! each role. Confirming writes `.dango/factory.toml` and confirms its check commands on this Mac (E190), which only a
//! green trial of the same choices allows.

use std::hash::{DefaultHasher, Hash, Hasher};

use ide_core::explain::Explained;
use ide_factory::ids::ConfirmationHash;
use ide_factory::workflow::GateSandbox;
use ide_factory::workflow::edit::{EditError, EditValue, set, set_commands};
use splat_i18n::{t, tf};

use super::words;

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct SetupCommand {
    name: String,
    run: String,
}

impl SetupCommand {
    /// The command `run`, named `name` in the test report.
    pub fn new(name: &str, run: &str) -> SetupCommand {
        SetupCommand {
            name: name.to_string(),
            run: run.to_string(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn run(&self) -> &str {
        &self.run
    }
}

/// A path the worktrees could copy along, with whether it is chosen.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct CopyChoice {
    path: String,
    chosen: bool,
}

impl CopyChoice {
    pub fn new(path: &str, chosen: bool) -> CopyChoice {
        CopyChoice {
            path: path.to_string(),
            chosen,
        }
    }

    /// The path below the project.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Whether the worktrees copy it.
    pub fn chosen(&self) -> bool {
        self.chosen
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trial {
    /// None ran for these choices.
    #[default]
    NotRun,
    Running,
    Passed {
        /// Milliseconds all commands took.
        took: u64,
        /// The tests that ran, where their tools say how many.
        tests: Option<u32>,
    },
    Failed {
        /// Why, in the user's words.
        reason: String,
        /// The end of what it printed.
        excerpt: String,
    },
}

/// The setup of a project whose check commands are not confirmed on this Mac.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Setup {
    commands: Vec<SetupCommand>,
    copy: Vec<CopyChoice>,
    dependencies: Vec<String>,
    sandbox: GateSandbox,
    roles: Vec<String>,
    /// The images of the test services every check command gets.
    #[serde(default)]
    services: Vec<String>,
    /// Includes the service configuration without sending its environment to clients.
    #[serde(default, with = "ide_factory::ids::empty_as_none")]
    gate_hash: Option<ConfirmationHash>,
    trial: Trial,
    /// The choices the trial ran with.
    tried: Option<u64>,
}

impl Setup {
    /// A setup with the commands found, the paths to offer for copying, the path dependencies beside the repository,
    /// the sandbox level and a line per role naming the agent that would run it.
    pub fn new(
        commands: Vec<SetupCommand>,
        copy: Vec<CopyChoice>,
        dependencies: Vec<String>,
        sandbox: GateSandbox,
        roles: Vec<String>,
    ) -> Setup {
        Setup {
            commands,
            copy,
            dependencies,
            sandbox,
            roles,
            services: Vec::new(),
            gate_hash: None,
            trial: Trial::NotRun,
            tried: None,
        }
    }

    /// The same with the workflow file's test services.
    #[must_use]
    pub fn with_rules(mut self, rules: &ide_factory::workflow::rules::Rules) -> Setup {
        self.gate_hash = rules.gate_hash().cloned();
        self.services = rules.services().iter().map(|service| service.image.clone()).collect();
        self
    }

    pub fn matches_rules(&self, rules: &ide_factory::workflow::rules::Rules) -> bool {
        self.gate_hash.as_ref() == rules.gate_hash() && rules.errors().is_empty()
    }

    /// The same with what the project folder offers: the paths to copy and the path dependencies.
    #[must_use]
    pub fn with_offers(mut self, copy: Vec<CopyChoice>, dependencies: Vec<String>) -> Setup {
        self.copy = copy;
        self.dependencies = dependencies;
        self
    }

    /// The images of the test services.
    pub fn services(&self) -> &[String] {
        &self.services
    }

    pub fn commands(&self) -> &[SetupCommand] {
        &self.commands
    }

    pub fn copy(&self) -> &[CopyChoice] {
        &self.copy
    }

    /// The path dependencies beside the repository, which the worktrees reach through links.
    pub fn dependencies(&self) -> &[String] {
        &self.dependencies
    }

    /// The sandbox level of the check commands.
    pub fn sandbox(&self) -> GateSandbox {
        self.sandbox
    }

    /// A line per role.
    pub fn roles(&self) -> &[String] {
        &self.roles
    }

    /// How the trial went for the choices as they are now.
    pub fn trial(&self) -> &Trial {
        if self.tried.is_some_and(|key| key != self.key()) && self.trial != Trial::Running {
            &Trial::NotRun
        } else {
            &self.trial
        }
    }

    /// Takes the user's choices: the command lines in order, which paths are copied and the sandbox level.
    pub fn choose(&mut self, runs: &[String], copied: &[bool], sandbox: GateSandbox) {
        if self.commands.is_empty() && runs.first().is_some_and(|run| !run.trim().is_empty()) {
            self.commands.push(SetupCommand::new("check", ""));
        }
        for (command, run) in self.commands.iter_mut().zip(runs) {
            command.run = run.trim().to_string();
        }
        for (choice, chosen) in self.copy.iter_mut().zip(copied) {
            choice.chosen = *chosen;
        }
        self.sandbox = sandbox;
    }

    /// The trial for the current choices started.
    pub fn started(&mut self) {
        self.trial = Trial::Running;
        self.tried = Some(self.key());
    }

    pub fn started_with(&self, key: u64) -> bool {
        self.trial == Trial::Running && self.tried == Some(key)
    }

    /// The trial that started with the choices `key` ended with `trial`.
    pub fn tried(&mut self, key: u64, trial: Trial) {
        self.trial = trial;
        self.tried = Some(key);
    }

    /// What tells the current choices apart, so a trial counts only for the choices it ran with.
    pub fn key(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.commands.hash(&mut hasher);
        self.chosen().hash(&mut hasher);
        self.sandbox.hash(&mut hasher);
        self.gate_hash
            .as_ref()
            .map_or("", ConfirmationHash::as_str)
            .hash(&mut hasher);
        hasher.finish()
    }

    /// The commands with a command line.
    pub fn runnable(&self) -> Vec<&SetupCommand> {
        self.commands.iter().filter(|c| !c.run.trim().is_empty()).collect()
    }

    /// Whether a trial can start.
    pub fn can_try(&self) -> bool {
        !self.runnable().is_empty() && self.trial != Trial::Running
    }

    /// Whether confirming is allowed: the trial of exactly these choices passed.
    pub fn can_confirm(&self) -> bool {
        matches!(self.trial(), Trial::Passed { .. })
    }

    pub fn chosen(&self) -> Vec<String> {
        self.copy.iter().filter(|c| c.chosen).map(|c| c.path.clone()).collect()
    }

    /// What the worktrees copy where the workflow file lists `listed`: the user decides only about the paths offered.
    pub fn copied(&self, listed: &[String]) -> Vec<String> {
        let left_out = |path: &String| self.copy.iter().any(|c| c.path == *path && !c.chosen);
        let mut paths: Vec<String> = listed.iter().filter(|path| !left_out(path)).cloned().collect();
        for path in self.chosen() {
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
        paths
    }

    /// The workflow file's text with the setup's choices, written into `existing` with its comments and everything
    /// the setup does not show kept.
    pub fn file(&self, existing: Option<&str>) -> Result<String, Explained> {
        let mut text = existing.map_or_else(|| "version = 1\n".to_string(), str::to_string);
        let commands: Vec<_> = (self.runnable().into_iter())
            .map(|c| (c.name.as_str(), c.run.as_str()))
            .collect();
        text = set_commands(&text, &commands).map_err(super::settings::explain_edit)?;
        let parsed = ide_factory::workflow::parse(&text)
            .map_err(|errors| super::settings::explain_edit(EditError::Invalid(errors)))?;
        let listed = parsed.workflow.copy();
        let edit = |text: &str, key: &[&str], value| set(text, key, value).map_err(super::settings::explain_edit);
        let copied = self.copied(listed);
        if copied != listed {
            text = edit(&text, &["worktree", "copy"], EditValue::Texts(copied))?;
        }
        text = edit(&text, &["gates", "sandbox"], EditValue::Text(self.sandbox.key().into()))?;
        Ok(text)
    }

    /// The line under "Probelauf".
    pub fn trial_line(&self) -> String {
        match self.trial() {
            Trial::NotRun => t("Der Probelauf führt die Prüfbefehle einmal auf dem Basis-Branch aus.").into(),
            Trial::Running => t("Probelauf läuft …").into(),
            Trial::Passed { took, tests: Some(n) } => tf(
                "Probelauf bestanden: {} Tests in {}",
                &[&n.to_string(), &words::duration(*took)],
            ),
            Trial::Passed { took, tests: None } => tf("Probelauf bestanden in {}", &[&words::duration(*took)]),
            Trial::Failed { reason, .. } => tf("Probelauf gescheitert: {}", &[reason]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> Setup {
        Setup::new(
            vec![SetupCommand::new("cargo", "cargo test --workspace")],
            vec![CopyChoice::new("node_modules", true), CopyChoice::new(".env", false)],
            vec!["../shared".into()],
            GateSandbox::Strict,
            vec![],
        )
    }

    #[test]
    fn only_a_green_trial_of_the_same_choices_allows_confirming() {
        let mut setup = setup();
        assert!(setup.can_try() && !setup.can_confirm());
        setup.started();
        assert_eq!(setup.trial(), &Trial::Running);
        assert!(!setup.can_try());
        let key = setup.key();
        setup.tried(
            key,
            Trial::Passed {
                took: 1200,
                tests: Some(4),
            },
        );
        assert!(setup.can_confirm());
        setup.choose(&["cargo test".into()], &[true, false], GateSandbox::Strict);
        assert_eq!(setup.trial(), &Trial::NotRun, "the trial ran with another command");
        assert!(!setup.can_confirm());
        setup.choose(&["cargo test --workspace".into()], &[true, false], GateSandbox::Strict);
        assert!(setup.can_confirm(), "back to the choices the trial ran with");
        setup.tried(
            key,
            Trial::Failed {
                reason: "exit 1".into(),
                excerpt: String::new(),
            },
        );
        assert!(!setup.can_confirm());
    }

    #[test]
    fn the_file_holds_the_commands_the_chosen_copies_and_a_looser_sandbox() {
        let mut setup = setup();
        setup.choose(&["make test".into()], &[true, true], GateSandbox::Relaxed);
        let text = setup.file(None).unwrap_or_default();
        let parsed = ide_factory::workflow::parse(&text).map(|p| p.workflow);
        let workflow = parsed.unwrap_or_default();
        assert_eq!(workflow.gates().len(), 1, "{text}");
        assert_eq!(workflow.gates()[0].run, "make test");
        assert_eq!(workflow.copy(), ["node_modules", ".env"]);
        assert_eq!(workflow.sandbox(), Some(GateSandbox::Relaxed));
        let kept = setup.file(Some("# ours\nversion = 1\n")).unwrap_or_default();
        assert!(kept.starts_with("# ours\n"), "{kept}");
    }

    #[test]
    fn a_project_without_a_command_takes_the_typed_one() {
        let mut setup = Setup::default();
        assert!(!setup.can_try());
        setup.choose(&["npm test".into()], &[], GateSandbox::Strict);
        assert_eq!(setup.runnable().len(), 1);
        assert!(setup.can_try());
    }

    #[test]
    fn confirming_an_existing_file_keeps_its_classes_and_its_other_copies() {
        let existing = "version = 1\n\n[worktree]\ncopy = [\"node_modules\", \"fixtures/local.db\"]\n\n\
                    [[gates.command]]\nname = \"e2e\"\nrun = \"make e2e\"\nclasses = [\"high\"]\n";
        let setup = Setup::new(
            vec![SetupCommand::new("e2e", "make e2e")],
            vec![CopyChoice::new("node_modules", true)],
            vec![],
            GateSandbox::Strict,
            vec![],
        );
        let text = setup.file(Some(existing)).unwrap_or_default();
        let workflow = ide_factory::workflow::parse(&text)
            .map(|p| p.workflow)
            .unwrap_or_default();
        assert_eq!(workflow.copy(), ["node_modules", "fixtures/local.db"], "{text}");
        assert_eq!(
            workflow.gates()[0].classes,
            [ide_factory::station::RiskClass::High],
            "{text}"
        );
    }

    #[test]
    fn copies_follow_the_choices_among_those_offered_and_leave_the_others() {
        let mut setup = setup();
        let listed = [".env".to_string(), "fixtures".to_string()];
        assert_eq!(setup.copied(&listed), ["fixtures", "node_modules"]);
        setup.choose(&["cargo test".into()], &[false, false], GateSandbox::Strict);
        let existing = "[worktree]\ncopy = [\"node_modules\"]\n";
        let text = setup.file(Some(existing)).unwrap_or_default();
        assert!(text.starts_with("[worktree]\ncopy = []\n"), "{text}");
        let text = setup.file(None).unwrap_or_default();
        assert!(!text.contains("copy"), "{text}");
    }
}
