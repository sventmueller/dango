//! Making a tab's view and the views in it, at once or once the tab first shows.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use ide_browser::address::Address;
use ide_ui_common::build;
use ide_ui_common::util::{activate, item, pin_sides, set_target};
use ide_ui_common::workspace_host::WorkspaceId;
use objc2::rc::{Retained, Weak};
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, msg_send, sel};
use objc2_app_kit::{NSMenu, NSView};
use objc2_foundation::NSRect;
use objc2_web_kit::WKWebViewConfiguration;
use splat_i18n::t;

use super::{Around, BrowserView, Ivars, Parts, State, Wake, discard};
use crate::controls::Controls;
use crate::failure::FailurePage;
use crate::notice::Notice;
use crate::web;

impl BrowserView {
    /// A tab's view in `workspace`, named `key` in the tab bar. A pop-up must use the configuration
    /// WebKit hands over; other tabs get a new one.
    pub(crate) fn new(
        browser: &Rc<State>,
        around: &'static dyn Around,
        mtm: MainThreadMarker,
        workspace: WorkspaceId,
        configuration: Option<&WKWebViewConfiguration>,
        key: String,
    ) -> Retained<BrowserView> {
        let this = Self::unbuilt(browser, around, mtm, workspace, key, None);
        let own;
        let configuration = match configuration {
            Some(configuration) => configuration,
            None => {
                own = web::configuration(mtm);
                &own
            }
        };
        this.build(mtm, configuration);
        this
    }

    /// A tab's view in `workspace` that shows `asked` and builds its page only once it first shows, then does `wake`.
    pub(crate) fn waiting(
        browser: &Rc<State>,
        around: &'static dyn Around,
        mtm: MainThreadMarker,
        workspace: WorkspaceId,
        key: String,
        asked: Address,
        wake: Wake,
    ) -> Retained<BrowserView> {
        let this = Self::unbuilt(browser, around, mtm, workspace, key, Some(asked));
        *this.ivars().waiting.borrow_mut() = Some(wake);
        let view = Weak::from(&*this);
        ide_ui_common::panel::when_first_shown(&this, move || {
            if let Some(view) = view.load() {
                view.wake();
            }
        });
        this
    }

    fn unbuilt(
        browser: &Rc<State>,
        around: &'static dyn Around,
        mtm: MainThreadMarker,
        workspace: WorkspaceId,
        key: String,
        asked: Option<Address>,
    ) -> Retained<BrowserView> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            browser: browser.clone(),
            around,
            workspace,
            key,
            tab: Cell::new(None),
            parts: OnceCell::new(),
            waiting: RefCell::new(None),
            asked: RefCell::new(asked),
            failure: RefCell::new(None),
            title: RefCell::new(String::new()),
            discard: discard::Discard::default(),
        });
        // SAFETY: NSView's designated initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    }

    /// Builds the page of a tab that waited to show, and does what it waited for.
    pub(super) fn wake(&self) {
        if self.ivars().parts.get().is_some() {
            return;
        }
        let mtm = self.mtm();
        self.build(mtm, &web::configuration(mtm));
        let waiting = self.ivars().waiting.take();
        match waiting {
            Some(Wake::Go(address)) => self.go(address),
            Some(Wake::Run(run)) => {
                let view = Weak::from(self);
                run(Box::new(move |url| {
                    if let Some(view) = view.load() {
                        view.go(Address::of_url(url));
                    }
                }));
            }
            None => self.refresh(),
        }
    }

    fn build(&self, mtm: MainThreadMarker, configuration: &WKWebViewConfiguration) {
        let web = web::new_view(mtm, configuration);
        let controls = Controls::new(
            mtm,
            self,
            ProtocolObject::from_ref(self),
            self.around().leading_inset(),
            true,
        );
        let failure = FailurePage::new(mtm, self, true);
        let notice = Notice::new(mtm, self);
        self.lay_out(&controls.row, notice.view(), &[&web, failure.view()]);
        self.attach_web(&web);
        let shortcuts = self.shortcuts(mtm);
        let _ = self.ivars().parts.set(Parts {
            web: RefCell::new(Some(web)),
            controls,
            failure,
            notice,
            shortcuts,
        });
        discard::watch(self);
    }

    /// Stacks the navigation row, a separator and the notice bar, and gives the rest to the pages, which overlap.
    fn lay_out(&self, row: &NSView, notice: &NSView, pages: &[&NSView]) {
        let line = build::line(self.mtm());
        let mut above = None;
        for view in [row, &line, notice] {
            self.addSubview(view);
            view.setTranslatesAutoresizingMaskIntoConstraints(false);
            let top = match above {
                Some(above) => view.topAnchor().constraintEqualToAnchor(&NSView::bottomAnchor(above)),
                None => view.topAnchor().constraintEqualToAnchor(&self.topAnchor()),
            };
            top.setActive(true);
            pin_sides(view, self, 0.0);
            above = Some(view);
        }
        for page in pages {
            self.addSubview(page);
            page.setTranslatesAutoresizingMaskIntoConstraints(false);
            activate([
                page.topAnchor().constraintEqualToAnchor(&notice.bottomAnchor()),
                page.leadingAnchor().constraintEqualToAnchor(&self.leadingAnchor()),
                page.trailingAnchor().constraintEqualToAnchor(&self.trailingAnchor()),
                page.bottomAnchor().constraintEqualToAnchor(&self.bottomAnchor()),
            ]);
        }
    }

    /// The tab's shortcuts, as items of a menu that `performKeyEquivalent:` asks, so they match keys
    /// as the menu bar does, but only while the tab shows.
    fn shortcuts(&self, mtm: MainThreadMarker) -> Retained<NSMenu> {
        let keys = self.around().keys();
        let menu = NSMenu::new(mtm);
        for (key, title, action) in [
            (keys.focus_address, t("Adresse"), sel!(ideBrowserFocusAddress:)),
            (keys.reload, t("Neu laden"), sel!(ideBrowserReload:)),
            (keys.back, t("Zurück"), sel!(ideBrowserBack:)),
            (keys.forward, t("Vorwärts"), sel!(ideBrowserForward:)),
        ] {
            let Some(key) = key else { continue };
            let entry = item(mtm, title, Some(action), &key);
            set_target(&entry, self);
            menu.addItem(&entry);
        }
        menu
    }
}
