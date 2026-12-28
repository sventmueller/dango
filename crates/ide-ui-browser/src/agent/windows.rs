//! What a page wants of its user: another window, an answer to a question, files.

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, Message};
use objc2_foundation::{NSArray, NSString, NSURL};
use objc2_web_kit::{WKFrameInfo, WKOpenPanelParameters, WKWebView, WKWebViewConfiguration};

use super::Fault;
use super::site::{self, Place};
use super::view::AgentView;
use super::{TABS, shield};
use ide_ui_common::back::Back;
use ide_ui_common::util::{main_soon, ns};
use ide_ui_common::workspace_host::Tabs;

/// The site a frame belongs to, as [`site::place`] writes it.
fn origin_of(frame: &WKFrameInfo) -> Option<String> {
    // SAFETY: The frame is valid while WebKit asks for it.
    let (scheme, host, port) = unsafe {
        let origin = frame.securityOrigin();
        (origin.protocol().to_string(), origin.host().to_string(), origin.port())
    };
    origin(&scheme, &host, port)
}

fn origin(scheme: &str, host: &str, port: isize) -> Option<String> {
    let bare = host.contains(':') && !host.starts_with('[');
    let host = if bare { format!("[{host}]") } else { host.to_string() };
    let port = if port > 0 { format!(":{port}") } else { String::new() };
    match site::place(&format!("{scheme}://{host}{port}/")) {
        Place::Site(origin) => Some(origin),
        Place::Blank | Place::Refused => None,
    }
}

impl AgentView {
    /// The view of a tab for the window a page opens, which keeps its opener as WebKit made `config` for it.
    pub(super) fn window_wanted(&self, config: &WKWebViewConfiguration) -> Option<Retained<WKWebView>> {
        let agents = self.agents();
        if agents.all_of(self.who()).len() >= TABS {
            self.note("window", "a page tried to open one more tab than you may have");
            return None;
        }
        let rules = self.ivars().shield.rules.borrow().clone();
        let is_away = self.who().machine.is_some();
        if is_away && rules.is_none() {
            self.note(
                "window",
                "a page tried to open a tab that could reach the servers on the user's Mac",
            );
            return None;
        }
        let allow = self.ivars().allow.borrow().clone();
        let mtm = MainThreadMarker::from(self);
        let view = AgentView::open(agents, mtm, (self.who(), &allow), Some(config))?;
        if let Some(rules) = rules {
            shield::put_up(&view, &rules);
            view.ivars().shield.is_up.set(true);
            view.ivars()
                .shield
                .ports
                .replace(self.ivars().shield.ports.borrow().clone());
            view.ivars()
                .shield
                .open_ports
                .replace(self.ivars().shield.open_ports.borrow().clone());
        }
        view.make_room();
        self.opens(view.id());
        Some(view.web().retain())
    }

    /// The page closed its own window. WebKit still works on the call that says so.
    pub(super) fn closes_itself(&self) {
        let (back, id) = (Back::new(self.agents(), MainThreadMarker::from(self)), self.id());
        main_soon(move || {
            back.with(|agents| {
                if let Some(view) = agents.with_id(id) {
                    view.close();
                }
            });
        });
    }

    pub(super) fn close(&self) {
        if let Some(tab) = self.tab() {
            self.workspace().close_tab(tab);
        }
    }

    /// How a tab a page opened is told of.
    pub(super) fn introduced(&self) -> String {
        let number = self.number();
        let trouble = self.ivars().trouble.borrow();
        let told = match (&*trouble, self.page().url) {
            (Some(why), _) => format!("tab {number} was opened, but {why}"),
            (None, url) => format!("tab {number} was opened with {url}; use it after browser_tabs with action select"),
        };
        let running = self.is_saving().then(|| "download: still running".to_string());
        let aside = self.ivars().aside.take().into_iter().chain(running);
        std::iter::once(told).chain(aside).collect::<Vec<_>>().join("; ")
    }

    /// Notes that a page asked `message`, which nobody sees; what it gets where the agent wants it accepted.
    pub(super) fn panel_wanted(&self, kind: &str, message: &NSString) -> Option<Option<String>> {
        let dialog = self.ivars().dialog.borrow().clone();
        let answer = if dialog.accept { "OK" } else { "Cancel" };
        self.note(kind, &format!("{message} (answered with {answer})"));
        dialog.accept.then_some(dialog.text)
    }

    /// The files of the call under way, for a page of the very site the user allowed them for.
    pub(super) fn files_wanted(
        &self,
        parameters: &WKOpenPanelParameters,
        frame: &WKFrameInfo,
    ) -> Option<Retained<NSArray<NSURL>>> {
        let Some(files) = self.take_offered() else {
            self.note(
                "files",
                "the page asked for files and got none; use browser_upload with this element",
            );
            return None;
        };
        // SAFETY: A plain property of the parameters WebKit passes for this request.
        let takes_many = unsafe { parameters.allowsMultipleSelection() };
        let why = if origin_of(frame).as_deref() != Some(&*files.origin) {
            "the part of the page that asked for the files belongs to another site, so it got none"
        } else if files.paths.len() > 1 && !takes_many {
            "this element takes one file only, so it got none"
        } else {
            let urls = files
                .paths
                .iter()
                .map(|path| NSURL::fileURLWithPath(&ns(&path.to_string_lossy())));
            return Some(NSArray::from_retained_slice(&urls.collect::<Vec<_>>()));
        };
        self.fails(Fault::Page(why.to_string()));
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_is_of_the_site_its_address_would_be() {
        assert_eq!(
            origin("https", "Example.org", 0).as_deref(),
            Some("https://example.org")
        );
        assert_eq!(
            origin("http", "localhost", 3000).as_deref(),
            Some("http://localhost:3000")
        );
        assert_eq!(origin("http", "::1", 80).as_deref(), Some("http://[::1]"));
        assert_eq!(origin("", "", 0), None);
        assert_eq!(origin("file", "", 0), None);
    }
}
