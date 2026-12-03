//! An app's windows as places on screen, each with its workspaces in the order the user keeps them, of which one
//! shows, each under the folder's name or one the user gave it; where a folder opens, and the branch a workspace's
//! row names.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::ordered::{Keyed, Ordered};

/// A workspace of a window, by its id, with the name the user gave it.
#[derive(Debug)]
pub struct Member {
    id: u64,
    name: RefCell<Option<String>>,
}

impl Keyed for Member {
    type Id = u64;

    fn key(&self) -> u64 {
        self.id
    }
}

impl Member {
    /// Workspace `id` under `name`, or the folder's without one.
    pub fn new(id: u64, name: Option<String>) -> Member {
        Member {
            id,
            name: RefCell::new(name.as_deref().and_then(clean_name)),
        }
    }

    /// The workspace's id.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The name the user gave it; `None` shows the folder's.
    pub fn name(&self) -> Option<String> {
        self.name.borrow().clone()
    }
}

/// The name a user typed, without the spaces around it; none for an empty one, which goes back to the folder's.
pub fn clean_name(name: &str) -> Option<String> {
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// The workspaces of one window, in their order, with the one that shows.
#[derive(Clone, Default)]
pub struct Window {
    workspaces: Ordered<Member>,
}

impl Window {
    /// A window of the one workspace `id`, which shows.
    pub fn of(id: u64) -> Window {
        let mut window = Window::default();
        window.add(id, None);
        window
    }

    /// The workspaces in their order.
    pub fn members(&self) -> &[Rc<Member>] {
        self.workspaces.items()
    }

    /// The ids of the workspaces in their order.
    pub fn ids(&self) -> Vec<u64> {
        self.workspaces.ids()
    }

    /// The workspace that shows.
    pub fn selected(&self) -> Option<u64> {
        self.workspaces.selected_id()
    }

    /// Whether workspace `id` is one of them.
    pub fn contains(&self, id: u64) -> bool {
        self.workspaces.contains(id)
    }

    /// How many workspaces it has.
    pub fn len(&self) -> usize {
        self.workspaces.len()
    }

    /// Whether it has none left.
    pub fn is_empty(&self) -> bool {
        self.workspaces.is_empty()
    }

    /// Adds workspace `id` after the one that shows, or at the end, showing it if none does; one already there stays
    /// where it is.
    pub fn add(&mut self, id: u64, name: Option<String>) {
        if self.contains(id) {
            return;
        }
        self.workspaces.insert_after_selected(Rc::new(Member::new(id, name)));
        if self.workspaces.selected_id().is_none() {
            self.workspaces.select(id);
        }
    }

    /// Adds workspace `id` at the end, as a launch puts the workspaces back in their order.
    pub fn push(&mut self, id: u64, name: Option<String>) {
        if !self.contains(id) {
            self.workspaces.push(Rc::new(Member::new(id, name)));
        }
    }

    /// Makes `id` the workspace that shows, if it is one.
    pub fn select(&mut self, id: u64) {
        self.workspaces.select(id);
    }

    /// Takes workspace `id` out; the one that shows next, its neighbour after it, else before it, when it showed.
    pub fn remove(&mut self, id: u64) -> Option<u64> {
        let showed = self.selected() == Some(id);
        self.workspaces.remove(id)?;
        if showed { self.selected() } else { None }
    }

    /// Moves workspace `id` to `index`, counted among the others.
    pub fn move_to(&mut self, id: u64, index: usize) {
        self.workspaces.move_to(id, index);
    }

    /// The workspace `step` places after the one that shows, around the end.
    pub fn step(&self, step: isize) -> Option<u64> {
        self.workspaces.step(step)
    }

    /// The name the user gave workspace `id`.
    pub fn name(&self, id: u64) -> Option<String> {
        self.workspaces.get(id)?.name()
    }

    /// Gives workspace `id` the name `name`; an empty one goes back to the folder's.
    pub fn rename(&mut self, id: u64, name: &str) {
        if let Some(member) = self.workspaces.get(id) {
            *member.name.borrow_mut() = clean_name(name);
        }
    }
}

/// The windows of more than one workspace; a workspace in none has a window of its own.
#[derive(Default)]
pub struct Windows {
    windows: Vec<Window>,
}

impl Windows {
    /// The window of workspace `id`, else one of it alone.
    pub fn of(&self, id: u64) -> Window {
        self.windows
            .iter()
            .find(|window| window.contains(id))
            .cloned()
            .unwrap_or_else(|| Window::of(id))
    }

    /// Every window of more than one workspace.
    pub fn all(&self) -> &[Window] {
        &self.windows
    }

    /// Changes the window of workspace `id`, one of it alone if it has none; a window left with one workspace or none
    /// is one of its own again.
    pub fn update<R>(&mut self, id: u64, change: impl FnOnce(&mut Window) -> R) -> R {
        let index = match self.windows.iter().position(|window| window.contains(id)) {
            Some(index) => index,
            None => {
                self.windows.push(Window::of(id));
                self.windows.len() - 1
            }
        };
        let answer = change(&mut self.windows[index]);
        self.windows.retain(|window| window.len() > 1);
        answer
    }

    /// Puts the windows back as a launch found them.
    pub fn set(&mut self, windows: Vec<Window>) {
        self.windows = windows.into_iter().filter(|window| window.len() > 1).collect();
    }

    /// Takes every window of more than one workspace out, as workspaces are turned off.
    pub fn clear(&mut self) -> Vec<Window> {
        std::mem::take(&mut self.windows)
    }
}

/// The name a workspace shows: the user's, else the folder's, else the one of a workspace without a folder.
pub fn title(name: Option<&str>, folder: Option<&Path>, untitled: &str) -> String {
    name.map(str::to_string)
        .or_else(|| {
            folder
                .and_then(Path::file_name)
                .map(|name| name.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| untitled.to_string())
}

/// What the window in front is like when a folder opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Front {
    /// No window is open.
    None,
    /// It shows no folder.
    Empty,
    /// It shows a folder and waits for nothing.
    Folder,
    /// It shows a folder and waits for the answer to a sheet.
    Asking,
}

/// Where a folder opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// The workspace that shows it comes forward.
    Shown,
    /// The window in front, which shows no folder, takes it.
    Fill,
    /// It joins the window in front as a workspace and shows.
    Join,
    /// In place of the folder of the window in front, after asking if something would be lost.
    Replace,
    /// In a window of its own.
    Window,
}

/// Where a folder opens: the workspace that has it open comes forward, an empty window in front takes it, and else it
/// joins the window in front as a workspace while workspaces are on, or replaces its folder while they are off; a
/// window that waits for an answer keeps its folder.
pub fn route(enabled: bool, front: Front, shown: bool) -> Route {
    match (shown, front) {
        (true, _) => Route::Shown,
        (false, Front::Empty) => Route::Fill,
        (false, Front::Folder) if enabled => Route::Join,
        (false, Front::Folder) => Route::Replace,
        (false, Front::Asking | Front::None) => Route::Window,
    }
}

/// The branch the repository at `root` is on, or the short commit of a detached HEAD; `None` outside a repository.
/// Reads the HEAD file only, which a worktree's `.git` file points to.
pub fn branch_of(root: &Path) -> Option<String> {
    let dot_git = root.join(".git");
    let git_dir = if dot_git.is_dir() {
        dot_git
    } else {
        let text = std::fs::read_to_string(&dot_git).ok()?;
        let pointed = PathBuf::from(text.strip_prefix("gitdir:")?.trim());
        if pointed.is_absolute() {
            pointed
        } else {
            root.join(pointed)
        }
    };
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    head_name(&head)
}

fn head_name(head: &str) -> Option<String> {
    let head = head.trim();
    if let Some(reference) = head.strip_prefix("ref:") {
        let reference = reference.trim();
        return Some(reference.strip_prefix("refs/heads/").unwrap_or(reference).to_string());
    }
    let short: String = head.chars().take(7).collect();
    (short.len() == 7 && short.chars().all(|c| c.is_ascii_hexdigit())).then_some(short)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(ids: &[u64], selected: u64) -> Window {
        let mut window = Window::of(ids[0]);
        for id in &ids[1..] {
            window.push(*id, None);
        }
        window.select(selected);
        window
    }

    #[test]
    fn a_new_workspace_comes_after_the_one_that_shows() {
        let mut window = window(&[1, 2, 3], 1);
        window.add(4, None);
        assert_eq!(window.ids(), [1, 4, 2, 3]);
        window.add(2, None);
        assert_eq!(window.ids(), [1, 4, 2, 3]);
        assert_eq!(window.selected(), Some(1));
    }

    #[test]
    fn removing_the_one_that_shows_shows_the_next_else_the_one_before() {
        let mut window = window(&[1, 2, 3], 2);
        assert_eq!(window.remove(2), Some(3));
        assert_eq!(window.remove(3), Some(1));
        assert_eq!(window.remove(1), None);
        assert!(window.is_empty());
        assert_eq!(window.selected(), None);
    }

    #[test]
    fn removing_another_keeps_the_one_that_shows() {
        let mut window = window(&[1, 2, 3], 2);
        assert_eq!(window.remove(1), None);
        assert_eq!(window.selected(), Some(2));
        assert_eq!(window.remove(9), None);
    }

    #[test]
    fn stepping_goes_around_the_ends() {
        let window = window(&[1, 2, 3], 3);
        assert_eq!(window.step(1), Some(1));
        assert_eq!(window.step(-1), Some(2));
        assert_eq!(Window::default().step(1), None);
    }

    #[test]
    fn moving_puts_a_workspace_among_the_others() {
        let mut window = window(&[1, 2, 3], 1);
        window.move_to(1, 2);
        assert_eq!(window.ids(), [2, 3, 1]);
        window.move_to(1, 0);
        assert_eq!(window.ids(), [1, 2, 3]);
        window.move_to(3, 99);
        assert_eq!(window.ids(), [1, 2, 3]);
    }

    #[test]
    fn an_empty_name_goes_back_to_the_folders() {
        let mut window = window(&[1], 1);
        window.rename(1, "  Kunde ");
        assert_eq!(window.name(1).as_deref(), Some("Kunde"));
        let folder = Path::new("/tmp/dango");
        assert_eq!(title(window.name(1).as_deref(), Some(folder), "-"), "Kunde");
        window.rename(1, " ");
        assert_eq!(title(window.name(1).as_deref(), Some(folder), "-"), "dango");
        assert_eq!(title(None, None, "Ohne Ordner"), "Ohne Ordner");
        assert_eq!(Member::new(2, Some("  ".into())).name(), None);
    }

    #[test]
    fn a_window_of_one_workspace_is_not_kept() {
        let mut windows = Windows::default();
        assert_eq!(windows.of(1).ids(), [1]);
        windows.update(1, |window| window.add(2, None));
        assert_eq!(windows.of(2).ids(), [1, 2]);
        windows.update(1, |window| window.remove(2));
        assert!(windows.all().is_empty());
        windows.set(vec![window(&[3], 3), window(&[4, 5], 5)]);
        assert_eq!(windows.all().len(), 1);
        assert_eq!(windows.clear().len(), 1);
        assert!(windows.all().is_empty());
    }

    #[test]
    fn a_folder_joins_the_window_in_front_only_while_workspaces_are_on() {
        assert_eq!(route(true, Front::Folder, false), Route::Join);
        assert_eq!(route(false, Front::Folder, false), Route::Replace);
        assert_eq!(route(true, Front::Empty, false), Route::Fill);
        assert_eq!(route(false, Front::Empty, false), Route::Fill);
        assert_eq!(route(true, Front::Asking, false), Route::Window);
        assert_eq!(route(true, Front::None, false), Route::Window);
        assert_eq!(route(true, Front::Folder, true), Route::Shown);
        assert_eq!(route(false, Front::Asking, true), Route::Shown);
    }

    #[test]
    fn the_head_names_its_branch_or_a_short_commit() {
        assert_eq!(head_name("ref: refs/heads/main\n").as_deref(), Some("main"));
        assert_eq!(head_name("ref: refs/heads/feature/x").as_deref(), Some("feature/x"));
        assert_eq!(head_name("0123456789abcdef0123\n").as_deref(), Some("0123456"));
        assert_eq!(head_name("garbage"), None);
    }

    #[test]
    fn a_worktree_reads_the_head_its_git_file_points_to() {
        let dir = std::env::temp_dir().join(format!("ide-workspaces-{}", std::process::id()));
        let tree = dir.join("tree");
        let git_dir = dir.join("main.git/worktrees/tree");
        std::fs::create_dir_all(&tree).unwrap();
        std::fs::create_dir_all(&git_dir).unwrap();
        std::fs::write(git_dir.join("HEAD"), "ref: refs/heads/topic\n").unwrap();
        std::fs::write(tree.join(".git"), format!("gitdir: {}\n", git_dir.display())).unwrap();
        assert_eq!(branch_of(&tree).as_deref(), Some("topic"));
        assert_eq!(branch_of(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
