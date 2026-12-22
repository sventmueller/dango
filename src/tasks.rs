//! Running the tasks of `tasks.json` (E374): "Task ausführen …" offers the tasks of the window's folder in a palette,
//! "Letzten Task wiederholen" runs the last one again with the variables as they are then. A task runs as a line typed
//! into a new terminal of the workspace, which in a remote workspace is a shell on its server; with the shell's marks
//! it becomes a block of its own.

use std::cell::{OnceCell, RefCell};
use std::path::{Path, PathBuf};

use ide_project::tasks::{self, LineError, Origin, Task};
use ide_project::variables::{VariableError, Variables};
use ide_ui_terminal::palette::Entry;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSMenuItem, NSMenuItemValidation};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::{t, tf};

use crate::util::{guarded, item, separator};
use crate::window::WindowController;

/// The tasks offered and run, by window.
#[derive(Default)]
pub(crate) struct Tasks {
    target: OnceCell<Retained<TaskTarget>>,
    /// The tasks the palette offers, with the window it was opened over.
    offered: RefCell<Option<(u64, Vec<Task>)>>,
    /// The task each window ran last.
    last: RefCell<Vec<(u64, Task)>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `TaskTarget` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDETaskTarget"]
    pub(crate) struct TaskTarget;

    unsafe impl NSObjectProtocol for TaskTarget {}

    unsafe impl NSMenuItemValidation for TaskTarget {
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            guarded(false, || {
                let Some(controller) = MainThreadMarker::new().and_then(crate::window::frontmost) else {
                    return false;
                };
                let has_folder = controller.folder().project_root().is_some();
                if item.action() == Some(sel!(ideRunLastTask:)) {
                    has_folder && last_of(&controller).is_some()
                } else {
                    has_folder
                }
            })
        }
    }

    impl TaskTarget {
        #[unsafe(method(ideRunTask:))]
        fn run_task(&self, _sender: Option<&AnyObject>) {
            guarded((), || front(offer));
        }

        #[unsafe(method(ideRunLastTask:))]
        fn run_last_task(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                front(|controller| {
                    if let Some(task) = last_of(controller) {
                        run(controller, &task);
                    }
                });
            });
        }
    }
);

/// `debug_menu` with the task commands at its end, which the command palette lists as well.
pub(crate) fn with_menu_items(
    mtm: MainThreadMarker,
    debug_menu: Retained<NSMenuItem>,
    tasks: &Tasks,
) -> Retained<NSMenuItem> {
    let Some(menu) = debug_menu.submenu() else {
        return debug_menu;
    };
    let target = tasks.target.get_or_init(|| {
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![TaskTarget::alloc(mtm), init] }
    });
    menu.addItem(&separator(mtm));
    for (title, action) in [
        (t("Task ausführen …"), sel!(ideRunTask:)),
        (t("Letzten Task wiederholen"), sel!(ideRunLastTask:)),
    ] {
        let entry = item(mtm, title, Some(action), "");
        crate::util::set_target(&entry, target);
        menu.addItem(&entry);
    }
    debug_menu
}

fn front(f: impl FnOnce(&WindowController)) {
    if let Some(controller) = MainThreadMarker::new().and_then(crate::window::frontmost) {
        f(&controller);
    }
}

fn last_of(controller: &WindowController) -> Option<Task> {
    let id = controller.id().get();
    let last = controller.context().tasks().last.borrow();
    last.iter()
        .find(|(window, _)| *window == id)
        .map(|(_, task)| task.clone())
}

/// Whether the folder `root` may run what it configures: trusted, or a remote workspace allowed to run programs on its
/// server (E22).
fn allowed(root: &Path) -> bool {
    crate::debug::runs_there(root).unwrap_or_else(|| crate::project::is_trusted(root))
}

/// The tasks of `controller`'s folder in a palette; the one chosen runs.
fn offer(controller: &WindowController) {
    let mtm = controller.mtm();
    let Some(root) = controller.folder().project_root() else {
        return;
    };
    let project_dir = ide_core::identity().project_dir(&root);
    let data_dir = ide_core::paths::data_dir();
    let (found, problems) = tasks::load(&root, &project_dir, &data_dir, allowed(&root));
    for problem in &problems {
        crate::diag::report("tasks", format!("{}: {}", problem.file.display(), problem.why));
    }
    if found.is_empty() {
        let detail = match problems.first() {
            Some(problem) => tf(
                "{} ist ungültig: {}",
                &[&problem.file.display().to_string(), &problem.why.to_string()],
            ),
            None => tf(
                "Tasks stehen in {} oder in {}.",
                &[
                    &project_dir.join(tasks::FILE).display().to_string(),
                    &data_dir.join(tasks::FILE).display().to_string(),
                ],
            ),
        };
        ide_ui_common::alert::warn(mtm, t("Keine Tasks"), &detail);
        return;
    }
    let entries = found
        .iter()
        .enumerate()
        .map(|(tag, task)| Entry {
            title: task.label.clone(),
            hidden: task.command.clone(),
            shortcut: origin_name(task.origin).to_string(),
            tag,
        })
        .collect();
    *controller.context().tasks().offered.borrow_mut() = Some((controller.id().get(), found));
    crate::window::open_palette(controller, t("Task suchen"), entries, chosen);
}

fn origin_name(origin: Origin) -> &'static str {
    match origin {
        Origin::Project => t("Projekt"),
        Origin::Imported => "VS Code",
        Origin::Global => t("Eigene"),
    }
}

/// Runs the task the palette's entry `tag` stands for, in the window the palette was opened over.
fn chosen(tag: usize) {
    front(|controller| {
        let offered = controller.context().tasks().offered.borrow_mut().take();
        let task = offered
            .filter(|(window, _)| *window == controller.id().get())
            .and_then(|(_, mut found)| (tag < found.len()).then(|| found.swap_remove(tag)));
        if let Some(task) = task {
            run(controller, &task);
        }
    });
}

/// Runs `task` in a new terminal of `controller`'s workspace, in its folder, and remembers it as the window's last.
fn run(controller: &WindowController, task: &Task) {
    let Some(root) = controller.folder().project_root() else {
        return;
    };
    if task.origin != Origin::Global && !allowed(&root) {
        ide_ui_common::alert::warn(
            controller.mtm(),
            &tf(
                "Der Task „{}“ startet nicht: {}",
                &[&task.label, t("Der Ordner ist nicht vertrauenswürdig.")],
            ),
            "",
        );
        return;
    }
    let line = match tasks::command_line(task, &variables(controller, &root)) {
        Ok(line) => line,
        Err(error) => {
            let why = explain(&error);
            ide_ui_common::alert::warn(
                controller.mtm(),
                &tf("Der Task „{}“ startet nicht: {}", &[&task.label, &why]),
                "",
            );
            return;
        }
    };
    {
        let id = controller.id().get();
        let mut last = controller.context().tasks().last.borrow_mut();
        last.retain(|(window, _)| *window != id);
        last.push((id, task.clone()));
    }
    if let Some(tab) = crate::terminal::open_with(controller, &root, Some(line)) {
        controller.set_tab_title(tab, &task.label);
    }
}

/// What the variables stand for in `controller`'s window: its folder, the editor in front and the repository, with
/// the paths of the machine a remote workspace runs on.
fn variables(controller: &WindowController, root: &Path) -> Variables {
    let there = |path: &Path| -> PathBuf {
        match crate::window::remote_of(controller) {
            None => path.to_path_buf(),
            Some(remote) => ide_remote::registry::path_map(root)
                .and_then(|map| map.to_there(path))
                .unwrap_or_else(|| {
                    let relative = path.strip_prefix(&remote.base).unwrap_or(path);
                    Path::new(&remote.target().folder).join(relative)
                }),
        }
    };
    let caret = ide_ui_editor::focused_editor(controller).map(|view| ide_ui_editor::caret(&view));
    let (git_sha, git_branch) = tasks::git_head(root);
    let env = match crate::window::remote_of(controller) {
        None => crate::environment::get().map(<[_]>::to_vec).unwrap_or_default(),
        Some(_) => Vec::new(),
    };
    let caret = caret.unwrap_or_default();
    Variables {
        workspace_folder: there(root),
        file: caret.path.as_deref().map(there),
        line: caret.path.is_some().then_some(caret.line),
        column: caret.path.is_some().then_some(caret.column),
        selected_text: caret.selection,
        symbol: caret.symbol,
        git_sha,
        git_branch,
        env,
    }
}

fn explain(error: &LineError) -> String {
    let LineError::Variable(error) = error else {
        return t("Ein eingesetzter Wert enthält ein Steuerzeichen.").to_string();
    };
    match error {
        VariableError::Unclosed(_) => t("Eine Variable ist nicht geschlossen.").to_string(),
        VariableError::NeedsFile(name) => tf("{} braucht eine offene Datei.", &[&format!("${{{name}}}")]),
        VariableError::Unsupported(name) => tf("{} kennt die App nicht.", &[&format!("${{{name}}}")]),
    }
}

#[cfg(test)]
mod tests;
