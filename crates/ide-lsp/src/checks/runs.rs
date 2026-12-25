//! Which checks run and what they found, without a window: one run per place at a time, files saved meanwhile wait for
//! the next, and a result about a file that was saved again is dropped (E547).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_core::Cancel;
use lsp_types::{Diagnostic, DiagnosticSeverity, Position, Range};
use splat_i18n::tf;

use super::{Linter, Place, Ran};

/// A run to start.
#[derive(Debug, Clone)]
pub struct Job {
    pub place: Place,
    /// The file that configures the checker.
    pub config: PathBuf,
    /// The trusted folder.
    pub root: PathBuf,
    /// The files that were saved; a checker of whole projects looks at all others too.
    pub files: Vec<PathBuf>,
    /// The number of the run at its place.
    pub(super) id: u64,
    /// Stops it.
    pub cancel: Cancel,
}

/// What `source` says about a file from now on.
#[derive(Debug, Clone, PartialEq)]
pub struct Findings {
    pub source: u64,
    pub file: PathBuf,
    pub diagnostics: Arc<[Diagnostic]>,
}

/// How the checker of a file stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stand {
    Running,
    Failed(String),
    /// Neither the project nor the PATH has it.
    Missing,
    Done,
}

struct Kept {
    /// What its findings are published under.
    source: u64,
    root: PathBuf,
    config: PathBuf,
    /// The run under way: its number, what stops it and the files it is about.
    running: Option<(u64, Cancel, BTreeSet<PathBuf>)>,
    /// The files saved since it started.
    waiting: BTreeSet<PathBuf>,
    stand: Stand,
    found: BTreeMap<PathBuf, Arc<[Diagnostic]>>,
}

/// The checks of every window's folder.
#[derive(Default)]
pub struct Runs {
    places: BTreeMap<Place, Kept>,
    /// Where each saved file was checked last.
    files: BTreeMap<PathBuf, Place>,
    runs: u64,
}

impl Runs {
    /// `file` of the trusted folder `root` was saved, and the checker configured by `config` runs for it at `place`: the
    /// run to start, unless one is under way there, which the file then waits for. `source` numbers a place that is new.
    pub fn saved(
        &mut self,
        place: &Place,
        config: PathBuf,
        root: &Path,
        file: &Path,
        source: impl FnOnce() -> u64,
    ) -> Option<Job> {
        self.files.insert(file.to_path_buf(), place.clone());
        let kept = self.places.entry(place.clone()).or_insert_with(|| Kept {
            source: source(),
            root: root.to_path_buf(),
            config: config.clone(),
            running: None,
            waiting: BTreeSet::new(),
            stand: Stand::Done,
            found: BTreeMap::new(),
        });
        kept.config = config;
        kept.waiting.insert(file.to_path_buf());
        if let Some((_, cancel, _)) = &kept.running {
            if place.linter.whole_project() {
                cancel.cancel();
            }
            return None;
        }
        self.next(place)
    }

    fn next(&mut self, place: &Place) -> Option<Job> {
        let kept = self.places.get_mut(place).filter(|kept| !kept.waiting.is_empty())?;
        self.runs += 1;
        let cancel = Cancel::new();
        let files = std::mem::take(&mut kept.waiting);
        let job = Job {
            place: place.clone(),
            config: kept.config.clone(),
            root: kept.root.clone(),
            files: files.iter().cloned().collect(),
            id: self.runs,
            cancel: cancel.clone(),
        };
        kept.running = Some((self.runs, cancel, files));
        kept.stand = Stand::Running;
        Some(job)
    }

    /// The run of `job` ended as `ran` says: what changed about which files, and the run to start next. Nothing when the
    /// place was given up meanwhile.
    pub fn ended(&mut self, job: &Job, ran: Ran) -> (Vec<Findings>, Option<Job>) {
        let Some(kept) = self.places.get_mut(&job.place) else {
            return Default::default();
        };
        let checked = match kept.running.take() {
            Some((id, _, files)) if id == job.id => files,
            other => {
                kept.running = other;
                return Default::default();
            }
        };
        let whole = job.place.linter.whole_project();
        let mut now: BTreeMap<PathBuf, Vec<Diagnostic>> = BTreeMap::new();
        let told = match ran {
            Ran::Found(found) => {
                kept.stand = Stand::Done;
                now = found;
                true
            }
            Ran::Failed(why) => {
                now.insert(kept.config.clone(), vec![failure(job.place.linter, &why)]);
                kept.stand = Stand::Failed(why);
                true
            }
            Ran::Missing => {
                kept.stand = Stand::Missing;
                true
            }
            Ran::Cancelled => {
                kept.stand = Stand::Done;
                false
            }
        };
        let mut changed = Vec::new();
        if told && !(whole && !kept.waiting.is_empty()) {
            let mut files: BTreeSet<PathBuf> = now.keys().cloned().collect();
            files.insert(kept.config.clone());
            files.extend(checked);
            if whole {
                files.extend(kept.found.keys().cloned());
            }
            files.retain(|file| !kept.waiting.contains(file));
            for file in files {
                let diagnostics = now.remove(&file).unwrap_or_default();
                changed.extend(kept.put(file, diagnostics));
            }
        }
        (changed, self.next(&job.place))
    }

    /// `file` is no longer checked, as it is gone or its project does not configure the checker any more.
    pub fn forget_file(&mut self, file: &Path) -> Vec<Findings> {
        self.files.remove(file);
        self.places
            .values_mut()
            .filter_map(|kept| {
                kept.waiting.remove(file);
                kept.put(file.to_path_buf(), Vec::new())
            })
            .collect()
    }

    /// The checks `gone` picks by their checker and trusted folder end, and their findings go: what changed, and the
    /// sources that are no more.
    pub fn give_up(&mut self, gone: impl Fn(Linter, &Path) -> bool) -> (Vec<Findings>, Vec<u64>) {
        let (mut changed, mut sources) = (Vec::new(), Vec::new());
        self.places.retain(|place, kept| {
            if !gone(place.linter, &kept.root) {
                return true;
            }
            if let Some((_, cancel, _)) = &kept.running {
                cancel.cancel();
            }
            sources.push(kept.source);
            let files: Vec<PathBuf> = kept.found.keys().cloned().collect();
            changed.extend(files.into_iter().filter_map(|file| kept.put(file, Vec::new())));
            false
        });
        let places = &self.places;
        self.files.retain(|_, place| places.contains_key(place));
        (changed, sources)
    }

    /// What every place found in `file`, also nothing, for an editor that opens it.
    pub fn of_file(&self, file: &Path) -> Vec<Findings> {
        self.places
            .values()
            .map(|kept| Findings {
                source: kept.source,
                file: file.to_path_buf(),
                diagnostics: kept.found.get(file).cloned().unwrap_or_default(),
            })
            .collect()
    }

    /// The checker that ran for `file` after it was saved last, and how it stands.
    pub fn stand(&self, file: &Path) -> Option<(Linter, &Stand)> {
        let place = self.files.get(file)?;
        Some((place.linter, &self.places.get(place)?.stand))
    }

    /// Whether `file` was checked or has findings.
    pub fn knows(&self, file: &Path) -> bool {
        self.files.contains_key(file) || self.places.values().any(|kept| kept.found.contains_key(file))
    }
}

impl Kept {
    /// `file` has `diagnostics` now; `None` when it had none and has none.
    fn put(&mut self, file: PathBuf, diagnostics: Vec<Diagnostic>) -> Option<Findings> {
        let diagnostics: Arc<[Diagnostic]> = diagnostics.into();
        let before = match diagnostics.is_empty() {
            true => self.found.remove(&file),
            false => self.found.insert(file.clone(), diagnostics.clone()),
        };
        (before.is_some() || !diagnostics.is_empty()).then_some(Findings {
            source: self.source,
            file,
            diagnostics,
        })
    }
}

/// The failure of `linter`, shown at the start of its configuration.
fn failure(linter: Linter, why: &str) -> Diagnostic {
    Diagnostic {
        range: Range::new(Position::new(0, 0), Position::new(0, u32::MAX)),
        severity: Some(DiagnosticSeverity::ERROR),
        source: Some(linter.name().to_string()),
        message: tf("{} ist gescheitert: {}", &[linter.name(), why]),
        ..Diagnostic::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bench(Runs);

    impl Bench {
        fn save(&mut self, linter: Linter, file: &str) -> Option<Job> {
            let place = Place {
                linter,
                dir: "/p".into(),
            };
            self.0
                .saved(&place, "/p/config".into(), Path::new("/p"), Path::new(file), || 7)
        }

        fn end(&mut self, job: &Job, files: &[&str]) -> (Vec<(String, usize)>, Option<Job>) {
            let found = files
                .iter()
                .map(|file| (PathBuf::from(file), vec![Diagnostic::default()]))
                .collect();
            self.end_as(job, Ran::Found(found))
        }

        fn end_as(&mut self, job: &Job, ran: Ran) -> (Vec<(String, usize)>, Option<Job>) {
            let (changed, next) = self.0.ended(job, ran);
            let changed = changed
                .into_iter()
                .map(|f| (f.file.display().to_string(), f.diagnostics.len()))
                .collect();
            (changed, next)
        }
    }

    fn list(entries: &[(&str, usize)]) -> Vec<(String, usize)> {
        entries.iter().map(|(file, n)| (file.to_string(), *n)).collect()
    }

    #[test]
    fn one_run_at_a_time_and_the_files_saved_meanwhile_share_the_next() {
        let mut bench = Bench(Runs::default());
        let first = bench.save(Linter::Stylelint, "/p/a.css").unwrap();
        for file in ["/p/b.css", "/p/a.css", "/p/b.css"] {
            assert!(bench.save(Linter::Stylelint, file).is_none(), "one is under way");
        }
        assert!(!first.cancel.is_cancelled());
        let (changed, next) = bench.end(&first, &["/p/a.css"]);
        assert_eq!(changed, [], "it was saved again since");
        let next = next.unwrap();
        assert_eq!(next.files, [PathBuf::from("/p/a.css"), PathBuf::from("/p/b.css")]);
        let (changed, next) = bench.end(&next, &["/p/b.css"]);
        assert_eq!((changed, next.is_none()), (list(&[("/p/b.css", 1)]), true));
        assert_eq!(bench.end(&first, &["/p/a.css"]).0, [], "an answer too late");
    }

    #[test]
    fn a_run_over_the_whole_project_starts_anew_after_a_save_and_clears_what_is_gone() {
        let mut bench = Bench(Runs::default());
        let first = bench.save(Linter::PhpStan, "/p/a.php").unwrap();
        let (changed, _) = bench.end(&first, &["/p/a.php", "/p/other.php"]);
        assert_eq!(changed, list(&[("/p/a.php", 1), ("/p/other.php", 1)]));
        let second = bench.save(Linter::PhpStan, "/p/a.php").unwrap();
        assert!(bench.save(Linter::PhpStan, "/p/b.php").is_none());
        assert!(second.cancel.is_cancelled());
        let (changed, third) = bench.end_as(&second, Ran::Cancelled);
        assert_eq!(changed, []);
        let (changed, _) = bench.end(&third.unwrap(), &["/p/a.php"]);
        assert_eq!(changed, list(&[("/p/a.php", 1), ("/p/other.php", 0)]));
    }

    #[test]
    fn a_failure_shows_at_the_configuration_until_a_run_succeeds() {
        let mut bench = Bench(Runs::default());
        let job = bench.save(Linter::SwiftLint, "/p/a.swift").unwrap();
        let file = Path::new("/p/a.swift");
        assert_eq!(bench.0.stand(file), Some((Linter::SwiftLint, &Stand::Running)));
        let (changed, _) = bench.end_as(&job, Ran::Failed("broken".into()));
        assert_eq!(changed, list(&[("/p/config", 1)]));
        assert_eq!(bench.0.stand(file).unwrap().1, &Stand::Failed("broken".into()));
        assert!(
            bench.0.of_file(Path::new("/p/config"))[0].diagnostics[0]
                .message
                .contains("broken")
        );
        let job = bench.save(Linter::SwiftLint, "/p/a.swift").unwrap();
        assert_eq!(bench.end(&job, &[]).0, list(&[("/p/config", 0)]));
        let job = bench.save(Linter::SwiftLint, "/p/a.swift").unwrap();
        assert_eq!(bench.end_as(&job, Ran::Missing).0, []);
        assert_eq!(bench.0.stand(file).unwrap().1, &Stand::Missing);
    }

    #[test]
    fn a_checker_given_up_takes_its_findings_along_and_its_run_ends() {
        let mut bench = Bench(Runs::default());
        let job = bench.save(Linter::Markdownlint, "/p/a.md").unwrap();
        bench.end(&job, &["/p/a.md"]);
        let running = bench.save(Linter::Markdownlint, "/p/a.md").unwrap();
        assert_eq!(bench.0.give_up(|_, root| root == Path::new("/other")), (vec![], vec![]));
        let (gone, sources) = bench.0.give_up(|linter, _| linter == Linter::Markdownlint);
        assert_eq!((gone.len(), gone[0].diagnostics.len(), sources), (1, 0, vec![7]));
        assert!(running.cancel.is_cancelled());
        assert_eq!(bench.end(&running, &["/p/a.md"]).0, []);
        assert_eq!(bench.0.stand(Path::new("/p/a.md")), None);
    }

    #[test]
    fn a_deleted_file_loses_its_findings() {
        let mut bench = Bench(Runs::default());
        let job = bench.save(Linter::GolangciLint, "/p/a.go").unwrap();
        bench.end(&job, &["/p/a.go"]);
        assert!(bench.0.knows(Path::new("/p/a.go")));
        assert_eq!(bench.0.forget_file(Path::new("/p/a.go")).len(), 1);
        assert!(!bench.0.knows(Path::new("/p/a.go")));
    }
}
