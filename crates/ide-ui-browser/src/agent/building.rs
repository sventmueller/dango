//! Making an agent's tab: its views and its place beside the user's tabs.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use objc2::rc::{Retained, Weak};
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, msg_send};
use objc2_app_kit::NSView;
use objc2_foundation::{NSRect, NSSize};
use objc2_web_kit::WKWebViewConfiguration;
use splat_i18n::t;

use super::console::Log;
use super::files::Files;
use super::network::Traffic;
use super::view::{AgentView, Dialog, Ivars, Parts, Room, Shield};
use super::{Agents, Allow, Who, hooks, page, way_out};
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
    /// A new tab of `who`, empty, beside the user's tabs of its workspace, or one a page opened with `config`; `None`
    /// once the workspace closed.
    pub(super) fn open(
        agents: &Rc<Agents>,
        mtm: MainThreadMarker,
        (who, allow): (&Who, &Allow),
        config: Option<&WKWebViewConfiguration>,
    ) -> Option<Retained<AgentView>> {
        let others = agents.all_of(who);
        let files = others.first().map(|other| Rc::clone(&other.ivars().files));
        let number = agents.free_number(who);
        let this = Self::alloc(mtm).set_ivars(Ivars {
            agents: Rc::clone(agents),
            who: who.clone(),
            number,
            id: agents.next_call(),
            chosen: Cell::new(0),
            files: files.unwrap_or_else(|| Rc::new(Files::new())),
            shield: Shield::default(),
            tab: Cell::new(None),
            allow: RefCell::new(Rc::clone(allow)),
            parts: OnceCell::new(),
            log: Rc::new(Log::default()),
            traffic: Rc::new(Traffic::default()),
            mocks: RefCell::default(),
            dialog: RefCell::new(Dialog::default()),
            saver: OnceCell::new(),
            room: Room::default(),
            world: page::world(mtm),
            call: RefCell::new(None),
            asking: Cell::new(0),
            passed: RefCell::new(None),
            shown: RefCell::new(None),
            asked: RefCell::new(None),
            pages: Cell::new(0),
            read: Cell::new(None),
            failure: RefCell::new(None),
            aside: RefCell::default(),
            trouble: RefCell::new(None),
            title: RefCell::new(String::new()),
        });
        // SAFETY: NSView's designated initializer, called once on the newly allocated object.
        let this: Retained<AgentView> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        this.build(mtm, config);
        let id = match number {
            1 => format!("agent-browser:{}", who.agent),
            _ => format!("agent-browser:{}:{number}", who.agent),
        };
        let tab = host().add_agent_tab(
            who.workspace,
            &id,
            t("Browser des Agenten"),
            Retained::into_super(this.clone()),
        )?;
        this.ivars().tab.set(Some(tab));
        agents.views.borrow_mut().push(Weak::from_retained(&this));
        Some(this)
    }

    fn build(&self, mtm: MainThreadMarker, opened: Option<&WKWebViewConfiguration>) {
        let own = match (opened, self.agents().all_of(self.who()).first()) {
            (Some(_), _) => None,
            (None, Some(other)) => Some(web::private_beside(mtm, other.web())),
            (None, None) => Some(web::private_configuration(mtm)),
        };
        let Some(config) = opened.or(own.as_deref()) else {
            return;
        };
        way_out::lead(self, config);
        hooks::install(mtm, config, &self.ivars().log, &self.ivars().traffic);
        let web = web::new_view(mtm, config);
        let controls = Controls::new(mtm, self, ProtocolObject::from_ref(self), host().leading_inset(), false);
        let failure = FailurePage::new(mtm, self, false);
        self.setClipsToBounds(true);
        self.lay_out(&controls.row, &web, failure.view());
        // SAFETY: WebKit holds both delegates weakly, and `Drop` clears them before this view goes.
        unsafe {
            web.setNavigationDelegate(Some(ProtocolObject::from_ref(self)));
            web.setUIDelegate(Some(ProtocolObject::from_ref(self)));
        }
        observed::follow(&web, self);
        self.set_parts(Parts { web, controls, failure });
    }

    /// Stacks the navigation row and a separator and gives the rest to the page and what stands in for it, which overlap.
    fn lay_out(&self, row: &NSView, web: &NSView, failure: &NSView) {
        let line = build::line(self.mtm());
        for view in [row, &*line, web, failure] {
            self.addSubview(view);
            view.setTranslatesAutoresizingMaskIntoConstraints(false);
        }
        for view in [row, &*line, failure] {
            pin_sides(view, self, 0.0);
        }
        // The size an agent gives its page takes the place of these two.
        let edges = vec![
            web.trailingAnchor().constraintEqualToAnchor(&self.trailingAnchor()),
            web.bottomAnchor().constraintEqualToAnchor(&self.bottomAnchor()),
        ];
        activate(edges.clone());
        *self.ivars().room.edges.borrow_mut() = edges;
        activate([
            row.topAnchor().constraintEqualToAnchor(&self.topAnchor()),
            line.topAnchor().constraintEqualToAnchor(&row.bottomAnchor()),
        ]);
        activate([
            web.leadingAnchor().constraintEqualToAnchor(&self.leadingAnchor()),
            web.topAnchor().constraintEqualToAnchor(&line.bottomAnchor()),
            failure.topAnchor().constraintEqualToAnchor(&line.bottomAnchor()),
            failure.bottomAnchor().constraintEqualToAnchor(&self.bottomAnchor()),
        ]);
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
