//! A file the iPhone shows as Quick Look does rather than as text (E264): it fetches the file from the Mac, shows it in
//! the system's preview and goes back to its folder once the preview closes.

use std::cell::{OnceCell, RefCell};
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use ide_central::wire::{AttachedFile, Call};
use ide_companion::deliver::Failure;
use ide_companion::outbox::write_atomic;
use ide_companion::{Detail, FilePreview, Want};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_foundation::{NSObjectProtocol, NSURL};
use objc2_ui_kit::{
    UIColor, UIDocumentInteractionController, UIDocumentInteractionControllerDelegate,
    UINavigationItemLargeTitleDisplayMode, UIResponder, UIViewController,
};
use splat_i18n::t;

use crate::appearance::{guarded, ns};
use crate::fetched::unusable;
use crate::hub_link::pages::{self, Asker};
use crate::screen;

/// Where the file comes from.
pub(crate) enum Origin {
    /// From a project, or the demo's in place of it.
    Project(Want, bool),
    /// From the server of this prefix, as this call answers it as [`AttachedFile`].
    Hub(String, Box<Call>),
}

pub(crate) struct Ivars {
    origin: Origin,
    name: String,
    /// The system's preview of the file, kept while it shows.
    shown: OnceCell<Retained<UIDocumentInteractionController>>,
    /// The file received, removed when the screen goes.
    file: RefCell<Option<PathBuf>>,
}

define_class!(
    // SAFETY: UIViewController has no subclassing requirements and `PreviewController` does not implement Drop.
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionPreview"]
    #[ivars = Ivars]
    pub(crate) struct PreviewController;

    unsafe impl NSObjectProtocol for PreviewController {}

    impl PreviewController {
        #[unsafe(method(viewDidLoad))]
        fn did_load(&self) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewDidLoad] };
            guarded((), || self.load());
        }

        #[unsafe(method(viewDidDisappear:))]
        fn did_disappear(&self, animated: bool) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewDidDisappear: animated] };
            guarded((), || {
                if self.navigationController().is_none() {
                    self.forget_file();
                }
            });
        }
    }

    unsafe impl UIDocumentInteractionControllerDelegate for PreviewController {
        #[unsafe(method_id(documentInteractionControllerViewControllerForPreview:))]
        fn host(&self, _shown: &UIDocumentInteractionController) -> Retained<UIViewController> {
            self.navigationController()
                .map_or_else(|| self.retain().into_super(), Retained::into_super)
        }

        #[unsafe(method(documentInteractionControllerDidEndPreview:))]
        fn ended(&self, _shown: &UIDocumentInteractionController) {
            guarded((), || {
                if let Some(navigation) = self.navigationController() {
                    navigation.popViewControllerAnimated(true);
                }
            });
        }
    }
);

impl PreviewController {
    /// The screen that previews file `name`, which comes from `origin`.
    pub(crate) fn new(mtm: MainThreadMarker, name: &str, origin: Origin) -> Retained<PreviewController> {
        let this = PreviewController::alloc(mtm).set_ivars(Ivars {
            origin,
            name: name.to_owned(),
            shown: OnceCell::new(),
            file: RefCell::new(None),
        });
        // SAFETY: `init` calls UIViewController's designated initializer and the ivars are set.
        let this: Retained<PreviewController> = unsafe { msg_send![super(this), init] };
        this.setHidesBottomBarWhenPushed(true);
        this.setTitle(Some(&ns(name)));
        this.navigationItem()
            .setLargeTitleDisplayMode(UINavigationItemLargeTitleDisplayMode::Never);
        this
    }

    fn load(&self) {
        if let Some(view) = self.view() {
            view.setBackgroundColor(Some(&UIColor::systemBackgroundColor()));
        }
        screen::loading(self.as_super());
        let weak = objc2::rc::Weak::from(self);
        let came = move |_, found| match weak.load() {
            Some(this) => this.show(found),
            None => {
                if let Ok(Detail::Preview(preview)) = found {
                    remove(preview.local.as_deref());
                }
            }
        };
        match &self.ivars().origin {
            Origin::Project(want, demo) => {
                let alive = crate::remote::watch(self);
                crate::remote::fetch_while(self.mtm(), want.clone(), *demo, alive, came);
            }
            Origin::Hub(prefix, call) => {
                let call = call.clone();
                let read = move |asker: &mut Asker<'_>| asker.read(&call).and_then(|file| received(&file));
                pages::ask(self.mtm(), prefix, read, came);
            }
        }
    }

    fn show(&self, found: Result<Detail, Failure>) {
        let preview = match found {
            Ok(Detail::Preview(preview)) => preview,
            other => return self.failed(&unusable(other)),
        };
        if let Some(reason) = &preview.reason {
            remove(preview.local.as_deref());
            return screen::empty(self.as_super(), "doc", &self.ivars().name, Some(reason));
        }
        let file = match self.named(&preview) {
            Ok(file) => file,
            Err(why) => {
                crate::diag::failed("keeping a file for its preview", &why);
                remove(preview.local.as_deref());
                return self.failed(t("Die Datei kam nicht auf dem iPhone an."));
            }
        };
        screen::clear(self.as_super());
        let url = NSURL::fileURLWithPath(&ns(&file.to_string_lossy()));
        *self.ivars().file.borrow_mut() = Some(file);
        let shown = UIDocumentInteractionController::interactionControllerWithURL(&url, self.mtm());
        shown.setDelegate(Some(ProtocolObject::from_ref(self)));
        shown.setName(Some(&ns(&self.ivars().name)));
        if !shown.presentPreviewAnimated(true) {
            return screen::empty(
                self.as_super(),
                "doc",
                &self.ivars().name,
                Some(t("Das iPhone kann diese Art Datei nicht zeigen.")),
            );
        }
        let _ = self.ivars().shown.set(shown);
    }

    fn failed(&self, why: &str) {
        let weak = objc2::rc::Weak::from(self);
        screen::failed(self.as_super(), why, move || {
            if let Some(this) = weak.load() {
                this.load();
            }
        });
    }

    /// The received file under the name it has on the Mac, which tells the preview its kind.
    fn named(&self, preview: &FilePreview) -> std::io::Result<PathBuf> {
        let name = Path::new(&self.ivars().name).file_name();
        let (Some(received), Some(name)) = (preview.local.as_deref(), name) else {
            return Err(std::io::ErrorKind::NotFound.into());
        };
        let folder = std::env::temp_dir().join(format!("preview-{}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let file = folder.join(name);
        std::fs::rename(received, &file)?;
        Ok(file)
    }

    fn forget_file(&self) {
        remove(self.ivars().file.borrow_mut().take().as_deref());
    }
}

/// Keeps `file` until its preview takes it.
fn received(file: &AttachedFile) -> Result<Detail, Failure> {
    let lost = || Failure::Lost(t("Die Datei kam nicht auf dem iPhone an.").to_owned());
    let content = BASE64.decode(&file.content).map_err(|_| lost())?;
    let local = std::env::temp_dir().join(format!(
        "attachment-{}",
        std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_nanos()
    ));
    write_atomic(&local, &content).map_err(|why| {
        crate::diag::failed("keeping an attachment for its preview", &why);
        lost()
    })?;
    crate::protected::protect(&local);
    Ok(Detail::Preview(FilePreview {
        path: file.name.clone(),
        size: content.len() as u64,
        reason: None,
        local: Some(local),
    }))
}

/// Removes a received file nobody shows.
fn remove(file: Option<&Path>) {
    if let Some(file) = file {
        let _ = std::fs::remove_file(file);
    }
}
