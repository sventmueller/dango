//! What the app's search panel decides without AppKit (E98): which search is current, the matches it found grouped per file,
//! what the status line says, and what opening or replacing a row means.

use std::borrow::Cow;
use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};

use ide_core::explain::Explain;

use crate::{Cancel, FileResult, LineResult, SearchError, SearchOptions, Summary};
use splat_i18n::{t, tf};

mod replacing;
mod search;
pub use replacing::{Due, Replacing};
use search::Search;

/// Matches one search shows at most; beyond them the user is asked to narrow it.
pub const LIMIT: usize = 5_000;

/// Which option a toggle button stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toggle {
    Case,
    Word,
    /// Read the pattern as a regular expression.
    Regex,
}

impl Toggle {
    /// Every toggle in the order the field shows them.
    pub const ALL: [Toggle; 3] = [Toggle::Case, Toggle::Word, Toggle::Regex];
}

/// How a search ended.
pub enum Outcome {
    /// It ran to its end or to the limit.
    Done(Summary),
    /// The pattern or a file pattern was invalid.
    Failed(SearchError),
}

impl From<Result<Summary, SearchError>> for Outcome {
    fn from(result: Result<Summary, SearchError>) -> Outcome {
        match result {
            Ok(summary) => Outcome::Done(summary),
            Err(error) => Outcome::Failed(error),
        }
    }
}

/// The matches of one file.
pub struct Group {
    pub path: PathBuf,
    /// The path below the folder, as the row shows it.
    pub relative: String,
    /// Its lines with matches, in order.
    pub lines: Vec<LineResult>,
    /// How many matches the lines hold.
    pub matches: usize,
}

/// Where a row of the list points.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Spot {
    File(PathBuf),
    /// A line of a file's matches, by its position among them.
    Line(PathBuf, usize),
}

impl Spot {
    /// The file the row belongs to.
    pub(crate) fn path(&self) -> &Path {
        let (Spot::File(path) | Spot::Line(path, _)) = self;
        path
    }
}

/// Which matches of a file to replace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Only {
    /// Every match of the file.
    All,
    /// The matches of one line that the results show, at these columns.
    Line(u64, Vec<Range<usize>>),
}

/// What the search field, its toggles and the file patterns hold.
pub struct Query<'a> {
    pub text: &'a str,
    pub case: bool,
    pub word: bool,
    /// Whether the pattern is a regular expression.
    pub regex: bool,
    /// Comma separated patterns of the files to search.
    pub include: &'a str,
    /// Comma separated patterns of the files to leave out.
    pub exclude: &'a str,
}

impl Query<'_> {
    /// The search this query asks for, at most [`LIMIT`] matches.
    pub fn options(&self) -> SearchOptions {
        let globs = |text: &str| -> Vec<String> {
            text.split(',')
                .map(str::trim)
                .filter(|g| !g.is_empty())
                .map(str::to_string)
                .collect()
        };
        let mut options = SearchOptions::new(self.text);
        options.case_sensitive = self.case;
        options.whole_word = self.word;
        options.regex = self.regex;
        options.include = globs(self.include);
        options.exclude = globs(self.exclude);
        options.max_results = LIMIT;
        options
    }
}

/// What taking a batch of matches changed of what the list shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Taken {
    /// Nothing, since another search started since.
    Nothing,
    /// The groups now at these positions, in ascending order, are new; the others are as they were.
    Added(Vec<usize>),
    /// Every group may have changed.
    Replaced,
}

/// What starting the search for the field's text leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Started {
    /// The text changed again since, or the search on show has these options already.
    Nothing,
    /// The field is empty: the list goes, the tree shows.
    Cleared,
    /// Search `generation` runs; its matches come as they are found.
    Search { generation: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuCommand {
    /// Open the row's place in an editor.
    Open,
    Replace,
}

/// The state of one window's search panel.
#[derive(Default)]
pub struct Model {
    root: PathBuf,
    /// Counts changes of the field and options; a timer set for an older one does nothing.
    pending: u64,
    /// Counts the searches started; what an older one finds is dropped.
    run: u64,
    /// The search on show; none while the field is empty.
    search: Option<Search>,
    /// Sorted by their relative paths.
    groups: Vec<Group>,
    matches: usize,
    /// Files the user folded, which stay folded while more results come in.
    collapsed: HashSet<PathBuf>,
    /// Counts requests to search again after a change; a timer set for an older one does nothing.
    refresh: u64,
    pub menu_row: isize,
}

impl Model {
    /// A panel without a search, for the folder `root`.
    pub fn new(root: PathBuf) -> Model {
        Model {
            root,
            ..Model::default()
        }
    }

    /// The folder it searches.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Notes a change of the field or the options; the id the search for it waits under.
    pub fn changed(&mut self) -> u64 {
        self.pending += 1;
        self.pending
    }

    /// Starts the search for `options` that waited under `pending`.
    pub fn start(&mut self, pending: u64, options: &SearchOptions) -> Started {
        if self.pending != pending || self.options() == Some(options) {
            return Started::Nothing;
        }
        self.stop();
        self.clear_matches();
        if options.pattern.is_empty() {
            self.search = None;
            return Started::Cleared;
        }
        self.search = Some(Search::new(options.clone()));
        self.run += 1;
        Started::Search { generation: self.run }
    }

    /// Ends the search that runs.
    pub fn stop(&mut self) {
        if let Some(search) = &mut self.search {
            search.stop();
        }
    }

    /// Pauses a running search while its panel is hidden, invalidating any batches already en route.
    pub fn suspend(&mut self) -> Option<u64> {
        self.search.as_mut().filter(|search| search.running())?.halt();
        self.refresh_soon()
    }

    /// A search went off with `cancel`; one that is not `progressive` shows its matches only once it ends.
    pub fn spawned(&mut self, cancel: Cancel, progressive: bool) {
        if let Some(search) = &mut self.search {
            search.spawned(cancel, progressive);
        }
    }

    /// The search could not start.
    pub fn spawn_failed(&mut self) {
        if let Some(search) = &mut self.search {
            search.halt();
        }
    }

    /// Notes that files or unsaved texts changed; the id the search again waits under, `None` without matches on show.
    pub fn refresh_soon(&mut self) -> Option<u64> {
        self.search.is_some().then(|| self.next_refresh())
    }

    /// The id of a search again that nothing waits for.
    pub fn next_refresh(&mut self) -> u64 {
        self.refresh += 1;
        self.refresh
    }

    /// Searches again for the matches on show, if `refresh` is still the latest request and the options are the same;
    /// the generation of the search. A search at work goes on to its end, and [`Model::follow_up`] then asks for the
    /// next: files that change again and again would otherwise keep it from ever ending.
    pub fn refresh(&mut self, refresh: u64, options: &SearchOptions) -> Option<u64> {
        if self.refresh != refresh {
            return None;
        }
        let search = self.search.as_mut().filter(|search| search.options == *options)?;
        if search.follow() {
            return None;
        }
        search.again();
        self.run += 1;
        Some(self.run)
    }

    /// The id of the one search again that changes during the search that just ended ask for.
    pub fn follow_up(&mut self) -> Option<u64> {
        let wanted = self.search.as_mut().is_some_and(Search::take_follow);
        wanted.then(|| self.next_refresh())
    }

    /// Takes `files` and maybe the end of search `generation`, and says what that changed of what shows, which is
    /// nothing when another search started since.
    pub fn take(&mut self, generation: u64, files: Vec<FileResult>, outcome: Option<Outcome>) -> Taken {
        if self.run != generation || !self.running() {
            return Taken::Nothing;
        }
        let replaced = outcome.is_some() && self.search.as_ref().is_some_and(Search::quiet);
        if replaced {
            self.clear_matches();
        }
        let added = self.insert(files);
        if let (Some(search), Some(outcome)) = (&mut self.search, outcome) {
            search.end(outcome);
        }
        if replaced { Taken::Replaced } else { Taken::Added(added) }
    }

    fn clear_matches(&mut self) {
        self.groups.clear();
        self.matches = 0;
    }

    /// The path of `path` below the folder, as the groups are sorted by.
    fn relative<'a>(&self, path: &'a Path) -> Cow<'a, str> {
        path.strip_prefix(&self.root).unwrap_or(path).to_string_lossy()
    }

    /// Merges `files` into the groups in the order of their paths, a file before those with the same relative path
    /// already there and after those of the batch that came before it; the positions of the new groups.
    fn insert(&mut self, files: Vec<FileResult>) -> Vec<usize> {
        if files.is_empty() {
            return Vec::new();
        }
        let mut new: Vec<Group> = files
            .into_iter()
            .rev()
            .map(|found| {
                let relative = self.relative(&found.path).into_owned();
                let matches = count(&found.lines);
                Group {
                    path: found.path,
                    relative,
                    lines: found.lines,
                    matches,
                }
            })
            .collect();
        new.sort_by(|a, b| a.relative.cmp(&b.relative));
        self.matches += new.iter().map(|g| g.matches).sum::<usize>();
        let mut old = std::mem::take(&mut self.groups).into_iter().peekable();
        let mut merged = Vec::with_capacity(old.len() + new.len());
        let mut added = Vec::with_capacity(new.len());
        for group in new {
            while let Some(before) = old.next_if(|g| g.relative < group.relative) {
                merged.push(before);
            }
            added.push(merged.len());
            merged.push(group);
        }
        merged.extend(old);
        self.groups = merged;
        added
    }

    /// The options of the search on show.
    fn options(&self) -> Option<&SearchOptions> {
        self.search.as_ref().map(|search| &search.options)
    }

    fn outcome(&self) -> Option<&Outcome> {
        self.search.as_ref()?.outcome()
    }

    /// Whether a search shows its matches, rather than the panel the tree.
    pub fn searching(&self) -> bool {
        self.search.is_some()
    }

    /// Whether the search on show looks into ignored files too.
    pub fn searches_ignored(&self) -> bool {
        self.options().is_some_and(|shown| shown.include_ignored)
    }

    /// Whether the matches on show are those of `options`, or the tree for an empty pattern.
    pub fn shows(&self, options: &SearchOptions) -> bool {
        self.options()
            .map_or(options.pattern.is_empty(), |shown| shown == options)
    }

    pub fn running(&self) -> bool {
        self.search.as_ref().is_some_and(Search::running)
    }

    /// The matches found, one group per file.
    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    pub fn group(&self, path: &Path) -> Option<&Group> {
        let relative = self.relative(path);
        let start = self.groups.partition_point(|g| g.relative.as_str() < relative.as_ref());
        self.groups[start..]
            .iter()
            .take_while(|g| g.relative == relative)
            .find(|g| g.path == path)
    }

    /// The match line `spot` points at, the first of its file for a file.
    pub(crate) fn line(&self, spot: &Spot) -> Option<&LineResult> {
        let index = match spot {
            Spot::File(_) => 0,
            Spot::Line(_, index) => *index,
        };
        self.group(spot.path())?.lines.get(index)
    }

    /// Whether `spot` is a row of the matches on show.
    pub fn has(&self, spot: &Spot) -> bool {
        match spot {
            Spot::File(path) => self.group(path).is_some(),
            Spot::Line(..) => self.line(spot).is_some(),
        }
    }

    /// How many rows lie below `parent`, the files for the top.
    pub fn children(&self, parent: Option<&Spot>) -> usize {
        match parent {
            None => self.groups.len(),
            Some(Spot::File(path)) => self.group(path).map_or(0, |g| g.lines.len()),
            Some(Spot::Line(..)) => 0,
        }
    }

    /// The row at `index` below `parent`, the files for the top.
    pub fn child(&self, index: usize, parent: Option<&Spot>) -> Option<Spot> {
        match parent {
            None => Some(Spot::File(self.groups.get(index)?.path.clone())),
            Some(Spot::File(path)) => (index < self.group(path)?.lines.len()).then(|| Spot::Line(path.clone(), index)),
            Some(Spot::Line(..)) => None,
        }
    }

    /// The files the user did not fold.
    pub fn unfolded(&self) -> Vec<Spot> {
        self.groups
            .iter()
            .filter(|g| !self.collapsed.contains(&g.path))
            .map(|g| Spot::File(g.path.clone()))
            .collect()
    }

    /// The files among the groups at `positions` that the user did not fold.
    pub fn unfolded_at(&self, positions: &[usize]) -> Vec<Spot> {
        positions
            .iter()
            .filter_map(|&at| self.groups.get(at))
            .filter(|g| !self.collapsed.contains(&g.path))
            .map(|g| Spot::File(g.path.clone()))
            .collect()
    }

    /// Notes that the user folded the file `path` or opened it again.
    pub fn folded(&mut self, path: PathBuf, collapsed: bool) {
        if collapsed {
            self.collapsed.insert(path);
        } else {
            self.collapsed.remove(&path);
        }
    }

    /// Where opening `spot` goes: the file, its line and the first match's columns.
    pub fn target(&self, spot: &Spot) -> Option<(PathBuf, u64, Range<usize>)> {
        let line = self.line(spot)?;
        Some((
            spot.path().to_path_buf(),
            line.line,
            line.columns.first().cloned().unwrap_or(0..0),
        ))
    }

    /// What replacing at `spot` replaces: every match of a file, or those of one line.
    pub fn replacement(&self, spot: &Spot) -> Option<(PathBuf, Only)> {
        let only = match spot {
            Spot::File(_) => Only::All,
            Spot::Line(..) => {
                let line = self.line(spot)?;
                Only::Line(line.line, line.columns.clone())
            }
        };
        Some((spot.path().to_path_buf(), only))
    }

    /// The files with matches on show.
    pub fn files(&self) -> Vec<PathBuf> {
        self.groups.iter().map(|g| g.path.clone()).collect()
    }

    /// Whether every match on show can be replaced: a search that ended with matches and was not cut at its limit.
    pub fn can_replace_all(&self) -> bool {
        let done = matches!(self.outcome(), Some(Outcome::Done(summary)) if !summary.limit_reached);
        done && !self.running() && self.matches > 0
    }

    /// What the status line says about the matches so far, and whether it reports a problem.
    pub fn status(&self) -> (String, bool) {
        let (text, problem) = self.found();
        let unread = match self.outcome() {
            Some(Outcome::Done(summary)) => summary.unread,
            _ => 0,
        };
        let unread = match unread {
            0 => return (text, problem),
            1 => t("1 Eintrag war nicht lesbar").to_string(),
            _ => tf("{} Einträge waren nicht lesbar", &[&unread.to_string()]),
        };
        (format!("{text} · {unread}"), problem)
    }

    fn found(&self) -> (String, bool) {
        match self.outcome() {
            Some(Outcome::Failed(error)) => return (error.explain(), true),
            Some(Outcome::Done(summary)) if summary.limit_reached => {
                return (
                    tf("Mehr als {} Treffer — Suche eingrenzen", &[&LIMIT.to_string()]),
                    false,
                );
            }
            Some(Outcome::Done(_)) if self.groups.is_empty() => return (t("Keine Treffer").to_string(), false),
            _ => {}
        }
        if self.groups.is_empty() {
            return (t("Suche läuft …").to_string(), false);
        }
        let (matches, files) = (self.matches, self.groups.len());
        let text = match (matches, files) {
            (1, 1) => t("1 Treffer in 1 Datei").to_string(),
            (_, 1) => tf("{} Treffer in 1 Datei", &[&matches.to_string()]),
            _ => tf("{} Treffer in {} Dateien", &[&matches.to_string(), &files.to_string()]),
        };
        (text, false)
    }

    /// The question before replacing every match on show by `with`, and what it adds.
    pub fn replace_question(&self, with: &str) -> (String, String) {
        let (matches, files) = (self.matches, self.groups.len());
        let question = match (matches, files) {
            (1, _) => t("1 Treffer in 1 Datei ersetzen?").to_string(),
            (_, 1) => tf("{} Treffer in 1 Datei ersetzen?", &[&matches.to_string()]),
            _ => tf(
                "{} Treffer in {} Dateien ersetzen?",
                &[&matches.to_string(), &files.to_string()],
            ),
        };
        let detail = if with.is_empty() {
            t("Die Treffer werden entfernt. In geöffneten Dateien nimmt ⌘Z das zurück, die übrigen werden gleich gesichert.")
                .to_string()
        } else {
            tf(
                "Durch „{}“. In geöffneten Dateien nimmt ⌘Z das zurück, die übrigen werden gleich gesichert.",
                &[with],
            )
        };
        (question, detail)
    }

    /// The commands of the context menu on `spot`; replacing only while the replace field shows.
    pub fn menu(spot: &Spot, replacing: bool) -> Vec<(&'static str, MenuCommand)> {
        let mut entries = vec![(t("Öffnen"), MenuCommand::Open)];
        if replacing {
            let title = match spot {
                Spot::File(_) => t("Alle in dieser Datei ersetzen"),
                Spot::Line(..) => t("Ersetzen"),
            };
            entries.push((title, MenuCommand::Replace));
        }
        entries
    }
}

/// What the notice says after `replaced` matches in `files` files were replaced; nothing if none were.
pub fn replaced_note(replaced: usize, files: usize) -> Option<String> {
    match (replaced, files) {
        (0, _) => None,
        (1, _) => Some(t("1 Treffer ersetzt").to_string()),
        (n, 1) => Some(tf("{} Treffer in 1 Datei ersetzt", &[&n.to_string()])),
        (n, files) => Some(tf(
            "{} Treffer in {} Dateien ersetzt",
            &[&n.to_string(), &files.to_string()],
        )),
    }
}

/// Matches a line counts: its match ranges, or one for a line that matched only empty.
fn count(lines: &[LineResult]) -> usize {
    lines.iter().map(|l| l.columns.len().max(1)).sum()
}

#[cfg(test)]
mod tests;
