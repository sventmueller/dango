//! The workspaces of a window (E202): folder windows that share one place on screen, of which one shows, in the order
//! the user keeps them, each under the folder's name or one the user gave it; where a folder opens while they are on,
//! and the branch a workspace's row names.

use std::path::{Path, PathBuf};

/// A workspace of a group: the window it is, by id, and the name the user gave it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// The id of the window.
    pub id: u64,
    /// The name the user gave it; `None` shows the folder's.
    pub name: Option<String>,
}

/// The workspaces that share one place on screen, in their order, with the one that shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Group {
    members: Vec<Member>,
    selected: Option<u64>,
}

impl Group {
    /// A group of the one window `id`, which shows.
    pub fn of(id: u64) -> Group {
        Group {
            members: vec![Member { id, name: None }],
            selected: Some(id),
        }
    }

    /// The workspaces in their order.
    pub fn members(&self) -> &[Member] {
        &self.members
    }

    /// The ids of the workspaces in their order.
    pub fn ids(&self) -> Vec<u64> {
        self.members.iter().map(|member| member.id).collect()
    }

    /// The workspace that shows.
    pub fn selected(&self) -> Option<u64> {
        self.selected
    }

    /// Whether window `id` is one of the workspaces.
    pub fn contains(&self, id: u64) -> bool {
        self.members.iter().any(|member| member.id == id)
    }

    /// How many workspaces it has.
    pub fn len(&self) -> usize {
        self.members.len()
    }

    /// Whether it has none left.
    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    /// Adds window `id` after the workspace that shows, or at the end; a workspace already there stays where it is.
    pub fn add(&mut self, id: u64, name: Option<String>) {
        if self.contains(id) {
            return;
        }
        let at = self
            .selected
            .and_then(|selected| self.position(selected))
            .map_or(self.members.len(), |index| index + 1);
        self.members.insert(at, Member { id, name });
        if self.selected.is_none() {
            self.selected = Some(id);
        }
    }

    /// Adds window `id` at the end, as a launch puts the workspaces back in their order.
    pub fn push(&mut self, id: u64, name: Option<String>) {
        if !self.contains(id) {
            self.members.push(Member { id, name });
        }
    }

    /// Makes `id` the workspace that shows, if it is one.
    pub fn select(&mut self, id: u64) {
        if self.contains(id) {
            self.selected = Some(id);
        }
    }

    /// Takes window `id` out; the one that shows next, its neighbour after it, else before it, when it showed.
    pub fn remove(&mut self, id: u64) -> Option<u64> {
        let index = self.position(id)?;
        self.members.remove(index);
        if self.selected != Some(id) {
            return None;
        }
        let next = self
            .members
            .get(index)
            .or_else(|| index.checked_sub(1).and_then(|before| self.members.get(before)))
            .map(|member| member.id);
        self.selected = next;
        next
    }

    /// Moves window `id` to `index`, counted among the others.
    pub fn move_to(&mut self, id: u64, index: usize) {
        let Some(from) = self.position(id) else { return };
        let member = self.members.remove(from);
        let to = index.min(self.members.len());
        self.members.insert(to, member);
    }

    /// The workspace `step` places after the one that shows, around the end.
    pub fn step(&self, step: isize) -> Option<u64> {
        let count = isize::try_from(self.members.len()).ok().filter(|count| *count > 0)?;
        let from = isize::try_from(self.position(self.selected?)?).ok()?;
        let to = usize::try_from((from + step).rem_euclid(count)).ok()?;
        self.members.get(to).map(|member| member.id)
    }

    /// The name the user gave window `id`.
    pub fn name(&self, id: u64) -> Option<&str> {
        self.members
            .iter()
            .find(|member| member.id == id)
            .and_then(|member| member.name.as_deref())
    }

    /// Gives window `id` the name `name`; an empty one goes back to the folder's.
    pub fn rename(&mut self, id: u64, name: &str) {
        let name = name.trim();
        if let Some(member) = self.members.iter_mut().find(|member| member.id == id) {
            member.name = (!name.is_empty()).then(|| name.to_string());
        }
    }

    fn position(&self, id: u64) -> Option<usize> {
        self.members.iter().position(|member| member.id == id)
    }
}

/// The name a workspace shows: the user's, else the folder's, else the one of a window without a folder.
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
    /// The window that shows it comes forward, as a workspace that shows when workspaces are on.
    Shown,
    /// The window in front, which shows no folder, takes it.
    Fill,
    /// It joins the window in front as a workspace and shows.
    Join,
    /// In place of the folder of the window in front, after asking if something would be lost (E56).
    Replace,
    /// In a window of its own.
    Window,
}

/// Where a folder opens: the window that has it open comes forward, an empty window in front takes it, and else it
/// joins the window in front as a workspace while workspaces are on, or replaces its folder (E56) while they are off;
/// a window that waits for an answer keeps its folder.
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

    fn group(ids: &[u64], selected: u64) -> Group {
        let mut group = Group::of(ids[0]);
        for id in &ids[1..] {
            group.push(*id, None);
        }
        group.select(selected);
        group
    }

    #[test]
    fn a_new_workspace_comes_after_the_one_that_shows() {
        let mut group = group(&[1, 2, 3], 1);
        group.add(4, None);
        assert_eq!(group.ids(), [1, 4, 2, 3]);
        group.add(2, None);
        assert_eq!(group.ids(), [1, 4, 2, 3]);
        assert_eq!(group.selected(), Some(1));
    }

    #[test]
    fn removing_the_one_that_shows_shows_the_next_else_the_one_before() {
        let mut group = group(&[1, 2, 3], 2);
        assert_eq!(group.remove(2), Some(3));
        assert_eq!(group.remove(3), Some(1));
        assert_eq!(group.remove(1), None);
        assert!(group.is_empty());
        assert_eq!(group.selected(), None);
    }

    #[test]
    fn removing_another_keeps_the_one_that_shows() {
        let mut group = group(&[1, 2, 3], 2);
        assert_eq!(group.remove(1), None);
        assert_eq!(group.selected(), Some(2));
        assert_eq!(group.remove(9), None);
    }

    #[test]
    fn stepping_goes_around_the_ends() {
        let group = group(&[1, 2, 3], 3);
        assert_eq!(group.step(1), Some(1));
        assert_eq!(group.step(-1), Some(2));
        assert_eq!(Group::default().step(1), None);
    }

    #[test]
    fn moving_puts_a_workspace_among_the_others() {
        let mut group = group(&[1, 2, 3], 1);
        group.move_to(1, 2);
        assert_eq!(group.ids(), [2, 3, 1]);
        group.move_to(1, 0);
        assert_eq!(group.ids(), [1, 2, 3]);
        group.move_to(3, 99);
        assert_eq!(group.ids(), [1, 2, 3]);
    }

    #[test]
    fn an_empty_name_goes_back_to_the_folders() {
        let mut group = group(&[1], 1);
        group.rename(1, "  Kunde ");
        assert_eq!(group.name(1), Some("Kunde"));
        let folder = Path::new("/tmp/dango");
        assert_eq!(title(group.name(1), Some(folder), "-"), "Kunde");
        group.rename(1, " ");
        assert_eq!(title(group.name(1), Some(folder), "-"), "dango");
        assert_eq!(title(None, None, "Ohne Ordner"), "Ohne Ordner");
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
