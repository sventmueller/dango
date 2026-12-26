//! Which rows of the Git list show the same as when their cells were built, so the list hands those cells back
//! instead of building them again.

use super::model::{RowKey, Section, State};

/// What the row of `key` shows, at the interface size; tooltips that are written when they come up are left out.
pub(crate) fn look(state: &State, key: &RowKey) -> Option<(u64, String)> {
    let model = &state.model;
    let shown = match key {
        RowKey::Section(Section::Commits) => format!("{} {:?}", model.len(Section::Commits), state.scope),
        RowKey::Section(section) => model.len(*section).to_string(),
        RowKey::File(section, path) => format!("{:?}", model.file(*section, path)?),
        RowKey::Commit(hash) => {
            let (commit, graph) = model.commit_row(hash)?;
            let age = super::text::ago(super::history::now() - commit.author_time);
            let remotes = super::history::remotes_at(state, commit);
            format!(
                "{:?} {:?} {:?} {remotes:?} {graph:?} {age} {}",
                commit.subject,
                commit.author_name,
                commit.refs,
                model.in_head(hash)
            )
        }
        RowKey::CommitFile(hash, path) => {
            let lanes = model.commit_row(hash)?.1.through();
            let change = state
                .commit_changes
                .get(hash)?
                .files
                .iter()
                .find(|f| f.path == *path)?
                .change;
            format!("{lanes:?} {change:?}")
        }
        RowKey::More => format!("{:?}", model.last_lanes()),
        RowKey::Rest(section) => model.left_out(*section).to_string(),
        RowKey::Worktree(path) => format!("{:?}", model.tree(path)?),
        RowKey::WorktreeFile(tree, file) => {
            format!(
                "{:?}",
                model.tree(tree)?.changed.iter().find(|f| f.path == *file)?.change
            )
        }
        RowKey::Stash(hash) => {
            let stash = model.stash(hash)?;
            format!("{stash:?} {}", super::text::ago(super::history::now() - stash.time))
        }
        RowKey::StashFile(hash, file) => {
            format!(
                "{:?}",
                state.stash_changes.get(hash)?.iter().find(|f| f.path == *file)?.change
            )
        }
    };
    Some((ide_ui_common::ui_size::current().to_bits(), shown))
}
