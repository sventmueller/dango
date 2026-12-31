//! The overview as rows of one list, without AppKit: a heading per group and its entries, each with the words it shows.

use ide_central::model::{Line, Page, Written};

/// The id of [`Row::Talk`].
pub(super) const TALK: &str = "talk";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Row {
    /// The way to the conversation, which stands above the groups in the sidebar.
    Talk,
    Heading(&'static str),
    Entry(Box<Entry>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Entry {
    pub(super) line: Line,
    /// The second line at the time the rows were made.
    pub(super) below: String,
    /// Whether it begins its group's box.
    pub(super) first: bool,
    /// Whether it ends it.
    pub(super) last: bool,
}

impl Entry {
    /// What VoiceOver reads for the row.
    pub(super) fn spoken(&self) -> String {
        let said = [self.line.title.as_str(), &self.below, &self.line.detail];
        said.into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// All its texts, a line each, for the ones that are cut.
    pub(super) fn told(&self) -> String {
        let told = [self.line.title.as_str(), &self.below, &self.line.detail];
        let told = told.into_iter().filter(|part| !part.is_empty());
        told.collect::<Vec<_>>().join("\n")
    }
}

impl Row {
    pub(super) fn entry(&self) -> Option<&Entry> {
        match self {
            Row::Talk | Row::Heading(_) => None,
            Row::Entry(entry) => Some(entry),
        }
    }

    /// Whether the user can select it.
    pub(super) fn is_choice(&self) -> bool {
        !matches!(self, Row::Heading(_))
    }

    pub(super) fn id(&self) -> &str {
        match self {
            Row::Talk => TALK,
            Row::Heading(title) => title,
            Row::Entry(entry) => &entry.line.id,
        }
    }
}

/// The rows of `page`, whose times read as at `now`; none while it has no groups.
pub(super) fn rows(page: &Page, now: u64, written: impl Fn(u64) -> Written) -> Vec<Row> {
    let Page::Groups(groups) = page else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for group in groups {
        rows.push(Row::Heading(group.kind.title()));
        let count = group.lines.len();
        rows.extend(group.lines.iter().enumerate().map(|(at, line)| {
            Row::Entry(Box::new(Entry {
                below: line.below(now, &written),
                first: at == 0,
                last: at + 1 == count,
                line: line.clone(),
            }))
        }));
    }
    rows
}

/// The rows that read differently in `new`; `None` where rows came, went or changed places.
pub(super) fn changed(old: &[Row], new: &[Row]) -> Option<Vec<usize>> {
    let same_place = |(old, new): (&Row, &Row)| old.id() == new.id();
    if old.len() != new.len() || !old.iter().zip(new).all(same_place) {
        return None;
    }
    let differs = |(at, (old, new)): (usize, (&Row, &Row))| (old != new).then_some(at);
    Some(old.iter().zip(new).enumerate().filter_map(differs).collect())
}

/// Where the entry `id`, or [`TALK`], stands among `rows`.
pub(super) fn position(rows: &[Row], id: &str) -> Option<usize> {
    let is_it = |row: &Row| row.is_choice() && row.id() == id;
    rows.iter().position(is_it)
}

#[cfg(test)]
mod tests {
    use ide_central::wire::{CentralOverview, EntryPlace, NextEntry, RunningEntry, RunningKind};

    use super::*;

    fn written(_: u64) -> Written {
        Written {
            days: 2,
            time: "03:00".into(),
            date: "30.12., 03:00".into(),
            day: "30.12.".into(),
        }
    }

    fn page(next: &[&str]) -> Page {
        let place = || EntryPlace {
            workspace: "w".into(),
            project: "app".into(),
            ..EntryPlace::default()
        };
        let overview = CentralOverview {
            on: true,
            projects: 1,
            running: vec![RunningEntry {
                id: "thread:1".into(),
                what: RunningKind::Thread,
                title: "Notes".into(),
                detail: String::new(),
                agent: Some("codex".into()),
                since: Some(100),
                place: place(),
            }],
            next: (next.iter())
                .map(|id| NextEntry {
                    id: (*id).into(),
                    title: "Nightly".into(),
                    due: 900,
                    place: place(),
                })
                .collect(),
            ..CentralOverview::default()
        };
        Page::of(Some(&overview), str::to_owned)
    }

    #[test]
    fn each_group_is_a_heading_over_a_box_of_its_entries() {
        let rows = rows(&page(&["a", "b", "c"]), 200, written);
        let ends: Vec<_> = (rows.iter())
            .map(|row| row.entry().map(|entry| (entry.first, entry.last)))
            .collect();
        let expected = [
            None,
            Some((true, true)),
            None,
            Some((true, false)),
            Some((false, false)),
            Some((false, true)),
        ];
        assert_eq!(ends, expected);
        assert_eq!(position(&rows, "b"), Some(4));
        assert_eq!(position(&rows, "gone"), None);
    }

    #[test]
    fn only_a_time_that_reads_differently_makes_its_row_anew() {
        let page = page(&["a"]);
        let old = rows(&page, 200, written);
        assert_eq!(changed(&old, &rows(&page, 210, written)), Some(Vec::new()));
        assert_eq!(changed(&old, &rows(&page, 500, written)), Some(vec![1]));
    }

    #[test]
    fn an_entry_that_came_or_moved_lays_the_list_out_anew() {
        let of = |ids: &[&str]| rows(&page(ids), 200, written);
        assert_eq!(changed(&of(&["a", "b"]), &of(&["b", "a"])), None);
        assert_eq!(changed(&of(&["a"]), &of(&["a", "b"])), None);
    }

    #[test]
    fn voiceover_reads_the_title_and_the_line_below() {
        let rows = rows(&page(&["a"]), 200, written);
        let spoken = rows[3].entry().map(Entry::spoken).unwrap_or_default();
        assert!(
            spoken.starts_with("Nightly, app · ") && spoken.ends_with("30.12., 03:00"),
            "{spoken}"
        );
    }
}
