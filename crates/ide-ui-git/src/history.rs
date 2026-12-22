//! The graph in the Git panel, as VS Code shows it: a row per commit with its dot, subject, author and the branches and
//! tags at it; a commit opens to the files it changed, each with its diff; details on hover; a row that reads more.

use ide_ui_common::workspace_host::Files;
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::Path;

use ide_git::{Commit, CommitChanges, CommitId};
use objc2::rc::{Retained, Weak};
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSAccessibility, NSColor, NSFont, NSLayoutConstraintOrientation, NSLineBreakMode, NSPasteboard,
    NSPasteboardTypeString, NSStackView, NSTableCellView, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::NSArray;
use splat_i18n::{t, tf};

use super::graph::{GraphRow, GraphView};
use super::hover::HoverCell;
use super::model::RowKey;
use super::model::{HISTORY_PAGE, State, Task};
use super::panel::{GitPanel, with_panel};
use super::rows::{custom_actions, file_text, letter_label, pill_with};
use super::{sheets, work};
use ide_ui_common::constant;
use ide_ui_common::ui_size::{font_like, scaled, system};
use ide_ui_common::util::{activate, center_y, label, ns};

/// How far a row's text keeps from the graph.
const AFTER_GRAPH: f64 = 4.0;
/// How far a commit's files sit in from the graph, so they read as part of the commit.
const FILE_INDENT: f64 = 10.0;
/// How many branches and tags a commit's row shows; the tooltip names them all.
const MAX_BADGES: usize = 3;

/// The menu of a commit or of a file below one.
pub(crate) fn menu(keys: &[RowKey]) -> Vec<(&'static str, Option<Sel>)> {
    match keys {
        [RowKey::Commit(_)] => vec![
            (t("Commit-ID kopieren"), Some(sel!(ideGitCopyHash:))),
            (t("Commit-Nachricht kopieren"), Some(sel!(ideGitCopyMessage:))),
            (t("Link zum Commit kopieren"), Some(sel!(ideGitCopyLink:))),
            ("", None),
            (t("Branch hier anlegen …"), Some(sel!(ideGitBranchHere:))),
        ],
        [RowKey::CommitFile(..)] => vec![
            (t("Diff zeigen"), Some(sel!(ideGitDiff:))),
            (t("Im Editor öffnen"), Some(sel!(ideGitOpen:))),
        ],
        _ => vec![],
    }
}

/// What a name at a commit is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Badge {
    /// The branch HEAD is on.
    Current,
    /// HEAD without a branch.
    Detached,
    Local,
    Remote,
    Tag,
}

/// The branches and tags at `commit`, the current branch first; a remote's own HEAD is left out.
fn badges(refs: &[String], remotes: &[String]) -> Vec<(Badge, String)> {
    let mut found: Vec<(Badge, String)> = refs
        .iter()
        .filter_map(|name| {
            if let Some(branch) = name.strip_prefix("HEAD -> ") {
                Some((Badge::Current, branch.to_string()))
            } else if name == "HEAD" {
                Some((Badge::Detached, name.clone()))
            } else if let Some(tag) = name.strip_prefix("tag: ") {
                Some((Badge::Tag, tag.to_string()))
            } else if name.ends_with("/HEAD") {
                None
            } else if remotes.iter().any(|r| r == name) {
                Some((Badge::Remote, name.clone()))
            } else {
                Some((Badge::Local, name.clone()))
            }
        })
        .collect();
    found.sort_by_key(|(badge, _)| *badge != Badge::Current && *badge != Badge::Detached);
    found
}

/// The pill of `name`, the `place`th beside its commit; in a narrow row the last ones lose their text first.
fn badge_view(mtm: MainThreadMarker, badge: Badge, name: &str, place: u8) -> Retained<NSView> {
    let accent = NSColor::controlAccentColor();
    let (symbol, fill, color) = match badge {
        Badge::Current | Badge::Detached => ("target", accent.clone(), NSColor::alternateSelectedControlTextColor()),
        Badge::Local => (
            "arrow.triangle.branch",
            accent.colorWithAlphaComponent(0.18),
            NSColor::labelColor(),
        ),
        Badge::Remote => ("cloud", NSColor::quaternaryLabelColor(), NSColor::secondaryLabelColor()),
        Badge::Tag => ("tag", NSColor::quaternaryLabelColor(), NSColor::secondaryLabelColor()),
    };
    // A remote branch shows as its cloud alone, as in VS Code; its name is in the tooltip and for VoiceOver.
    let text = if badge == Badge::Remote { "" } else { name };
    let view = pill_with(mtm, Some(symbol), text, (&fill, &color), 740.0 - f32::from(place));
    if text.is_empty() {
        view.setToolTip(Some(&ns(name)));
        view.setAccessibilityLabel(Some(&ns(name)));
    }
    view
}

/// What hovering over a commit tells: author and time, the whole message, the branches, what it changed once read,
/// and its hash.
fn details(
    commit: &Commit,
    names: &[(Badge, String)],
    changes: Option<&CommitChanges>,
    dates: &objc2_foundation::NSDateFormatter,
) -> String {
    let date = objc2_foundation::NSDate::dateWithTimeIntervalSince1970(commit.author_time as f64);
    let mut text = tf(
        "{}, {} ({})",
        &[
            &commit.author_name,
            &super::text::ago(now() - commit.author_time),
            &dates.stringFromDate(&date).to_string(),
        ],
    );
    text.push_str("\n\n");
    text.push_str(&commit.subject);
    if !commit.body.is_empty() {
        text.push_str("\n\n");
        text.push_str(&commit.body);
    }
    if let Some(changes) = changes {
        let files = match changes.files.len() {
            1 => t("1 Datei geändert").to_string(),
            n => tf("{} Dateien geändert", &[&n.to_string()]),
        };
        text.push_str("\n\n");
        text.push_str(&tf(
            "{}, {} Einfügungen (+), {} Löschungen (−)",
            &[&files, &changes.insertions.to_string(), &changes.deletions.to_string()],
        ));
    }
    if !names.is_empty() {
        let all: Vec<&str> = names.iter().map(|(_, name)| name.as_str()).collect();
        text.push_str("\n\n");
        text.push_str(&all.join(", "));
    }
    text.push_str("\n\n");
    text.push_str(commit.hash.short());
    text
}

pub(crate) fn remotes_at(state: &State, commit: &Commit) -> Vec<String> {
    state
        .branches
        .iter()
        .filter(|b| b.remote && commit.refs.contains(&b.name))
        .map(|b| b.name.clone())
        .collect()
}

/// Seconds since 1970.
pub(crate) fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Puts `graph` at the leading edge of `cell`, as tall as the row.
fn add_graph(mtm: MainThreadMarker, cell: &NSView, graph: GraphRow) -> Retained<GraphView> {
    let width = GraphView::width(&graph);
    let view = GraphView::new(mtm, graph);
    cell.addSubview(&view);
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate([
        view.leadingAnchor().constraintEqualToAnchor(&cell.leadingAnchor()),
        view.topAnchor().constraintEqualToAnchor(&cell.topAnchor()),
        view.bottomAnchor().constraintEqualToAnchor(&cell.bottomAnchor()),
        view.widthAnchor().constraintEqualToConstant(width),
    ]);
    view
}

pub(crate) fn commit_cell(panel: &GitPanel, mtm: MainThreadMarker, hash: &CommitId) -> Option<Retained<NSView>> {
    let state = panel.read();
    let (commit, graph) = state.model.commit_row(hash)?;
    let graph = graph.clone();
    let names = badges(&commit.refs, &remotes_at(&state, commit));
    let (words, by) = (commit.subject.clone(), commit.author_name.clone());
    let age = super::text::ago(now() - commit.author_time);
    drop(state);
    let cell = HoverCell::new(mtm);
    let head = graph.head;
    let graph_view = add_graph(mtm, &cell, graph);
    let subject = label(mtm, &words);
    subject.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    let font = if head {
        NSFont::boldSystemFontOfSize(scaled(NSFont::systemFontSize()))
    } else {
        system(NSFont::systemFontSize())
    };
    subject.setFont(Some(&font));
    subject.setContentCompressionResistancePriority_forOrientation(100.0, NSLayoutConstraintOrientation::Horizontal);
    let author = label(mtm, &by);
    author.setFont(Some(&font_like(&ide_ui_common::style::small_system())));
    author.setTextColor(Some(&NSColor::secondaryLabelColor()));
    author.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    author.setContentCompressionResistancePriority_forOrientation(90.0, NSLayoutConstraintOrientation::Horizontal);
    let text = NSStackView::new(mtm);
    text.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    text.setSpacing(scaled(ide_ui_common::style::space::S));
    text.addArrangedSubview(&subject);
    text.addArrangedSubview(&author);
    let pills = NSStackView::new(mtm);
    pills.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    pills.setSpacing(scaled(ide_ui_common::style::space::TIGHT));
    for (place, (badge, name)) in (0..).zip(names.iter().take(MAX_BADGES)) {
        pills.addArrangedSubview(&badge_view(mtm, *badge, name, place));
    }
    for view in [&*text as &NSView, &pills] {
        cell.addSubview(view);
        center_y(view, &cell);
    }
    activate([
        text.leadingAnchor()
            .constraintEqualToAnchor_constant(&graph_view.trailingAnchor(), scaled(AFTER_GRAPH)),
        pills.trailingAnchor().constraintEqualToAnchor(&cell.trailingAnchor()),
        text.trailingAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&pills.leadingAnchor(), -scaled(6.0)),
    ]);
    let short = hash.short();
    cell.setAccessibilityLabel(Some(&ns(&tf("Commit {}: {}, von {}, {}", &[short, &words, &by, &age]))));
    let key = RowKey::Commit(hash.clone());
    let custom = custom_actions(panel.id(), &key, &menu(std::slice::from_ref(&key)));
    cell.setAccessibilityCustomActions(Some(&NSArray::from_retained_slice(&custom)));
    let (weak, theirs) = (Weak::from(panel), hash.clone());
    cell.set_tip(move || commit_details(&*weak.load()?, &theirs));
    let (id, theirs) = (panel.id(), hash.clone());
    cell.on_rest(move || with_panel(id, |panel| panel.history().read_changes(panel, &theirs)));
    // SAFETY: The label is a subview of the cell, which keeps it.
    unsafe { cell.setTextField(Some(&subject)) };
    Some(cell.into_super().into_super())
}

/// The tooltip of the commit `hash`.
fn commit_details(panel: &GitPanel, hash: &CommitId) -> Option<String> {
    let state = panel.read();
    let commit = state.model.commit(hash)?;
    let names = badges(&commit.refs, &remotes_at(&state, commit));
    Some(details(
        commit,
        &names,
        state.commit_changes.get(hash),
        panel.list().dates(),
    ))
}

/// The row of a file the commit `hash` changed.
pub(crate) fn commit_file_cell(
    panel: &GitPanel,
    mtm: MainThreadMarker,
    hash: &CommitId,
    path: &Path,
) -> Option<Retained<NSView>> {
    let state = panel.read();
    let lanes = state.model.commit_row(hash)?.1.through();
    let change = state
        .commit_changes
        .get(hash)?
        .files
        .iter()
        .find(|f| f.path == path)?
        .change;
    drop(state);
    let mark = super::rows::change_mark(change);
    let cell = NSTableCellView::new(mtm);
    let graph_view = add_graph(mtm, &cell, lanes);
    let (text, name) = file_text(mtm, path, mark == super::model::Mark::Deleted);
    let letter = letter_label(mtm, mark);
    for view in [&*text as &NSView, &letter] {
        cell.addSubview(view);
        center_y(view, &cell);
    }
    activate([
        text.leadingAnchor()
            .constraintEqualToAnchor_constant(&graph_view.trailingAnchor(), scaled(FILE_INDENT)),
        letter.trailingAnchor().constraintEqualToAnchor(&cell.trailingAnchor()),
        text.trailingAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&letter.leadingAnchor(), -scaled(4.0)),
    ]);
    let described = tf("{}, {}", &[&path.display().to_string(), mark.word()]);
    cell.setToolTip(Some(&ns(&described)));
    cell.setAccessibilityLabel(Some(&ns(&described)));
    let key = RowKey::CommitFile(hash.clone(), path.to_path_buf());
    let custom = custom_actions(panel.id(), &key, &menu(std::slice::from_ref(&key)));
    cell.setAccessibilityCustomActions(Some(&NSArray::from_retained_slice(&custom)));
    // SAFETY: The label is a subview of the cell, which keeps it.
    unsafe { cell.setTextField(Some(&name)) };
    Some(cell.into_super())
}

/// The row at the end of the graph that reads more of the history.
pub(crate) fn more_cell(mtm: MainThreadMarker, lanes: GraphRow) -> Retained<NSView> {
    let cell = NSTableCellView::new(mtm);
    let graph_view = add_graph(mtm, &cell, lanes);
    let more = label(mtm, &tf("{} weitere laden …", &[&HISTORY_PAGE.to_string()]));
    more.setTextColor(Some(&NSColor::linkColor()));
    more.setFont(Some(&font_like(&ide_ui_common::style::small_system())));
    cell.addSubview(&more);
    more.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate([
        more.leadingAnchor()
            .constraintEqualToAnchor_constant(&graph_view.trailingAnchor(), scaled(AFTER_GRAPH)),
        more.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
    ]);
    // SAFETY: The label is a subview of the cell, which keeps it.
    unsafe { cell.setTextField(Some(&more)) };
    cell.into_super()
}

/// The panel's history beyond its rows: what commits changed, read once one opens or the pointer rests on it, the
/// next page of the graph, and what the menu of a commit or of a file below one does.
#[derive(Default)]
pub(crate) struct History {
    /// The commits whose changes are being read.
    reading: RefCell<HashSet<CommitId>>,
}

impl History {
    /// Reads what the commit `hash` changed, once; the commit's row then names it on hover, and an open row lists the
    /// files.
    pub(crate) fn read_changes(&self, panel: &GitPanel, hash: &CommitId) {
        if panel.read().commit_changes.contains_key(hash) || !self.reading.borrow_mut().insert(hash.clone()) {
            return;
        }
        let Some(repo) = panel.repo() else {
            self.reading.borrow_mut().remove(hash);
            return;
        };
        let id = panel.id();
        let theirs = hash.clone();
        let mine = hash.clone();
        let queued = work::local(
            move || repo.commit_changes(&theirs),
            move |result| with_panel(id, |panel| panel.history().changes_read(panel, &mine, result)),
        );
        if !queued {
            self.reading.borrow_mut().remove(hash);
        }
    }

    fn changes_read(&self, panel: &GitPanel, hash: &CommitId, result: Option<ide_git::Result<CommitChanges>>) {
        self.reading.borrow_mut().remove(hash);
        let changes = match result {
            Some(Ok(changes)) => changes,
            Some(Err(error)) => return panel.report(&error),
            None => return,
        };
        if !panel.state().note_commit_changes(hash, changes) {
            return;
        }
        let item = panel.item_for(&RowKey::Commit(hash.clone()));
        let Some(ui) = panel.ui() else { return };
        let outline = &ui.outline;
        // SAFETY: The item is one the data source hands to this view, kept alive by the panel.
        let row = unsafe { outline.rowForItem(Some(&item)) };
        if row < 0 {
            return;
        }
        // SAFETY: The item comes from the panel's item cache, which the outline view already knows and the panel keeps alive.
        unsafe { outline.reloadItem_reloadChildren(Some(&item), true) };
        if panel.read().open_commits.contains(hash) {
            // SAFETY: The same cached item, which the reload just above kept in the view.
            unsafe { outline.expandItem(Some(&item)) };
        }
    }

    pub(crate) fn read_more(&self, panel: &GitPanel) {
        panel.state().more_pages += 1;
        panel.start_refresh();
    }

    /// Shows what the commit `hash` changed in `file` in a diff tab.
    pub(crate) fn show_diff(&self, panel: &GitPanel, hash: &CommitId, file: &Path, preview: bool) {
        let (Some(controller), Some(repo), Some(shared)) = (panel.controller(), panel.repo(), panel.shared()) else {
            return;
        };
        super::diff::show_commit(&shared, &controller, repo.root(), hash, file, preview);
    }

    /// Opens the files below commits as they are now, if they still exist.
    pub(crate) fn open_files(&self, panel: &GitPanel, keys: &[RowKey]) {
        let (Some(controller), Some(repo)) = (panel.controller(), panel.repo()) else {
            return;
        };
        for key in keys {
            if let RowKey::CommitFile(_, path) = key {
                let full = repo.root().join(path);
                if full.is_file() {
                    controller.open_file(&full);
                }
            }
        }
    }

    /// Runs a menu action of the graph on `keys`.
    pub(crate) fn run_action(&self, panel: &GitPanel, action: Sel, keys: &[RowKey]) {
        let Some(hash) = keys.iter().find_map(|key| match key {
            RowKey::Commit(hash) => Some(hash.clone()),
            _ => None,
        }) else {
            return;
        };
        if action == sel!(ideGitCopyHash:) {
            copy(hash.as_str());
        } else if action == sel!(ideGitCopyMessage:) {
            let message = panel.read().model.commit(&hash).map(|c| {
                if c.body.is_empty() {
                    c.subject.clone()
                } else {
                    format!("{}\n\n{}", c.subject, c.body)
                }
            });
            if let Some(message) = message {
                copy(&message);
            }
        } else if action == sel!(ideGitCopyLink:) {
            if let (Some(workspace), Some(repo)) = (panel.controller(), panel.repo()) {
                crate::link::copy_commit_link(workspace, repo.root(), hash);
            }
        } else if action == sel!(ideGitBranchHere:) {
            branch_at(panel, hash);
        }
    }
}

/// Asks for a name and makes a branch at the commit `hash`, then switches to it.
fn branch_at(panel: &GitPanel, hash: CommitId) {
    let Some(window) = panel.controller().and_then(|c| c.window()) else {
        return;
    };
    let info = tf(
        "Er beginnt bei Commit {}, und Git wechselt gleich zu ihm.",
        &[hash.short()],
    );
    let id = panel.id();
    sheets::branch_name(&window, t("Neuer Branch"), &info, move |name| {
        with_panel(id, |panel| {
            let Some(repo) = panel.repo() else { return };
            if !panel.begin(Task::Switch, None) {
                return;
            }
            work::long(
                move || repo.switch_to_new_branch(&name, Some(hash.as_str())),
                move |result| with_panel(id, |panel| branch_made(panel, result)),
            );
        });
    });
}

fn branch_made(panel: &GitPanel, result: Option<ide_git::Result<()>>) {
    panel.end();
    if let Some(Err(error)) = result {
        panel.report(&error);
    }
    panel.start_refresh();
}

/// Puts `text` on the clipboard.
pub(crate) fn copy(text: &str) {
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    pasteboard.setString_forType(&ns(text), constant!(NSPasteboardTypeString));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badges_tell_branches_remotes_and_tags_apart_and_put_the_current_branch_first() {
        let commit = Commit {
            hash: CommitId::parse(&"a".repeat(40)).unwrap(),
            parents: vec![],
            subject: String::new(),
            body: String::new(),
            author_name: String::new(),
            author_email: String::new(),
            author_time: 0,
            refs: vec![
                "tag: v1".into(),
                "origin/main".into(),
                "HEAD -> main".into(),
                "origin/HEAD".into(),
                "topic".into(),
            ],
        };
        let found = badges(&commit.refs, &["origin/main".to_string()]);
        assert_eq!(
            found,
            [
                (Badge::Current, "main".to_string()),
                (Badge::Tag, "v1".to_string()),
                (Badge::Remote, "origin/main".to_string()),
                (Badge::Local, "topic".to_string()),
            ]
        );
    }

    fn commit(subject: &str, body: &str) -> Commit {
        Commit {
            hash: CommitId::parse(&"b".repeat(40)).unwrap(),
            parents: vec![],
            subject: subject.into(),
            body: body.into(),
            author_name: "Ann".into(),
            author_email: "ann@example.com".into(),
            author_time: now() - 120,
            refs: vec![],
        }
    }

    fn changed(path: &str) -> ide_git::ChangedFile {
        ide_git::ChangedFile {
            path: path.into(),
            change: ide_git::Change::Modified,
            from: None,
        }
    }

    #[test]
    fn a_detached_head_comes_before_the_branches_at_its_commit() {
        let found = badges(&["topic".into(), "HEAD".into()], &[]);
        assert_eq!(
            found,
            [
                (Badge::Detached, "HEAD".to_string()),
                (Badge::Local, "topic".to_string())
            ]
        );
    }

    #[test]
    fn a_commit_offers_its_copies_and_a_branch_and_a_file_below_it_its_diff() {
        let hash = CommitId::parse(&"c".repeat(40)).unwrap();
        let commit = menu(&[RowKey::Commit(hash.clone())]);
        let actions: Vec<Option<Sel>> = commit.iter().map(|(_, action)| *action).collect();
        assert_eq!(
            actions,
            [
                Some(sel!(ideGitCopyHash:)),
                Some(sel!(ideGitCopyMessage:)),
                Some(sel!(ideGitCopyLink:)),
                None,
                Some(sel!(ideGitBranchHere:)),
            ]
        );
        assert_eq!(commit[3].0, "");
        let file = menu(&[RowKey::CommitFile(hash.clone(), "a.rs".into())]);
        let actions: Vec<Option<Sel>> = file.iter().map(|(_, action)| *action).collect();
        assert_eq!(actions, [Some(sel!(ideGitDiff:)), Some(sel!(ideGitOpen:))]);
        assert!(menu(&[]).is_empty());
        assert!(menu(&[RowKey::Commit(hash.clone()), RowKey::Commit(hash)]).is_empty());
    }

    #[test]
    fn the_details_tell_message_changes_names_and_hash() {
        let dates = objc2_foundation::NSDateFormatter::new();
        let commit = commit("Fix the parser", "It read past the end.");
        let changes = CommitChanges {
            files: vec![changed("a.rs")],
            insertions: 3,
            deletions: 1,
        };
        let names = [(Badge::Current, "main".to_string()), (Badge::Tag, "v1".to_string())];
        let text = details(&commit, &names, Some(&changes), &dates);
        assert!(text.starts_with("Ann, "), "{text}");
        assert!(
            text.contains("\n\nFix the parser\n\nIt read past the end.\n\n"),
            "{text}"
        );
        assert!(
            text.contains("1 Datei geändert, 3 Einfügungen (+), 1 Löschungen (−)"),
            "{text}"
        );
        assert!(text.contains("\n\nmain, v1\n\n"), "{text}");
        assert!(text.ends_with(commit.hash.short()), "{text}");
    }

    #[test]
    fn the_details_of_a_commit_without_body_or_names_skip_them() {
        let dates = objc2_foundation::NSDateFormatter::new();
        let commit = commit("Start", "");
        let unread = details(&commit, &[], None, &dates);
        assert!(
            unread.ends_with(&format!("\n\nStart\n\n{}", commit.hash.short())),
            "{unread}"
        );
        let changes = CommitChanges {
            files: vec![changed("a.rs"), changed("b.rs")],
            insertions: 0,
            deletions: 4,
        };
        let read = details(&commit, &[], Some(&changes), &dates);
        assert!(
            read.contains("\n\nStart\n\n2 Dateien geändert, 0 Einfügungen (+), 4 Löschungen (−)\n\n"),
            "{read}"
        );
    }

    #[test]
    fn now_counts_seconds_since_1970() {
        assert!(now() > 1_700_000_000);
    }
}
