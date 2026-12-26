//! An app's windows as places on screen, each with its workspaces in the order the user keeps them, of which one
//! shows, each under the folder's name or one the user gave it, and where a folder opens.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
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

    pub fn members(&self) -> &[Rc<Member>] {
        self.workspaces.items()
    }

    pub fn ids(&self) -> Vec<u64> {
        self.workspaces.ids()
    }

    /// The workspace that shows.
    pub fn selected(&self) -> Option<u64> {
        self.workspaces.selected_id()
    }

    pub fn contains(&self, id: u64) -> bool {
        self.workspaces.contains(id)
    }

    pub fn len(&self) -> usize {
        self.workspaces.len()
    }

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
    /// The names the user gave the workspaces alone in their windows.
    names: HashMap<u64, String>,
}

impl Windows {
    /// The window of workspace `id`, else one of it alone.
    pub fn of(&self, id: u64) -> Window {
        self.windows
            .iter()
            .find(|window| window.contains(id))
            .cloned()
            .unwrap_or_else(|| {
                let mut window = Window::default();
                window.add(id, self.names.get(&id).cloned());
                window
            })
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
                self.windows.push(self.of(id));
                self.names.remove(&id);
                self.windows.len() - 1
            }
        };
        let answer = change(&mut self.windows[index]);
        let windows = std::mem::take(&mut self.windows);
        self.set(windows);
        answer
    }

    /// Puts the windows back as a launch found them; a workspace alone in its window keeps only its name.
    pub fn set(&mut self, windows: Vec<Window>) {
        let (kept, alone): (Vec<Window>, Vec<Window>) = windows.into_iter().partition(|window| window.len() > 1);
        self.windows = kept;
        self.keep_names(&alone);
    }

    /// Takes every window of more than one workspace out, as workspaces are turned off; each workspace keeps its name.
    pub fn clear(&mut self) -> Vec<Window> {
        let windows = std::mem::take(&mut self.windows);
        self.keep_names(&windows);
        windows
    }

    /// Keeps the names of the workspaces of `windows`, each of which has a window of its own now.
    fn keep_names(&mut self, windows: &[Window]) {
        for member in windows.iter().flat_map(Window::members) {
            match member.name() {
                Some(name) => self.names.insert(member.id(), name),
                None => self.names.remove(&member.id()),
            };
        }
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
    fn a_workspace_alone_in_its_window_keeps_the_name_the_user_gave_it() {
        let mut windows = Windows::default();
        windows.update(1, |window| window.rename(1, "Client"));
        assert_eq!(windows.of(1).name(1).as_deref(), Some("Client"));
        assert!(windows.all().is_empty());
        windows.update(1, |window| window.add(2, Some("Other".into())));
        assert_eq!(windows.of(2).name(1).as_deref(), Some("Client"));
        windows.update(1, |window| window.remove(1));
        assert_eq!(windows.of(2).name(2).as_deref(), Some("Other"));
        assert_eq!(windows.of(1).name(1), None, "a closed workspace leaves no name behind");
        windows.update(2, |window| window.rename(2, ""));
        assert_eq!(windows.of(2).name(2), None);
    }

    #[test]
    fn windows_that_come_apart_leave_their_workspaces_their_names() {
        let mut windows = Windows::default();
        windows.update(1, |window| {
            window.rename(1, "Client");
            window.add(2, None);
        });
        assert_eq!(windows.clear().len(), 1);
        assert_eq!(windows.of(1).name(1).as_deref(), Some("Client"));
        assert_eq!(windows.of(2).name(2), None);
        windows.set(vec![window(&[3], 3), window(&[4, 5], 5)]);
        assert_eq!(windows.of(1).name(1).as_deref(), Some("Client"));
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
}
