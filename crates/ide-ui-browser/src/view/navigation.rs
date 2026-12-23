//! What a page may navigate to: web addresses are decided at once, files once the disk told on a lane where they lie,
//! so a volume that hangs holds up its page and not the window.

use std::path::Path;
use std::ptr::NonNull;

use block2::{DynBlock, RcBlock};
use ide_core::lane::READS;
use ide_ui_common::disk::asked_here;
use ide_ui_common::util::guarded;
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, Message};
use objc2_web_kit::{WKNavigationAction, WKNavigationActionPolicy, WKWebpagePreferences};

use super::BrowserView;
use crate::failure::Failure;
use crate::web;
use ide_browser::address::{self, Address};

type Answer = dyn Fn(WKNavigationActionPolicy, NonNull<WKWebpagePreferences>);
pub(super) type Handler = DynBlock<Answer>;

/// A navigation WebKit waits to hear about. WebKit raises an exception when it never does, so one dropped undecided is
/// cancelled.
pub(super) struct Undecided {
    view: Weak<BrowserView>,
    action: Retained<WKNavigationAction>,
    preferences: Retained<WKWebpagePreferences>,
    handler: Option<RcBlock<Answer>>,
}

impl Undecided {
    pub(super) fn new(
        view: &BrowserView,
        action: &WKNavigationAction,
        preferences: &WKWebpagePreferences,
        handler: &Handler,
    ) -> Self {
        Self {
            view: Weak::from(view),
            action: action.retain(),
            preferences: preferences.retain(),
            handler: Some(handler.copy()),
        }
    }

    fn decide(mut self, decision: &web::Decision) {
        let policy = guarded(WKNavigationActionPolicy::Cancel, || {
            let Some(view) = self.view.load() else {
                return WKNavigationActionPolicy::Cancel;
            };
            let around = view.around();
            match decision {
                web::Decision::NewTab(url) => around.open_tab_beside(&view, url),
                web::Decision::LoadFile(path) => around.go_later(&view, Address::File(path.clone())),
                _ if around.limits().scripts_need_trust => {
                    web::limit_scripts(&self.action, &self.preferences, view.is_trusted());
                }
                _ => {}
            }
            web::action_policy(decision)
        });
        self.answer(policy);
    }

    fn answer(&mut self, policy: WKNavigationActionPolicy) {
        if let Some(handler) = self.handler.take() {
            handler.call((policy, NonNull::from(&*self.preferences)));
        }
    }
}

impl Drop for Undecided {
    fn drop(&mut self) {
        self.answer(WKNavigationActionPolicy::Cancel);
    }
}

impl BrowserView {
    pub(super) fn decide_navigation(&self, undecided: Undecided) {
        let target = web::Target::of(&undecided.action);
        if !target.leads_to_file() {
            return undecided.decide(&target.decide(None, None));
        }
        let (root, limits) = (self.project_root(), self.around().limits());
        let page = self
            .page_state()
            .and_then(|page| page.url)
            .and_then(|url| address::file_path(&url));
        asked_here(
            MainThreadMarker::from(self),
            &READS,
            "looking where a page leads",
            move || {
                let granted = (root.as_deref()).and_then(|root| web::granted(page.as_deref(), root, &limits));
                target.decide(root.as_deref(), granted.as_deref())
            },
            move |decision| undecided.decide(&decision),
        );
    }

    /// Loads the file at `path`, or says that it lies outside the workspace, unless the tab was sent elsewhere before
    /// the disk told.
    pub(super) fn go_to_file(&self, path: &Path) {
        let Some(root) = self.project_root() else {
            return self.show_failure(Failure::OutsideProject, self.asked_url());
        };
        let (view, limits) = (Weak::from(self), self.around().limits());
        let (file, wanted) = (path.to_path_buf(), Address::File(path.to_path_buf()));
        asked_here(
            MainThreadMarker::from(self),
            &READS,
            "looking where a page's file lies",
            move || web::read_access(&file, &root, &limits),
            move |folder| {
                let Some(view) = view.load() else { return };
                if view.ivars().asked.borrow().as_ref() != Some(&wanted) {
                    return;
                }
                match (folder, &wanted) {
                    (Some(folder), Address::File(path)) => web::load_file(&view.web(), path, &folder),
                    _ => view.show_failure(Failure::OutsideProject, view.asked_url()),
                }
                view.refresh();
            },
        );
    }
}
