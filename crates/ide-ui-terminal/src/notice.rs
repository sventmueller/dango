//! The notice above a terminal view, which hides after a while unless another one took its place.

use std::cell::OnceCell;
use std::time::Duration;

use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::NSColor;

use crate::banner::Banner;
use crate::pace::Latest;
use crate::pane::Place;
use crate::view::TerminalView;
use ide_ui_common::util::main_after;

/// How long a notice shows above the terminal.
const TIME: Duration = Duration::from_secs(8);

#[derive(Default)]
pub(crate) struct Notice {
    /// Built the first time a notice shows.
    banner: OnceCell<Banner>,
    shown: Latest,
}

impl Notice {
    /// Shows `text` above `view` for a few seconds.
    pub(crate) fn show(&self, view: &TerminalView, text: &str) {
        let shown = self.shown.next();
        self.banner(view).show(text);
        let id = view.id();
        main_after(TIME, move || {
            if let Some(view) = crate::find(id) {
                let notice = &view.ivars().notice;
                if notice.shown.is(shown) {
                    notice.dismiss();
                }
            }
        });
    }

    pub(crate) fn dismiss(&self) {
        if let Some(banner) = self.banner.get() {
            banner.hide();
        }
    }

    fn banner(&self, view: &TerminalView) -> &Banner {
        if let Some(banner) = self.banner.get() {
            return banner;
        }
        let target: &AnyObject = view;
        let banner = Banner::new(
            view.mtm(),
            "exclamationmark.triangle",
            &NSColor::systemOrangeColor().colorWithAlphaComponent(0.16),
            target,
            None,
            sel!(termDismissNotice:),
        );
        view.ivars().pane.add(view, banner.view(), Place::AboveView);
        self.banner.get_or_init(|| banner)
    }
}
