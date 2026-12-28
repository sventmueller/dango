//! Downloads of an agent's tab, which end in the agent's own folder instead of asking the user where to.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::time::Duration;

use block2::{DynBlock, RcBlock};
use objc2::rc::{Retained, Weak};
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{
    NSData, NSError, NSHTTPURLResponse, NSObject, NSObjectProtocol, NSProgress, NSString, NSURL, NSURLRequest,
    NSURLResponse,
};
use objc2_web_kit::{WKDownload, WKDownloadDelegate, WKDownloadRedirectPolicy};

use super::delegates::{Verdict, text_of};
use super::files::{Files, LARGEST};
use super::site::{self, Place};
use super::view::AgentView;
use crate::downloads::mark_as_downloaded;
use ide_ui_common::back::Back;
use ide_ui_common::util::{guarded, main_after, ns};

/// How often the size of what arrives is looked at.
const LOOK: Duration = Duration::from_secs(1);

struct Running {
    download: Retained<WKDownload>,
    file: PathBuf,
}

pub(super) struct Ivars {
    view: Weak<AgentView>,
    /// The downloads that began but have no name yet.
    unnamed: Cell<usize>,
    running: RefCell<Vec<Running>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Saver` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAgentDownloads"]
    #[ivars = Ivars]
    pub(super) struct Saver;

    // SAFETY: NSObjectProtocol asks nothing of a subclass of NSObject.
    unsafe impl NSObjectProtocol for Saver {}

    // SAFETY: Each method below has its selector's signature and calls every completion handler exactly once.
    unsafe impl WKDownloadDelegate for Saver {
        #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
        fn decide_destination(
            &self,
            download: &WKDownload,
            response: &NSURLResponse,
            suggested: &NSString,
            handler: &DynBlock<dyn Fn(*mut NSURL)>,
        ) {
            let to = guarded(None, || {
                let file = self.place(download, response.expectedContentLength(), &suggested.to_string())?;
                Some(NSURL::fileURLWithPath(&ns(&file.to_string_lossy())))
            });
            let pointer = (to.as_deref()).map_or(std::ptr::null_mut(), |url| std::ptr::from_ref(url).cast_mut());
            handler.call((pointer,));
        }

        #[unsafe(method(download:willPerformHTTPRedirection:newRequest:decisionHandler:))]
        fn redirected(
            &self,
            _download: &WKDownload,
            _response: &NSHTTPURLResponse,
            request: &NSURLRequest,
            handler: &DynBlock<dyn Fn(WKDownloadRedirectPolicy)>,
        ) {
            let handler = handler.copy();
            guarded((), || self.redirect(&text_of(request.URL()), handler));
        }

        #[unsafe(method(downloadDidFinish:))]
        fn did_finish(&self, download: &WKDownload) {
            guarded((), || {
                let Some((view, file)) = self.end(download) else { return };
                let size = arrived(download);
                view.ivars().files.done(&file, size);
                mark_as_downloaded(download, &NSURL::fileURLWithPath(&ns(&file.to_string_lossy())));
                view.note("download", &format!("saved {} ({size} bytes)", file.display()));
            });
        }

        #[unsafe(method(download:didFailWithError:resumeData:))]
        fn did_fail(&self, download: &WKDownload, error: &NSError, _resume: Option<&NSData>) {
            guarded((), || {
                let ended = self.end(download);
                if let Some((_, file)) = &ended {
                    self.gone(file);
                } else {
                    self.named();
                }
                if let Some(view) = self.ivars().view.load() {
                    view.note("download", &format!("failed: {}", error.localizedDescription()));
                }
            });
        }
    }
);

/// The bytes of `download` that came so far.
fn arrived(download: &WKDownload) -> u64 {
    // SAFETY: WKDownload reports its progress, an object that lives as long as it is held.
    let progress: Retained<NSProgress> = unsafe { msg_send![download, progress] };
    u64::try_from(progress.completedUnitCount()).unwrap_or_default()
}

fn cancel(download: &WKDownload) {
    // SAFETY: Cancelling asks for nothing, and nobody wants what arrived so far.
    unsafe { download.cancel(None) };
}

impl Saver {
    pub(super) fn new(view: &AgentView) -> Retained<Saver> {
        let this = Self::alloc(MainThreadMarker::from(view)).set_ivars(Ivars {
            view: Weak::from(view),
            unnamed: Cell::new(0),
            running: RefCell::default(),
        });
        // SAFETY: NSObject's designated initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    fn place(&self, download: &WKDownload, length: i64, name: &str) -> Option<PathBuf> {
        self.named();
        let view = self.ivars().view.load()?;
        if u64::try_from(length).is_ok_and(|length| length > LARGEST) {
            view.note(
                "download",
                &format!("refused: {length} bytes are more than this browser keeps"),
            );
            return None;
        }
        let Some(file) = view.ivars().files.take(name) else {
            view.note(
                "download",
                "refused: this browser keeps no more files; close its tabs to begin anew",
            );
            return None;
        };
        self.ivars().running.borrow_mut().push(Running {
            download: Retained::from(download),
            file: file.clone(),
        });
        self.watch(&view);
        Some(file)
    }

    fn named(&self) {
        let unnamed = &self.ivars().unnamed;
        unnamed.set(unnamed.get().saturating_sub(1));
    }

    fn gone(&self, file: &Path) {
        if let Some(view) = self.ivars().view.load() {
            view.ivars().files.gone(file);
        }
    }

    fn is_busy(&self) -> bool {
        self.ivars().unnamed.get() > 0 || !self.ivars().running.borrow().is_empty()
    }

    /// Stops what grows too large, as many servers do not say how much they send.
    fn watch(&self, view: &AgentView) {
        let (back, number) = (Back::new(view.agents(), MainThreadMarker::from(view)), view.id());
        main_after(LOOK, move || {
            back.with(|agents| {
                let Some(view) = agents.with_id(number) else { return };
                let Some(saver) = view.ivars().saver.get() else { return };
                let is_large = |running: &mut Running| arrived(&running.download) > LARGEST;
                let large: Vec<Running> = saver.ivars().running.borrow_mut().extract_if(.., is_large).collect();
                for running in large {
                    cancel(&running.download);
                    view.ivars().files.gone(&running.file);
                    view.note("download", "stopped: it became larger than this browser keeps");
                }
                if !saver.ivars().running.borrow().is_empty() {
                    saver.watch(&view);
                }
            });
        });
    }

    /// Lets a download go on at `url` where the user allows its site.
    fn redirect(&self, url: &str, handler: RcBlock<dyn Fn(WKDownloadRedirectPolicy)>) {
        let verdict = Verdict::new(move |allowed| {
            handler.call((if allowed {
                WKDownloadRedirectPolicy::Allow
            } else {
                WKDownloadRedirectPolicy::Cancel
            },));
        });
        let (Some(view), Place::Site(origin)) = (self.ivars().view.load(), site::place(url)) else {
            return;
        };
        view.ask(origin, move |allowed| verdict.give(allowed));
    }

    /// Forgets `download`, which ended; its tab and its file.
    fn end(&self, download: &WKDownload) -> Option<(Retained<AgentView>, PathBuf)> {
        let mut running = self.ivars().running.borrow_mut();
        let at = running.iter().position(|one| std::ptr::eq(&*one.download, download))?;
        let file = running.remove(at).file;
        Some((self.ivars().view.load()?, file))
    }

    /// Stops every download, as the tab goes.
    pub(super) fn stop(&self, files: &Files) {
        for running in self.ivars().running.take() {
            cancel(&running.download);
            files.gone(&running.file);
        }
    }
}

impl AgentView {
    /// Has `download` end in the agent's folder.
    pub(super) fn save(&self, download: &WKDownload) {
        let saver = self.ivars().saver.get_or_init(|| Saver::new(self));
        // SAFETY: The download keeps its delegate weakly; the view holds it and stops its downloads as it goes.
        unsafe { download.setDelegate(Some(ProtocolObject::from_ref(&**saver))) };
        let unnamed = &saver.ivars().unnamed;
        unnamed.set(unnamed.get() + 1);
        self.saves();
    }

    /// Whether a download of this tab still runs.
    pub(super) fn is_saving(&self) -> bool {
        self.ivars().saver.get().is_some_and(|saver| saver.is_busy())
    }
}
