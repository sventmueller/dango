//! What a workspace's welcome page offers to continue: the agent sessions of its folder, newest first, read on the
//! disk lane; the files the user looked at in the window; and the work orders of its Leitstand that are not done.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use dispatch2::MainThreadBound;
use ide_factory::{OrderId, Station};
use ide_ui_agent::{Agent, Resume};
use ide_ui_common::style::space;
use objc2::rc::{Retained, Weak};
use objc2::runtime::Sel;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSColor, NSLineBreakMode, NSStackView, NSUserInterfaceLayoutOrientation, NSView};
use splat_i18n::t;

use super::super::WindowController;
use super::project::{heading, secondary};
use super::{find, mark, page};
use crate::util::{borderless_button, main_soon};

/// How many sessions and files the page lists at most.
const SHOWN: usize = 5;

/// A past session with the agent that ran it and when it was last active.
type Past = (Agent, Resume, SystemTime);

/// What the welcome page lists to continue, which its entries open by their number.
#[derive(Default)]
pub(in crate::window) struct State {
    sessions: RefCell<Vec<Past>>,
    files: RefCell<Vec<PathBuf>>,
    orders: RefCell<Vec<(OrderId, String, Station)>>,
    /// Counts the reads of the sessions, so that an answer a later read overtook does nothing.
    reads: Cell<u64>,
}

fn state(controller: &WindowController) -> &State {
    &controller.ivars().welcome
}

/// The section, filled with what is known now; the sessions follow once read.
pub(super) fn section(controller: &WindowController) -> Retained<NSStackView> {
    let section = NSStackView::new(controller.mtm());
    section.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    section.setAlignment(objc2_app_kit::NSLayoutAttribute::Leading);
    section.setSpacing(space::S);
    mark(&section, "welcome.resume");
    collect(controller);
    show(controller, &section);
    read_sessions(controller);
    section
}

/// Reads the files and orders again and the sessions on the disk lane.
pub(super) fn refresh(controller: &WindowController, page: &NSView) {
    collect(controller);
    show_in(controller, page);
    read_sessions(controller);
}

/// The orders of the window's folder changed: the section lists them anew, if that changes what it lists.
pub(super) fn orders_changed(controller: &WindowController, page: &NSView) {
    let orders = orders(controller);
    if *state(controller).orders.borrow() == orders {
        return;
    }
    *state(controller).orders.borrow_mut() = orders;
    show_in(controller, page);
}

fn collect(controller: &WindowController) {
    *state(controller).files.borrow_mut() = crate::navigation::recent_files(controller, SHOWN);
    *state(controller).orders.borrow_mut() = orders(controller);
}

/// The orders of the window's folder that are not done, by station.
fn orders(controller: &WindowController) -> Vec<(OrderId, String, Station)> {
    let Some(panel) = controller
        .folder()
        .project_root()
        .and_then(|root| crate::leitstand::factory(controller.context(), &root).panel())
    else {
        return Vec::new();
    };
    panel
        .groups()
        .iter()
        .filter(|(station, _)| *station != Station::Done)
        .flat_map(|(_, rows)| rows.iter())
        .map(|row| (row.id().clone(), row.title().to_string(), row.station()))
        .collect()
}

/// Reads the sessions of the window's folder on the read lane; the answer finds the window by a weak reference.
fn read_sessions(controller: &WindowController) {
    let Some(root) = controller
        .folder()
        .project_root()
        .or_else(|| controller.folder().project())
    else {
        return;
    };
    let read = state(controller).reads.get() + 1;
    state(controller).reads.set(read);
    let env = crate::environment::get().map(<[_]>::to_vec).unwrap_or_default();
    let window = MainThreadBound::new(Weak::from(controller), controller.mtm());
    let queued = ide_core::lane::READS.ask(
        move || past(&env, &root),
        move |past| {
            main_soon(move || {
                if let Some(controller) = MainThreadMarker::new().and_then(|mtm| window.get(mtm).load()) {
                    sessions_read(&controller, read, past.unwrap_or_default());
                }
            });
        },
    );
    if let Err(why) = queued {
        crate::diag::report("reading the sessions to continue", format!("{why:?}"));
    }
}

/// The sessions of `root` that can be continued, newest first, with their agents. Reads the disk.
fn past(env: &[(String, String)], root: &Path) -> Vec<Past> {
    ide_session::history::past_sessions(env, root, SHOWN)
        .into_iter()
        .filter_map(|(listed, when)| {
            let (agent, resume) = ide_ui_agent::past_session(root, &listed.session)?;
            Some((agent, resume, when))
        })
        .collect()
}

fn sessions_read(controller: &WindowController, read: u64, past: Vec<Past>) {
    if state(controller).reads.get() != read {
        return;
    }
    *state(controller).sessions.borrow_mut() = past;
    if let Some(page) = page(controller) {
        show_in(controller, &page);
    }
}

fn show_in(controller: &WindowController, page: &NSView) {
    if let Some(section) = find(page, "welcome.resume").and_then(|v| v.downcast::<NSStackView>().ok()) {
        show(controller, &section);
    }
}

/// Lists what there is to continue in `section`, group by group; an empty section hides.
fn show(controller: &WindowController, section: &NSStackView) {
    let mtm = controller.mtm();
    for view in section.arrangedSubviews().iter() {
        view.removeFromSuperview();
    }
    let state = state(controller);
    let sessions: Vec<(String, String)> = state
        .sessions
        .borrow()
        .iter()
        .map(|(agent, resume, when)| {
            let title = resume
                .title
                .as_deref()
                .and_then(|t| t.lines().next())
                .unwrap_or(t("Ohne Titel"));
            (
                title.to_string(),
                format!("{} · {}", agent.name(), ide_ui_agent::age(*when)),
            )
        })
        .collect();
    let root = controller.folder().project_root();
    let files: Vec<(String, String)> = state
        .files
        .borrow()
        .iter()
        .map(|path| file_entry(path, root.as_deref()))
        .collect();
    let orders: Vec<(String, String)> = state
        .orders
        .borrow()
        .iter()
        .map(|(_, title, station)| {
            (
                title.clone(),
                ide_ui_factory::model::words::station(*station).to_string(),
            )
        })
        .collect();
    let groups = [
        (t("Sitzungen"), "session", sessions, sel!(ideWelcomeResumeSession:)),
        (t("Dateien"), "file", files, sel!(ideWelcomeOpenFile:)),
        (t("Aufträge"), "order", orders, sel!(ideWelcomeOpenOrder:)),
    ];
    let heading = heading(mtm, t("Weitermachen"));
    section.addArrangedSubview(&heading);
    section.setCustomSpacing_afterView(space::M, &heading);
    let mut shown = false;
    for (title, kind, entries, action) in groups {
        if entries.is_empty() {
            continue;
        }
        shown = true;
        section.addArrangedSubview(&ide_ui_common::util::section_label(mtm, title));
        let mut last = None;
        for (index, (title, detail)) in entries.iter().enumerate() {
            let row = row(controller, (kind, index), title, detail, action);
            section.addArrangedSubview(&row);
            last = Some(row);
        }
        if let Some(last) = last {
            section.setCustomSpacing_afterView(space::SECTION, &last);
        }
    }
    section.setHidden(!shown);
}

/// A file's name, and its folder from the workspace's root.
fn file_entry(path: &Path, root: Option<&Path>) -> (String, String) {
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    let folder = path.parent().unwrap_or(path);
    let folder = match root.and_then(|root| folder.strip_prefix(root).ok()) {
        Some(inside) => inside.display().to_string(),
        None => crate::app::display_path(folder),
    };
    (name, folder)
}

/// An entry: its title, which opens it, and a detail in the secondary colour.
fn row(
    controller: &WindowController,
    (kind, index): (&str, usize),
    title: &str,
    detail: &str,
    action: Sel,
) -> Retained<NSStackView> {
    let mtm = controller.mtm();
    let button = borderless_button(mtm, title, Some(controller), action);
    button.setTag(isize::try_from(index).unwrap_or(-1));
    button.setContentTintColor(Some(&NSColor::linkColor()));
    button.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    button.setContentCompressionResistancePriority_forOrientation(
        objc2_app_kit::NSLayoutPriorityDefaultLow,
        objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
    );
    mark(&button, &format!("welcome.continue.{kind}.{index}"));
    let detail = secondary(mtm, detail);
    detail.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
    let row = NSStackView::new(mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    row.setAlignment(objc2_app_kit::NSLayoutAttribute::FirstBaseline);
    row.setSpacing(space::M);
    row.addArrangedSubview(&button);
    if !detail.stringValue().is_empty() {
        row.addArrangedSubview(&detail);
    }
    row
}

fn chosen<T: Clone>(list: &RefCell<Vec<T>>, index: isize) -> Option<T> {
    usize::try_from(index).ok().and_then(|i| list.borrow().get(i).cloned())
}

/// Continues the session at `index` in a tab of its own, or brings its open tab to the front.
pub(in crate::window) fn resume_session(controller: &WindowController, index: isize) {
    let Some((agent, resume, _)) = chosen(&state(controller).sessions, index) else {
        return;
    };
    controller.folder().when_ready(move |controller| {
        controller.tabs().at_end(|| {
            if let Some(tab) = ide_ui_agent::open_agent(controller, agent, Some(resume)) {
                tab.focus_composer();
            }
        });
    });
}

pub(in crate::window) fn open_file(controller: &WindowController, index: isize) {
    if let Some(path) = chosen(&state(controller).files, index) {
        controller.tabs().open_file(&path);
    }
}

/// Opens the tab of the order at `index`.
pub(in crate::window) fn open_order(controller: &WindowController, index: isize) {
    if let Some((id, _, _)) = chosen(&state(controller).orders, index) {
        controller.folder().when_ready(move |controller| {
            ide_ui_factory::open_order(controller.handle(), controller.context().factory_ui(), &id);
        });
    }
}

/// Opens a new order's draft; a folder the user does not trust has no Leitstand, so the trust is asked first (E22).
pub(in crate::window) fn new_order(controller: &WindowController) {
    controller.folder().when_ready(|controller| {
        if !controller.folder().is_trusted() {
            return controller.folder().ask_trust_again();
        }
        ide_ui_factory::new_order(controller.handle(), controller.context().factory_ui());
    });
}
