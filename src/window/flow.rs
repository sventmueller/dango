//! What a window does, decided from what it shows: how a folder's window counts, how a switch of workspaces goes, and
//! whether documents that are to close agree.

use ide_ui_editor::Answer;
use ide_workspaces::windows::Front;

/// The window a folder opens from.
pub(super) struct Target {
    /// It shows a folder.
    pub(super) folder: bool,
    /// A sheet on it waits for its answer.
    pub(super) asks: bool,
}

/// How `target`, the window a folder opens from if there is one, counts for where the folder opens.
pub(super) fn front(target: Option<&Target>) -> Front {
    match target {
        None => Front::None,
        Some(Target { folder: false, .. }) => Front::Empty,
        Some(Target { asks: true, .. }) => Front::Asking,
        Some(_) => Front::Folder,
    }
}

/// How a workspace comes to show.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Switch {
    /// Not now: a sheet on the windows it would show in waits for its answer.
    Refused,
    /// Its tabs move into the windows of the one that shows, which stay in their Space.
    Exchange,
    /// Its windows come back at the place of the one that shows, which leaves the screen.
    Swap,
    /// Its windows come back where they were.
    ComeBack,
    /// It shows and comes to the front.
    Forward,
}

/// The workspace that shows in the window of the one to show.
pub(super) struct Shown {
    pub(super) full_screen: bool,
    /// A sheet on its windows waits for its answer.
    pub(super) asks: bool,
}

/// How a workspace comes to show that is `on_screen` or `away` while `shown`, another one of its window, shows.
pub(super) fn switch(on_screen: bool, away: bool, shown: Option<&Shown>) -> Switch {
    match shown {
        Some(Shown {
            full_screen: true,
            asks: true,
        }) if !on_screen => Switch::Refused,
        Some(Shown { full_screen: true, .. }) if !on_screen => Switch::Exchange,
        Some(_) if !on_screen => Switch::Swap,
        _ if away => Switch::ComeBack,
        _ => Switch::Forward,
    }
}

/// The listed workspaces next to `id`, before and after it, in the window's `order`, whose workspaces without an id are
/// not on the server's list; none where `id` is not in it.
pub(super) fn neighbours<'a>(order: &'a [Option<String>], id: &str) -> Option<(Option<&'a str>, Option<&'a str>)> {
    let at = order.iter().position(|other| other.as_deref() == Some(id))?;
    let before = order[..at].iter().rev().flatten().next();
    let after = order[at + 1..].iter().flatten().next();
    Some((before.map(String::as_str), after.map(String::as_str)))
}

/// Whether all of `documents` may close: `ask` hears each until one does not agree, whose answer counts.
pub(super) fn all_agree<D>(documents: impl IntoIterator<Item = D>, mut ask: impl FnMut(D) -> Answer) -> Answer {
    (documents.into_iter())
        .map(&mut ask)
        .find(|answer| *answer != Answer::Yes)
        .unwrap_or(Answer::Yes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_keeps_a_folder_out_of_a_window_that_shows_one_only() {
        assert_eq!(front(None), Front::None);
        let target = |folder, asks| front(Some(&Target { folder, asks }));
        assert_eq!(target(false, true), Front::Empty);
        assert_eq!(target(true, true), Front::Asking);
        assert_eq!(target(true, false), Front::Folder);
    }

    fn shown(full_screen: bool, asks: bool) -> Option<Shown> {
        Some(Shown { full_screen, asks })
    }

    #[test]
    fn a_workspace_off_screen_takes_the_place_of_the_one_that_shows() {
        assert_eq!(switch(false, true, shown(false, false).as_ref()), Switch::Swap);
        assert_eq!(switch(false, true, shown(false, true).as_ref()), Switch::Swap);
        assert_eq!(switch(false, true, shown(true, false).as_ref()), Switch::Exchange);
        assert_eq!(switch(false, true, shown(true, true).as_ref()), Switch::Refused);
    }

    #[test]
    fn a_workspace_that_shows_or_has_no_other_only_comes_forward() {
        assert_eq!(switch(true, false, shown(true, true).as_ref()), Switch::Forward);
        assert_eq!(switch(false, false, None), Switch::Forward);
        assert_eq!(switch(false, true, None), Switch::ComeBack);
    }

    #[test]
    fn a_moved_workspace_stands_beside_the_nearest_ones_the_server_lists() {
        let order: Vec<Option<String>> = [Some("a"), None, Some("b"), None, Some("c")]
            .into_iter()
            .map(|id| id.map(str::to_owned))
            .collect();
        assert_eq!(neighbours(&order, "b"), Some((Some("a"), Some("c"))));
        assert_eq!(neighbours(&order, "a"), Some((None, Some("b"))));
        assert_eq!(neighbours(&order, "c"), Some((Some("b"), None)));
        assert_eq!(neighbours(&order, "d"), None);
    }

    #[test]
    fn the_first_document_that_does_not_agree_ends_the_questions() {
        let mut asked = Vec::new();
        let answers = [Answer::Yes, Answer::Later, Answer::No];
        let answer = all_agree(0..3, |document: usize| {
            asked.push(document);
            answers[document]
        });
        assert_eq!((answer, asked), (Answer::Later, vec![0, 1]));
        assert_eq!(all_agree(0..2, |_: usize| Answer::Yes), Answer::Yes);
        assert_eq!(all_agree(0..0, |_: usize| Answer::No), Answer::Yes);
    }
}
