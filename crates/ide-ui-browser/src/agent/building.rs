//! Making an agent's tab: its views and its place beside the user's tabs.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use objc2::rc::{Retained, Weak};
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, msg_send};
use objc2_app_kit::NSView;
use objc2_foundation::{NSRect, NSSize};
use splat_i18n::t;

use super::console::{self, Log};
use super::page;
use super::view::{AgentView, Ivars, Parts};
use super::{Agents, Caller};
use crate::controls::Controls;
use crate::failure::FailurePage;
use crate::host::host;
use crate::{observed, web};
use ide_ui_common::build;
use ide_ui_common::util::{activate, pin_sides};

/// The size of a page whose tab never showed, which a script needs to find what is where.
const UNSEEN: NSSize = NSSize::new(1280.0, 860.0);
/// The least width and height of a page a script can work in.
const LEAST: f64 = 200.0;

impl AgentView {
    /// The tab of `caller`, empty, beside the user's tabs of its workspace; `None` once that closed.
    pub(super) fn open(agents: &Rc<Agents>, mtm: MainThreadMarker, caller: &Caller) -> Option<Retained<AgentView>> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            agents: Rc::clone(agents),
            who: caller.who.clone(),
            shielded: Cell::new(caller.who.machine.is_none()),
            tab: Cell::new(None),
            allow: RefCell::new(Rc::clone(&caller.allow)),
            parts: OnceCell::new(),
            log: Rc::new(Log::default()),
            world: page::world(mtm),
            call: RefCell::new(None),
            asking: Cell::new(0),
            passed: RefCell::new(None),
            shown: RefCell::new(None),
            asked: RefCell::new(None),
            pages: Cell::new(0),
            read: Cell::new(None),
            failure: RefCell::new(None),
            title: RefCell::new(String::new()),
        });
        // SAFETY: NSView's designated initializer, called once on the newly allocated object.
        let this: Retained<AgentView> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        this.build(mtm);
        let id = format!("agent-browser:{}", caller.who.agent);
        let tab = host().add_agent_tab(
            caller.who.workspace,
            &id,
            t("Browser des Agenten"),
            Retained::into_super(this.clone()),
        )?;
        this.ivars().tab.set(Some(tab));
        agents.views.borrow_mut().push(Weak::from_retained(&this));
        Some(this)
    }

    fn build(&self, mtm: MainThreadMarker) {
        let config = web::private_configuration(mtm);
        console::listen(mtm, &config, &self.ivars().log);
        let web = web::new_view(mtm, &config);
        let controls = Controls::new(mtm, self, ProtocolObject::from_ref(self), host().leading_inset(), false);
        let failure = FailurePage::new(mtm, self, false);
        self.lay_out(&controls.row, &[&web, failure.view()]);
        // SAFETY: WebKit holds both delegates weakly, and `Drop` clears them before this view goes.
        unsafe {
            web.setNavigationDelegate(Some(ProtocolObject::from_ref(self)));
            web.setUIDelegate(Some(ProtocolObject::from_ref(self)));
        }
        observed::follow(&web, self);
        self.set_parts(Parts { web, controls, failure });
    }

    /// Stacks the navigation row and a separator and gives the rest to the pages, which overlap.
    fn lay_out(&self, row: &NSView, pages: &[&NSView]) {
        let line = build::line(self.mtm());
        for view in [row, &*line].into_iter().chain(pages.iter().copied()) {
            self.addSubview(view);
            view.setTranslatesAutoresizingMaskIntoConstraints(false);
            pin_sides(view, self, 0.0);
        }
        activate([
            row.topAnchor().constraintEqualToAnchor(&self.topAnchor()),
            line.topAnchor().constraintEqualToAnchor(&row.bottomAnchor()),
        ]);
        for page in pages {
            activate([
                page.topAnchor().constraintEqualToAnchor(&line.bottomAnchor()),
                page.bottomAnchor().constraintEqualToAnchor(&self.bottomAnchor()),
            ]);
        }
    }

    /// Gives the page its size also while its tab never showed, as a page without one lays nothing out.
    pub(super) fn make_room(&self) {
        let small = || {
            let size = self.web().frame().size;
            size.width < LEAST || size.height < LEAST
        };
        if !small() {
            return;
        }
        if let Some(window) = self.window() {
            window.layoutIfNeeded();
        }
        if small() {
            self.setFrameSize(UNSEEN);
            self.layoutSubtreeIfNeeded();
        }
    }
}
