//! A Markdown document as PDF, a self-contained HTML page or a Word file, through splat's crates: the text as the
//! preview sets it for paper, `splat_markdown::html` and `splat_markdown::docx`. Formulas and diagrams go in as the
//! hidden renderer drew them, so an export waits for them first; pictures come from the document's folder, and from
//! the web only in a trusted folder (E45).
//!
//! An export never holds up the window: it builds its file on a thread of its own and comes to the main thread only
//! for AppKit's pictures and text, a short step at a time, while a sheet says what runs and offers to cancel it.

mod pdf;
mod pictures;
#[cfg(feature = "selftest")]
pub mod probe;
mod run;
mod sheet;

use ide_core::explain::Explained;
use std::cell::{Cell, OnceCell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use objc2::MainThreadMarker;
use objc2_app_kit::{NSModalResponseOK, NSSavePanel, NSWindow};
use objc2_foundation::NSURL;
use splat_file_state::Stamp;
use splat_i18n::{t, tf};
use splat_markdown::doc::Figure;
use splat_markdown::docx::{WordExport, to_docx};
use splat_markdown::html::{Export, to_html};
use splat_render::Viewer;
use splat_render::images::ImageFile;
use splat_render::js::{self, Key};
use splat_render::remote;

use ide_ui_common::util::{main_after, main_soon, ns};

use run::{Handle, Job, Run};
use sheet::Sheet;

pub use run::{Kind, Outcome, Source, State, cancel};

/// How long an export waits for formulas and diagrams; what is not drawn by then goes in as its source.
const FIGURE_WAIT: Duration = Duration::from_secs(20);

/// Asks where `source` goes as `kind`, then writes it there, with a sheet on `window` while it runs.
pub fn ask(state: &Rc<State>, mtm: MainThreadMarker, window: Option<&NSWindow>, source: Source, kind: Kind) {
    let panel = NSSavePanel::savePanel(mtm);
    panel.setNameFieldStringValue(&ns(&format!("{}.{}", source.title, kind.extension())));
    panel.setCanCreateDirectories(true);
    if let Some(dir) = &source.doc_dir {
        panel.setDirectoryURL(Some(&NSURL::fileURLWithPath_isDirectory(
            &ns(&dir.to_string_lossy()),
            true,
        )));
    }
    if panel.runModal() != NSModalResponseOK {
        return;
    }
    let Some(path) = panel
        .URL()
        .and_then(|url| url.path())
        .map(|p| PathBuf::from(p.to_string()))
    else {
        return;
    };
    start(state, mtm, source, kind, path, window, |_| {});
}

/// Writes `source` as `kind` to `path`, with a sheet on `window` while it runs; `done` hears how it ended, an error
/// also stands in the sheet. The number names the export, for `cancel`.
pub fn start(
    state: &Rc<State>,
    mtm: MainThreadMarker,
    source: Source,
    kind: Kind,
    path: PathBuf,
    window: Option<&NSWindow>,
    done: impl FnOnce(Outcome) + 'static,
) -> u64 {
    let export = Handle::next(state, mtm);
    let what = match kind {
        Kind::Pdf => tf("„{}“ wird als PDF exportiert …", &[&source.title]),
        Kind::Html => tf("„{}“ wird als HTML exportiert …", &[&source.title]),
        Kind::Word => tf("„{}“ wird als Word-Dokument exportiert …", &[&source.title]),
    };
    let keys = figures(&source.text);
    let run = Rc::new(Run {
        cancelled: Arc::new(AtomicBool::new(false)),
        kind,
        path,
        source: RefCell::new(Some(source)),
        keys: keys.clone(),
        viewer: OnceCell::new(),
        started: Cell::new(false),
        pdf: RefCell::new(None),
        sheet: RefCell::new(window.map(|window| {
            let export = export.clone();
            Sheet::show(window, &what, move |failed| export.sheet_button(failed))
        })),
        done: RefCell::new(Some(Box::new(done))),
        handle: export.clone(),
    });
    let viewer: Rc<dyn Viewer> = Rc::new(Drawing(Rc::downgrade(&run)));
    let _ = run.viewer.set(viewer.clone());
    let number = export.number();
    state.runs.borrow_mut().push(run);
    if keys.iter().all(drawn) {
        main_soon(move || go(&export));
        return number;
    }
    let renderer = js::renderer(mtm);
    let owner = renderer.listen(&viewer);
    renderer.request(owner, keys);
    main_after(FIGURE_WAIT, move || go(&export));
    number
}

/// Starts building the file of `export`, once.
fn go(export: &Handle) {
    let Some(run) = export.run() else { return };
    if run.started.replace(true) {
        return;
    }
    let Some(source) = run.source.borrow_mut().take() else {
        return;
    };
    let job = Job {
        source,
        kind: run.kind,
        path: run.path.clone(),
        cancelled: run.cancelled.clone(),
    };
    if run.kind == Kind::Pdf {
        pdf::start(export, job);
        return;
    }
    let written = export.clone();
    let spawned = ide_ui_common::util::spawn("export", move || {
        let outcome = job.write();
        main_soon(move || written.finish(outcome));
    });
    if spawned.is_err() {
        export.finish(Outcome::Failed(t("Der Export ließ sich nicht starten.").to_string()));
    }
}

impl Job {
    /// Builds and writes an HTML or Word file; on the export's thread.
    fn write(&self) -> Outcome {
        let data = match self.kind {
            Kind::Html => Ok(html(self).into_bytes()),
            Kind::Word => word(self),
            Kind::Pdf => return Outcome::Failed(t("Das PDF ließ sich nicht schreiben.").to_string()),
        };
        if self.is_cancelled() {
            return Outcome::Cancelled;
        }
        written(&self.path, data)
    }
}

/// Puts `data`, where it could be built, over the file at `path` or as a new one.
fn written(path: &Path, data: Result<Vec<u8>, Explained>) -> Outcome {
    let written =
        data.and_then(|data| ide_core::atomic_write::write_chosen(path, &data).map_err(|e| Explained::of(&e)));
    match written {
        Ok(()) => Outcome::Written,
        Err(Explained(reason)) => Outcome::Failed(reason),
    }
}

/// The formulas and diagrams of `text` as they look on paper, in the light appearance.
fn figures(text: &str) -> Vec<Key> {
    let doc = splat_markdown::reader::parse(text);
    js::wanted(&doc, false)
        .keys
        .into_iter()
        .filter(|key| matches!(key, Key::Math { dark: false, .. } | Key::Diagram { dark: false, .. }))
        .collect()
}

fn drawn(key: &Key) -> bool {
    js::ready(key) || js::outcome(key).is_some()
}

/// An export as the render path knows it: it hears when the renderer has run empty and when a picture of the PDF
/// was read.
struct Drawing(Weak<Run>);

impl Viewer for Drawing {
    fn renders_arrived(&self) {
        let Some(run) = self.0.upgrade() else { return };
        if !run.started.get() && run.keys.iter().all(drawn) {
            let export = run.handle.clone();
            main_soon(move || go(&export));
        }
    }

    fn image_arrived(&self, _url: String) {}

    fn image_loaded(&self, path: PathBuf, file: ImageFile) {
        if let Some(run) = self.0.upgrade()
            && let Some(work) = run.pdf.borrow().as_ref()
        {
            work.picture_read(path, file);
        }
    }

    fn images_changed(&self, _changed: Vec<(PathBuf, Stamp)>) {}

    fn web_images_shown(&self) -> Vec<String> {
        Vec::new()
    }

    fn has_closed(&self) -> bool {
        self.0.upgrade().is_none_or(|run| run.cancelled.load(Ordering::SeqCst))
    }
}

/// The page that goes to the export's path, with its pictures inside it; on the export's thread.
fn html(job: &Job) -> String {
    let source = &job.source;
    let doc = splat_markdown::reader::parse(&source.text);
    let macros = js::wanted(&doc, false).macros;
    let dir = source.doc_dir.as_deref();
    let figure = |f: &Figure| {
        let (key, alt) = (Key::of(f, false, &macros), pictures::alt_of(f));
        job.on_main(move || pictures::figure_html(&key, &alt))
    };
    let embed = |url: &str| (!job.is_cancelled()).then(|| pictures::embedded(url, dir)).flatten();
    let rebase = |link: &str| pictures::rebased(link, dir, job.path.parent());
    let none = |_: &str| None;
    to_html(
        &doc,
        &Export {
            title: &source.title,
            figure: &figure,
            embed: &embed,
            rebase: &rebase,
            quotes: None,
            reference: &none,
            citation: &none,
        },
    )
}

/// The Word file of the export; on the export's thread.
fn word(job: &Job) -> Result<Vec<u8>, Explained> {
    let source = &job.source;
    let doc = splat_markdown::reader::parse(&source.text);
    let macros = js::wanted(&doc, false).macros;
    let dir = source.doc_dir.as_deref();
    let figure = |f: &Figure| {
        let key = Key::of(f, false, &macros);
        job.on_main(move || pictures::word_figure(&key))
    };
    let image = |url: &str| {
        if job.is_cancelled() {
            return None;
        }
        let picture = if remote::is_remote(url) {
            let url = url.to_string();
            source
                .trusted
                .then(|| job.on_main(move || pictures::remote_picture(&url)))??
        } else {
            pictures::local_picture(url, dir)?
        };
        Some(pictures::on_paper(picture))
    };
    let none = |_: &str| None;
    to_docx(
        &doc,
        &WordExport {
            figure: &figure,
            image: &image,
            quotes: None,
            reference: &none,
            citation: &none,
            title: None,
        },
    )
    .map_err(|_| Explained(t("Das Dokument ist zu groß für eine Word-Datei.").to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_has_the_extension_of_its_files() {
        assert_eq!(
            [Kind::Pdf, Kind::Html, Kind::Word].map(Kind::extension),
            ["pdf", "html", "docx"]
        );
    }

    #[test]
    fn an_export_over_a_file_keeps_its_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let dir = ide_core::testing::scratch("export-over");
        let path = dir.join("doc.html");
        std::fs::write(&path, "old").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(matches!(written(&path, Ok(b"new".to_vec())), Outcome::Written));
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(matches!(
            written(&dir.join("missing/../\0"), Ok(Vec::new())),
            Outcome::Failed(_)
        ));
    }

    #[test]
    fn an_export_waits_for_the_light_formulas_and_diagrams_of_its_text() {
        let keys = figures("# T\n\n$$x^2$$\n\n```mermaid\ngraph TD; A-->B\n```\n\nNo figure here.\n");
        assert_eq!(keys.len(), 2, "{keys:?}");
        assert!(keys.iter().any(|key| matches!(key, Key::Math { dark: false, .. })));
        assert!(keys.iter().any(|key| matches!(key, Key::Diagram { dark: false, .. })));
        assert!(figures("Plain text.").is_empty());
    }
}
