//! The first section of a workspace's sessions: its project's Git, CI and files, each opening a screen of its own.

use ide_companion::{GitSummary, Workspace};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_ui_kit::{UIColor, UIListContentConfiguration, UITableView, UITableViewCell, UIViewController};
use splat_i18n::{t, tf};

use crate::look::{cell, ns, symbol};
use crate::screen::ci_symbol;
use crate::{ci, files, git};

/// A screen of the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    Git,
    Ci,
    Files,
}

impl Place {
    /// The name `-open <workspace>/<name>` opens it by.
    fn name(self) -> &'static str {
        match self {
            Place::Git => "git",
            Place::Ci => "ci",
            Place::Files => "files",
        }
    }
}

/// A row of the project's section.
pub(crate) struct Row {
    pub(crate) place: Place,
    title: &'static str,
    subtitle: Option<String>,
    symbol: &'static str,
    tint: Retained<UIColor>,
    /// The subtitle's colour where it says how something went.
    subtitle_tint: Option<Retained<UIColor>>,
}

/// The rows of `workspace`'s project section: Git, CI when it has one, and its files.
pub(crate) fn rows(workspace: &Workspace) -> Vec<Row> {
    let mut rows = vec![Row {
        place: Place::Git,
        title: t("Git"),
        subtitle: workspace.git.as_ref().map(git_line),
        symbol: crate::look::GIT_SYMBOL,
        tint: UIColor::systemOrangeColor(),
        subtitle_tint: None,
    }];
    if let Some(summary) = &workspace.ci {
        let (_, tint) = ci_symbol(summary.status, summary.end);
        rows.push(Row {
            place: Place::Ci,
            title: t("CI"),
            subtitle: Some(summary.text.clone()).filter(|s| !s.is_empty()),
            symbol: "gearshape.2",
            tint: tint.clone(),
            subtitle_tint: Some(tint),
        });
    }
    rows.push(Row {
        place: Place::Files,
        title: t("Dateien"),
        subtitle: None,
        symbol: "folder",
        tint: UIColor::tintColor(),
        subtitle_tint: None,
    });
    rows
}

/// What the Git row says about the branch: its name, the changes and the commits to push or pull.
fn git_line(git: &GitSummary) -> String {
    let mut parts = vec![git.branch.clone().unwrap_or_else(|| t("Losgelöster HEAD").to_owned())];
    parts.push(match git.changes {
        0 => t("Keine Änderungen").to_owned(),
        1 => t("1 Änderung").to_owned(),
        n => tf("{} Änderungen", &[&n.to_string()]),
    });
    if git.ahead > 0 {
        parts.push(format!("↑{}", git.ahead));
    }
    if git.behind > 0 {
        parts.push(format!("↓{}", git.behind));
    }
    parts.join(" · ")
}

/// The cell of `row`.
pub(crate) fn cell_of(table: &UITableView, row: &Row, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
    let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
    content.setText(Some(&ns(row.title)));
    content.setSecondaryText(row.subtitle.as_deref().map(ns).as_deref());
    let colour = row.subtitle_tint.clone().unwrap_or_else(UIColor::secondaryLabelColor);
    content.secondaryTextProperties().setColor(&colour);
    symbol(&content, row.symbol, &row.tint);
    cell(table, &content, true, mtm)
}

/// The screen of `place` in `workspace`, opening `then` below it once read.
pub(crate) fn screen(
    mtm: MainThreadMarker,
    place: Place,
    workspace: &Workspace,
    demo: bool,
    then: Option<&str>,
) -> Retained<UIViewController> {
    let list = match place {
        Place::Git => git::controller(mtm, workspace, demo, then),
        Place::Ci => ci::controller(mtm, workspace, demo, then),
        Place::Files => files::controller(mtm, workspace, demo, then),
    };
    list.into_super().into_super()
}

/// The place `-open` names as `name`, among `workspace`'s rows.
pub(crate) fn named(workspace: &Workspace, name: &str) -> Option<Place> {
    rows(workspace).into_iter().map(|r| r.place).find(|p| p.name() == name)
}
