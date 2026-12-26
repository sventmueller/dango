//! Setting up a worktree the app made for a thread (E573): the tasks of the project's `tasks.json` that ask for it run
//! in a terminal of the worktree behind the thread; without one, what `[worktree]` of the factory's workflow file asks.
//! Only in a trusted folder (E22).

use std::io;
use std::path::Path;

use ide_core::explain::Explained;
use ide_leitstand::WorktreeSetup;
use ide_project::tasks;
use ide_project::variables::Variables;
use objc2::MainThreadOnly;
use splat_i18n::tf;

use super::ThreadTree;
use crate::window::WindowController;

/// Sets up `tree`, just made from the working copy `root` of `controller`.
pub(crate) fn begin(controller: &WindowController, root: &Path, tree: &ThreadTree) {
    let env = crate::environment::get().map(<[_]>::to_vec).unwrap_or_default();
    let (back, id) = (controller.context().back(), controller.id().get());
    let (root, tree, title) = (root.to_path_buf(), tree.path.clone(), tree.title.clone());
    let named = title.clone();
    let started = crate::util::spawn("worktree-setup", move || {
        if !crate::trust::is_trusted_on_disk(&root) {
            return;
        }
        let line = line_for(&root, &ide_core::paths::data_dir(), &tree, env);
        crate::util::main_soon(move || {
            back.with(|cx| {
                let controller = cx.windows().get(id).filter(|controller| !controller.is_closed());
                if let Some(controller) = controller {
                    run(&controller, &tree, &title, line);
                }
            });
        });
    });
    if let Err(why) = started {
        warn(controller, &named, &why.0);
    }
}

/// The line that sets up the worktree `tree` of the project `root`, its files copied; none when the project asks
/// nothing. An error says why there is none, in the user's words.
fn line_for(
    root: &Path,
    data_dir: &Path,
    tree: &Path,
    env: Vec<(String, String)>,
) -> Result<Option<String>, Explained> {
    let (found, problems) = tasks::load(root, &ide_core::identity().project_dir(root), data_dir, true);
    for problem in problems {
        crate::diag::report("tasks", format!("{}: {}", problem.file.display(), problem.why));
    }
    let asked: Vec<_> = found.iter().filter(|task| task.sets_up_worktrees).collect();
    if asked.is_empty() {
        let setup = WorktreeSetup::of(root)?;
        setup.copy_into(root, tree).map_err(|error| Explained::of(&error))?;
        return Ok(setup.command().map(|line| format!("/bin/sh -c {}", tasks::quote(line))));
    }
    let (git_sha, git_branch) = tasks::git_head(tree);
    let variables = Variables {
        workspace_folder: root.to_path_buf(),
        worktree_root: Some(tree.to_path_buf()),
        git_sha,
        git_branch,
        env,
        ..Variables::default()
    };
    let lines = asked
        .into_iter()
        .map(|task| {
            tasks::command_line(task, &variables).map_err(|error| {
                Explained(tf(
                    "Der Task „{}“ startet nicht: {}",
                    &[&task.label, &crate::tasks::explain(&error)],
                ))
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(tasks::in_turn(&lines))
}

/// `line` for the terminal of `tree`, which runs in that folder or not at all: a terminal whose folder is gone starts in
/// the user's home. An error when it is gone already.
fn only_in(tree: &Path, line: &str) -> Result<String, Explained> {
    if ide_ui_common::disk::folder_gone(tree) {
        return Err(Explained::of(&io::Error::from(io::ErrorKind::NotFound)));
    }
    Ok(format!("cd {} && {line}", tasks::quote(&tree.display().to_string())))
}

fn run(controller: &WindowController, tree: &Path, title: &str, line: Result<Option<String>, Explained>) {
    match line.and_then(|line| line.map(|line| only_in(tree, &line)).transpose()) {
        Ok(None) => {}
        Ok(Some(line)) => {
            let opened = controller
                .tabs()
                .open_quietly(|| crate::terminal::open_with(controller, tree, Some(line)));
            if let Some(tab) = opened {
                controller.tabs().set_title(tab, &tf("Einrichtung von „{}“", &[title]));
            }
        }
        Err(why) => warn(controller, title, &why.0),
    }
}

fn warn(controller: &WindowController, title: &str, why: &str) {
    ide_ui_common::alert::warn(
        controller.mtm(),
        &tf("Der Worktree „{}“ ist nicht eingerichtet.", &[title]),
        why,
    );
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use ide_core::testing::{Scratch, scratch};

    use super::*;

    struct Project {
        dir: Scratch,
        root: PathBuf,
        tree: PathBuf,
    }

    fn project(name: &str) -> Project {
        let dir = scratch(name);
        let (root, tree) = (dir.join("root"), dir.join("tree"));
        for folder in [root.join(".vscode"), tree.clone(), dir.join("data")] {
            std::fs::create_dir_all(folder).unwrap();
        }
        Project { dir, root, tree }
    }

    fn line_of(project: &Project) -> Result<Option<String>, Explained> {
        line_for(&project.root, &project.dir.join("data"), &project.tree, Vec::new())
    }

    const ASKS: &str = r#""runOptions": {"runOn": "worktreeCreate"}"#;

    #[test]
    fn a_project_that_asks_nothing_gets_no_terminal() {
        assert_eq!(line_of(&project("setup-none")), Ok(None));
    }

    #[test]
    fn the_tasks_that_ask_for_it_run_in_order_before_the_factory_s_setup() {
        let project = project("setup-tasks");
        let file = project.root.join(ide_factory::workflow::WORKFLOW_FILE);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "version = 1\n[worktree]\nsetup = \"make 'it'\"\n").unwrap();
        assert_eq!(
            line_of(&project),
            Ok(Some(format!("/bin/sh -c {}", tasks::quote("make 'it'"))))
        );
        let tasks = format!(
            r#"{{"tasks": [{{"label": "one", "type": "shell", "command": "echo 1", {ASKS}}},
                {{"label": "never", "type": "shell", "command": "echo no"}},
                {{"label": "two", "type": "shell", "command": "echo 2", {ASKS}}}]}}"#
        );
        std::fs::write(project.root.join(".vscode/tasks.json"), tasks).unwrap();
        let line = line_of(&project).unwrap().unwrap();
        let (one, two) = (line.find("echo 1").unwrap(), line.find("echo 2").unwrap());
        assert!(
            one < two && !line.contains("echo no") && !line.contains("make"),
            "{line}"
        );
    }

    #[test]
    fn a_line_runs_in_the_worktree_and_nowhere_else() {
        let project = project("setup-folder");
        let run = |line: &str| {
            let shell = std::process::Command::new("/bin/sh")
                .args(["-c", line])
                .current_dir(&*project.dir)
                .output();
            String::from_utf8(shell.unwrap().stdout).unwrap()
        };
        let line = only_in(&project.tree, "/bin/sh -c 'pwd; echo ran'").unwrap();
        let said = run(&line);
        assert!(said.contains("/tree\n") && said.ends_with("ran\n"), "{said}");
        std::fs::remove_dir(&project.tree).unwrap();
        assert_eq!(run(&line), "", "the folder went before the terminal started");
        assert!(only_in(&project.tree, "echo ran").is_err());
    }

    #[test]
    fn a_task_that_cannot_run_says_why() {
        let project = project("setup-fails");
        let tasks = format!(r#"{{"tasks": [{{"label": "x", "type": "shell", "command": "cat ${{file}}", {ASKS}}}]}}"#);
        std::fs::write(project.root.join(".vscode/tasks.json"), tasks).unwrap();
        assert!(line_of(&project).unwrap_err().0.contains("${file}"));
    }
}
