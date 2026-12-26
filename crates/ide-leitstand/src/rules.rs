//! The rule set of a folder (B39, E161, E190): the user's defaults tightened by `.dango/factory.toml` and the
//! templates under `.dango/factory/`, read from the user's working copy and never from an order's worktree (E172),
//! with the gate commands `ide-test` detects where the file names none (E110) and the loosenings the user confirmed
//! on this Mac. Only for trusted folders (E22), since the file starts commands; reading blocks and runs on the disk
//! lane.

use std::collections::BTreeMap;
use std::path::Path;

use ide_core::explain::Explain;
use ide_core::settings::{Key, Sharing};
use ide_factory::ids::ConfirmationHash;
use ide_factory::workflow::rules::{Confirmations, Rules};
use ide_factory::workflow::{
    GateCommand, TEMPLATE_DIR, UserDefaults, WORKFLOW_FILE, WorkflowError, WorkflowErrorKind, parse,
};
use ide_factory::{InputKind, Stage};
use ide_test::Tool;

use super::delivery::{AppNews, Delivery};
use super::not_run::NotRun;
use super::state::Folders;
use super::{Back, Leitstand};

/// The user's defaults for orders in every project, kept on this Mac.
pub const DEFAULTS: Key<UserDefaults> = Key::user("factoryDefaults", Sharing::PerMac, UserDefaults::default);

/// The highest stage of phase 13 this build ships; new orders of a folder run in it while ready paths of two vendors
/// can fill builder and reviewer, else in stage 1 (`ide_factory::routing::stage_for`). Only from stage 3 on do orders
/// run side by side (E168, `ide_factory::Regime::parallel_limit`).
pub(super) const HIGHEST: Stage = Stage::Three;

/// The stage new orders of `factory` run in, by the paths it knows and its rules' lists for builder and reviewer.
pub(super) fn stage(factory: &ide_factory::Factory) -> Stage {
    let rules = factory.rules();
    ide_factory::routing::stage_for(
        factory.supply().agents(),
        rules.role(ide_factory::Role::Builder),
        rules.role(ide_factory::Role::Reviewer),
        HIGHEST,
    )
}

/// The rules of the folder at `root` for `defaults` and `confirmed`, with `path` the login shell's PATH.
pub(super) fn load(root: &Path, defaults: &UserDefaults, confirmed: &Confirmations, path: Option<&str>) -> Rules {
    let unreadable = |message: String| {
        let error = WorkflowError {
            key: String::new(),
            line: None,
            column: None,
            kind: WorkflowErrorKind::Syntax { message },
        };
        Rules::invalid(defaults, vec![error])
    };
    let templates = match templates(root) {
        Ok(templates) => templates,
        Err(why) => return unreadable(why.explain()),
    };
    let rules = match std::fs::read_to_string(root.join(WORKFLOW_FILE)) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Rules::new(defaults, None, confirmed),
        Err(error) => unreadable(error.explain()),
        Ok(text) => match parse(&text) {
            Ok(parsed) => Rules::new(defaults, Some(&parsed.workflow), confirmed),
            Err(errors) => Rules::invalid(defaults, errors),
        },
    };
    with_detected(root, path, rules, confirmed).with_templates(templates)
}

/// Resolve the same detected commands when checking the exact file a trial will edit.
pub(super) fn with_detected(root: &Path, path: Option<&str>, rules: Rules, confirmed: &Confirmations) -> Rules {
    let commands = if rules.has_gates() {
        Vec::new()
    } else {
        detected(root, path)
    };
    rules.with_detected(commands, confirmed)
}

/// The command that runs every test of `tool` in the gate sandbox, whose output names how many ran.
fn command(tool: Tool) -> &'static str {
    match tool {
        Tool::Cargo => "cargo test --workspace",
        Tool::Nextest => "cargo nextest run --workspace",
        Tool::Go => "go test ./...",
        Tool::Pytest => "python3 -m pytest",
        Tool::Vitest => "npx vitest run",
        Tool::Jest => "npx jest",
        Tool::Bun => "bun run test",
    }
}

/// The gate commands of the tools `ide-test` finds in the project, each run in the tool's folder.
fn detected(root: &Path, path: Option<&str>) -> Vec<GateCommand> {
    ide_test::tools(root, path)
        .into_iter()
        .map(|(tool, folder)| {
            let below = folder.strip_prefix(root).unwrap_or(&folder).to_string_lossy();
            let run = if below.is_empty() {
                command(tool).to_string()
            } else {
                format!("cd {} && {}", ide_core::shell_quote::quote(&below), command(tool))
            };
            GateCommand {
                name: tool.name().to_string(),
                run,
                classes: Vec::new(),
            }
        })
        .collect()
}

/// The prompt templates of the project by file name, such as `build.md`, or which one could not be read: the built-in
/// one in its place would leave the project's instructions out.
fn templates(root: &Path) -> Result<BTreeMap<String, String>, NotRun> {
    let unread = |place: &str, source| NotRun::Template {
        place: place.into(),
        source,
    };
    let entries = match std::fs::read_dir(root.join(TEMPLATE_DIR)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(unread(TEMPLATE_DIR, error)),
    };
    let mut templates = BTreeMap::new();
    for entry in entries {
        let path = entry.map_err(|error| unread(TEMPLATE_DIR, error))?.path();
        let Some(name) = path.file_name().filter(|_| path.extension().is_some_and(|x| x == "md")) else {
            continue;
        };
        let name = name.to_string_lossy().into_owned();
        let text = std::fs::read_to_string(&path).map_err(|error| unread(&name, error))?;
        templates.insert(name, text);
    }
    Ok(templates)
}

impl Back {
    /// Tells the Leitstand that the user's settings `names` were written, from any thread.
    pub fn settings_changed(&self, names: &[String]) {
        if names.iter().any(|name| name == DEFAULTS.declared().name) {
            self.deliver(Delivery::App(AppNews::Settings));
        }
    }
}

impl Leitstand {
    /// The user's defaults: as the client sent them last where it sends them, else as the settings hold them.
    pub(super) fn defaults(&self) -> UserDefaults {
        if let Some(sent) = self.sent_defaults.borrow().as_ref() {
            return sent.clone();
        }
        ide_core::settings::Settings::load_user().get(&DEFAULTS)
    }

    /// Takes `defaults` as the user's from now on, as a client sent them, and reads every folder's rules again with
    /// them; the settings file is no longer read.
    pub fn take_defaults(&self, defaults: UserDefaults) {
        *self.sent_defaults.borrow_mut() = Some(defaults);
        self.reload_all_rules();
    }

    /// Reads the rules of `root` again and hands them to its factory when they differ from what it holds.
    pub fn reload_rules(&self, root: &Path) {
        let Some(confirmed) = self.folders.borrow().get(root).map(|f| f.confirmations.clone()) else {
            return;
        };
        if !self.bridge.services().is_trusted(root) {
            return;
        }
        let root = root.to_path_buf();
        let defaults = self.defaults();
        let back = self.back();
        self.bridge.with_environment(move |login| {
            let queued = ide_core::lane::DISK.try_run(move || {
                let path = login
                    .iter()
                    .find(|(name, _)| name == "PATH")
                    .map(|(_, value)| value.as_str());
                let rules = load(&root, &defaults, &confirmed, path);
                back.deliver(Delivery::Input(root, Box::new(InputKind::Rules(Box::new(rules)))));
            });
            if queued.is_err() {
                ide_core::diag::report("reading a workflow file", "the disk lane took no more work");
            }
        });
    }

    pub(super) fn reload_all_rules(&self) {
        for root in self.folders.roots() {
            self.reload_rules(&root);
        }
    }

    /// Stores the confirmation `hash` for `root` on this Mac and reads the rules again with it.
    pub(super) fn confirm(&self, root: &Path, hash: ConfirmationHash) {
        let (project, confirmations) = {
            let mut folders = self.folders.borrow_mut();
            let Some(folder) = folders.get_mut(root) else { return };
            folder.confirmations.add(hash);
            (folder.project.clone(), folder.confirmations.clone())
        };
        let queued = ide_core::lane::DISK.try_run(move || super::store::save_confirmations(&project, &confirmations));
        if queued.is_err() {
            ide_core::diag::report("keeping a confirmation", "the disk lane took no more work");
        }
        self.reload_rules(root);
    }
}

impl Folders {
    /// Whether `rules` would change what the factory of `root` holds, so an unchanged file leaves no step behind.
    pub(super) fn rules_differ(&self, root: &Path, rules: &Rules) -> bool {
        self.borrow()
            .get(root)
            .is_none_or(|folder| folder.factory.rules() != rules || folder.factory.regime().errors() != rules.errors())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> ide_core::testing::Scratch {
        let dir = ide_core::testing::scratch(&format!("leitstand-rules-{name}"));
        std::fs::create_dir_all(dir.join(".dango/factory")).unwrap();
        dir
    }

    #[test]
    fn the_file_its_templates_and_the_detected_tools_make_the_rules() {
        let root = folder("file");
        std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
        let defaults = UserDefaults::default();
        let detected = load(&root, &defaults, &Confirmations::default(), None);
        assert!(detected.gates_detected() && detected.has_gates() && !detected.gates_confirmed());
        std::fs::write(
            root.join(WORKFLOW_FILE),
            "[[gates.command]]\nname = \"check\"\nrun = \"make check\"\n",
        )
        .unwrap();
        std::fs::write(root.join(".dango/factory/build.md"), "Build {{title}}").unwrap();
        let first = load(&root, &defaults, &Confirmations::default(), None);
        assert!(!first.gates_detected() && first.errors().is_empty());
        let confirmed = Confirmations::new(first.gate_hash().cloned());
        let rules = load(&root, &defaults, &confirmed, None);
        assert!(rules.gates_confirmed());
        assert_ne!(rules.hash(), Rules::new(&defaults, None, &confirmed).hash());
    }

    #[test]
    fn an_invalid_file_gives_its_errors_and_none_of_its_rules() {
        let root = folder("invalid");
        std::fs::write(root.join(WORKFLOW_FILE), "[[gates.command]\n").unwrap();
        let rules = load(&root, &UserDefaults::default(), &Confirmations::default(), None);
        assert!(!rules.errors().is_empty());
        assert!(!rules.has_gates());
    }

    #[test]
    fn a_template_that_cannot_be_read_makes_the_rules_invalid() {
        let root = folder("template");
        std::fs::write(root.join(".dango/factory/build.md"), [0xff, 0xfe]).unwrap();
        let rules = load(&root, &UserDefaults::default(), &Confirmations::default(), None);
        assert!(
            matches!(&rules.errors()[0].kind, WorkflowErrorKind::Syntax { message } if message.starts_with("build.md"))
        );
    }
}
