//! Downloads from browser tabs: each asks where to save with a save panel, and the saved file is marked as coming
//! from the web, so Gatekeeper checks it before it first opens. Where the host's limits say so, a tab has one save panel
//! open at most, and more downloads its page starts meanwhile are dropped.

use std::cell::{OnceCell, RefCell};
use std::rc::Weak;

use block2::{DynBlock, RcBlock};
use ide_ui_common::alert::Alert;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSModalResponse, NSModalResponseOK, NSSavePanel};
use objc2_foundation::{
    NSData, NSDictionary, NSError, NSFileManager, NSObjectProtocol, NSSearchPathDirectory, NSSearchPathDomainMask,
    NSString, NSURL, NSURLResponse,
};
use objc2_web_kit::{WKDownload, WKDownloadDelegate, WKWebView};
use splat_i18n::t;

use crate::rules::Rules;
use ide_ui_common::constant;
use ide_ui_common::util::{guarded, ns};

/// The browser tabs a finished download tells.
pub(crate) trait Tabs {
    /// The download that started in the tab whose page is `page` finished as `file`.
    fn downloaded(&self, page: &WKWebView, file: &NSURL);
}

pub(crate) struct Ivars {
    running: RefCell<Vec<Running>>,
    /// The tabs with a save panel open, by their web view, `None` for downloads whose tab is gone.
    asking: RefCell<Vec<Asking>>,
    rules: &'static dyn Rules,
    tabs: Weak<dyn Tabs>,
}

/// A download under way.
struct Running {
    download: Retained<WKDownload>,
    /// Where it writes to.
    file: Retained<NSURL>,
    /// The file it replaces, where it lies in the Trash.
    replaced: Option<Retained<NSURL>>,
}

/// The tab a save panel asks for; the view is kept so that no other takes its place in memory meanwhile.
struct Asking(Option<Retained<WKWebView>>);

impl PartialEq for Asking {
    fn eq(&self, other: &Asking) -> bool {
        match (&self.0, &other.0) {
            (Some(one), Some(other)) => std::ptr::eq(&**one, &**other),
            (None, None) => true,
            _ => false,
        }
    }
}

/// Notes that a save panel opens for `tab`, unless one is open for it already; whether it may open.
fn begin_asking<T: PartialEq>(asking: &mut Vec<T>, tab: T) -> bool {
    if asking.contains(&tab) {
        return false;
    }
    asking.push(tab);
    true
}

/// Notes that the save panel for `tab` closed.
fn end_asking<T: PartialEq>(asking: &mut Vec<T>, tab: &T) {
    asking.retain(|open| open != tab);
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Downloads` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEBrowserDownloads"]
    #[ivars = Ivars]
    pub(crate) struct Downloads;

    // SAFETY: NSObjectProtocol asks nothing of a subclass of NSObject.
    unsafe impl NSObjectProtocol for Downloads {}

    // SAFETY: Each method below has its selector's signature and calls every completion handler exactly once.
    unsafe impl WKDownloadDelegate for Downloads {
        #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
        fn decide_destination(
            &self,
            download: &WKDownload,
            _response: &NSURLResponse,
            suggested: &NSString,
            handler: &DynBlock<dyn Fn(*mut NSURL)>,
        ) {
            let handler = handler.copy();
            let fallback = handler.clone();
            let finished = guarded(false, || {
                self.ask_destination(download, &suggested.to_string(), handler);
                true
            });
            if !finished {
                fallback.call((std::ptr::null_mut(),));
            }
        }

        #[unsafe(method(downloadDidFinish:))]
        fn did_finish(&self, download: &WKDownload) {
            guarded((), || {
                if let Some(Running { file, .. }) = self.take(download) {
                    mark_as_downloaded(download, &file);
                    // SAFETY: The download is valid during the delegate call that passed it.
                    let page = unsafe { download.webView() };
                    if let (Some(page), Some(tabs)) = (page, self.ivars().tabs.upgrade()) {
                        tabs.downloaded(&page, &file);
                    }
                }
            });
        }

        #[unsafe(method(download:didFailWithError:resumeData:))]
        fn did_fail(&self, download: &WKDownload, error: &NSError, _resume: Option<&NSData>) {
            guarded((), || {
                if let Some(Running {
                    file,
                    replaced: Some(replaced),
                    ..
                }) = self.take(download)
                {
                    put_back(&replaced, &file);
                }
                let cancelled = error.domain().to_string() == "NSURLErrorDomain" && error.code() == -999;
                if !cancelled {
                    report_failure(download, error);
                }
            });
        }
    }
);

/// The delegate of every download with the downloads that run.
#[derive(Default)]
pub(crate) struct Downloading {
    downloads: OnceCell<Retained<Downloads>>,
}

/// The delegate of every download, which lives as long as `running`, the app's, so a download outlives the tab it started
/// in; it follows `rules` and tells `tabs`.
pub(crate) fn delegate(
    running: &Downloading,
    rules: &'static dyn Rules,
    tabs: Weak<dyn Tabs>,
    mtm: MainThreadMarker,
) -> Retained<ProtocolObject<dyn WKDownloadDelegate>> {
    let downloads = running
        .downloads
        .get_or_init(|| {
            let ivars = Ivars {
                running: RefCell::default(),
                asking: RefCell::default(),
                rules,
                tabs,
            };
            let this = Downloads::alloc(mtm).set_ivars(ivars);
            // SAFETY: NSObject's initializer, called once on the newly allocated object.
            unsafe { msg_send![super(this), init] }
        })
        .clone();
    ProtocolObject::from_retained(downloads)
}

impl Downloads {
    /// Shows the save panel, as a sheet on the tab's window while it has one, and hands WebKit the chosen file or
    /// nothing, which cancels the download.
    fn ask_destination(&self, download: &WKDownload, suggested: &str, handler: RcBlock<dyn Fn(*mut NSURL)>) {
        #[cfg(feature = "selftest")]
        if super::host::host().is_selftest() {
            self.save_without_asking(download, suggested, &handler);
            return;
        }
        // SAFETY: The download's view is valid while WebKit asks about the download.
        let tab = Asking(unsafe { download.webView() });
        if self.ivars().rules.limits().one_save_panel
            && !begin_asking(&mut self.ivars().asking.borrow_mut(), Asking(tab.0.clone()))
        {
            ide_ui_common::diag::report(
                "a download",
                "dropped, as its tab's save panel is still open for another",
            );
            handler.call((std::ptr::null_mut(),));
            return;
        }
        let mtm = self.mtm();
        let panel = NSSavePanel::savePanel(mtm);
        panel.setNameFieldStringValue(&ns(suggested));
        panel.setCanCreateDirectories(true);
        let folders = NSFileManager::defaultManager().URLsForDirectory_inDomains(
            NSSearchPathDirectory::DownloadsDirectory,
            NSSearchPathDomainMask::UserDomainMask,
        );
        panel.setDirectoryURL(folders.firstObject().as_deref());
        // SAFETY: The download's view is valid while WebKit asks about the download.
        let window = unsafe { download_window(download) };
        let this = objc2::rc::Weak::from(self);
        let download = objc2::Message::retain(download);
        let chosen = panel.clone();
        let done = RcBlock::new(move |response: NSModalResponse| {
            guarded((), || {
                if let Some(this) = this.load() {
                    end_asking(&mut this.ivars().asking.borrow_mut(), &tab);
                }
                // WebKit waits for its completion handler, so it is called even when choosing the file panics.
                let destination = guarded(None, || {
                    let file = (response == NSModalResponseOK).then(|| chosen.URL()).flatten()?;
                    this.load()?.begin(&download, &file).then_some(file)
                });
                let pointer = destination
                    .as_ref()
                    .map_or(std::ptr::null_mut(), |file| Retained::as_ptr(file).cast_mut());
                handler.call((pointer,));
            });
        });
        match window {
            Some(window) => panel.beginSheetModalForWindow_completionHandler(&window, &done),
            None => {
                let response = panel.runModal();
                done.call((response,));
            }
        }
    }

    /// Notes that `download` writes to `file`, once a file of that name is out of its way; false where it cannot be
    /// moved, which the user hears of.
    fn begin(&self, download: &WKDownload, file: &NSURL) -> bool {
        match make_room(file) {
            Ok(replaced) => {
                self.ivars().running.borrow_mut().push(Running {
                    download: objc2::Message::retain(download),
                    file: objc2::Message::retain(file),
                    replaced,
                });
                true
            }
            Err(error) => {
                report_failure(download, &error);
                false
            }
        }
    }

    /// Forgets `download`, and returns what was known of it.
    fn take(&self, download: &WKDownload) -> Option<Running> {
        let mut running = self.ivars().running.borrow_mut();
        let index = running
            .iter()
            .position(|running| std::ptr::eq(&*running.download, download))?;
        Some(running.remove(index))
    }
}

/// Moves `file`, if there is one, to the Trash, as WebKit writes only to a file that does not exist yet; where it lies
/// there.
fn make_room(file: &NSURL) -> Result<Option<Retained<NSURL>>, Retained<NSError>> {
    if file.checkResourceIsReachableAndReturnError().is_err() {
        return Ok(None);
    }
    let mut trashed = None;
    NSFileManager::defaultManager().trashItemAtURL_resultingItemURL_error(file, Some(&mut trashed))?;
    Ok(trashed)
}

/// Moves `replaced` out of the Trash back to `file`, unless something lies there by now.
fn put_back(replaced: &NSURL, file: &NSURL) {
    if file.checkResourceIsReachableAndReturnError().is_ok() {
        return;
    }
    if let Err(error) = NSFileManager::defaultManager().moveItemAtURL_toURL_error(replaced, file) {
        ide_ui_common::diag::report("putting back the file a failed download replaced", error.code());
    }
}

/// The window of the tab a download started in, if it is still open.
///
/// # Safety
/// `download` must be one WebKit handed to a delegate method.
unsafe fn download_window(download: &WKDownload) -> Option<Retained<objc2_app_kit::NSWindow>> {
    // SAFETY: The caller passes a download from WebKit, whose view is nil or alive.
    unsafe { download.webView() }.and_then(|web| web.window())
}

/// Marks `file` as downloaded from the web, as browsers do: macOS then checks it before it first opens.
pub(crate) fn mark_as_downloaded(download: &WKDownload, file: &NSURL) {
    // SAFETY: The download is valid during the delegate call that passed it.
    let source = unsafe { download.originalRequest() }.and_then(|request| request.URL());
    let mut keys: Vec<Retained<NSString>> = vec![ns("LSQuarantineAgentName"), ns("LSQuarantineType")];
    let mut values: Vec<Retained<AnyObject>> = vec![
        object(ns(&ide_core::identity::identity().name)),
        object(ns("LSQuarantineTypeWebDownload")),
    ];
    if let Some(source) = source {
        keys.push(ns("LSQuarantineDataURL"));
        values.push(object(source));
    }
    let key_refs: Vec<&NSString> = keys.iter().map(|k| &**k).collect();
    let properties = NSDictionary::from_retained_objects(&key_refs, &values);
    let properties: &AnyObject = &properties;
    let key = constant!(objc2_foundation::NSURLQuarantinePropertiesKey);
    // SAFETY: The quarantine properties take a dictionary with the keys of LSQuarantine.h, which these strings are.
    let marked = unsafe { file.setResourceValue_forKey_error(Some(properties), key) };
    if let Err(error) = marked {
        ide_ui_common::diag::report("marking a download", error.code());
    }
}

fn object<T: objc2::ClassType + 'static>(value: Retained<T>) -> Retained<AnyObject> {
    value.into()
}

fn report_failure(download: &WKDownload, error: &NSError) {
    // SAFETY: The download is valid during the delegate call that passed it.
    let Some(window) = (unsafe { download_window(download) }) else {
        ide_ui_common::diag::report("a download failed", error.code());
        return;
    };
    Alert::new(window.mtm(), t("Download fehlgeschlagen"))
        .informative(&error.localizedDescription().to_string())
        .sheet(&window, |_| {});
}

#[cfg(feature = "selftest")]
mod selftest_probe;

#[cfg(test)]
mod tests {
    use super::*;

    /// A page that loops over `<a download>` opens one save panel in its tab, not one per download; another tab
    /// still opens its own, and the tab opens the next once its panel closed.
    #[test]
    fn a_tab_has_one_save_panel_open_at_most() {
        let mut asking = Vec::new();
        assert!(begin_asking(&mut asking, 1));
        assert!((0..100).all(|_| !begin_asking(&mut asking, 1)));
        assert!(begin_asking(&mut asking, 2));
        end_asking(&mut asking, &1);
        assert!(begin_asking(&mut asking, 1));
        assert_eq!(asking, [2, 1]);
    }

    fn url(path: &std::path::Path) -> Retained<NSURL> {
        NSURL::fileURLWithPath(&ns(&path.to_string_lossy()))
    }

    #[test]
    fn a_failed_download_gives_back_the_file_it_replaced() {
        let folder = ide_core::testing::scratch("download-put-back");
        let (trashed, file) = (folder.join("trashed.txt"), folder.join("report.txt"));
        std::fs::write(&trashed, "old").unwrap();
        put_back(&url(&trashed), &url(&file));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "old");
        assert!(!trashed.exists());
    }

    #[test]
    fn a_file_that_lies_there_by_now_is_never_overwritten() {
        let folder = ide_core::testing::scratch("download-taken");
        let (trashed, file) = (folder.join("trashed.txt"), folder.join("report.txt"));
        std::fs::write(&trashed, "old").unwrap();
        std::fs::write(&file, "new").unwrap();
        put_back(&url(&trashed), &url(&file));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(&trashed).unwrap(), "old");
    }
}
