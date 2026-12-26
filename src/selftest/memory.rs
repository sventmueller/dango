//! The `memory` scenario: the app's own physical footprint, with the WebContent processes of its browser tabs, with
//! several workspaces that each hold an AI tab, with every panel shown once, held below a ceiling (E197); then a
//! terminal, an editor and a browser tab in each workspace but the first, the browser tabs' web views let go as after
//! a long time out of view and one built again (E202), after all but one workspace closed, that everything they
//! held is released, and at last workspaces that come back behind the one that shows, as at a launch, which build
//! their panels only once they show.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use ide_core::system::physical_footprint;
use ide_ui_common::workspace_host::WorkspaceId;
use objc2::MainThreadMarker;
use objc2::rc::{Retained, Weak};
use objc2_app_kit::NSView;

use super::helpers::drawn_and_given_back as settled;
use super::helpers::on_screen as shown;
use super::{check, finish, give_up, give_up_saying, helpers};
use crate::window::{Panel, TabKind};

const NAME: &str = "memory";
const WORKSPACES: usize = 6;
const MIB: f64 = 1024.0 * 1024.0;
/// The most the footprint may reach with six workspaces and every panel shown: the measured 227 MiB with a fifth on
/// top, which leaves room for the machine and a busy Mac but not for a leak per workspace.
const CEILING_MIB: f64 = 275.0;
/// The readings the ceiling and `make perf` cover: each workspace and its AI tab, and every panel.
const MEASURED: usize = 2 * WORKSPACES + Panel::ALL.len();

/// The workspaces that come back behind the one that shows.
const HIDDEN: usize = 4;
/// The most heap one of them may hold before it shows.
const HIDDEN_CEILING_MIB: f64 = 12.0;

type Readings = Rc<RefCell<Vec<(String, f64)>>>;

/// What the workspaces about to close held, to be released with them.
type Held = Vec<(String, Weak<NSView>)>;

pub(super) fn run() {
    let folders: Vec<PathBuf> = (0..WORKSPACES)
        .map(|n| {
            let name = format!("memory-{n}");
            let root =
                helpers::make_project(&name, &[("main.rs", "fn main() {}\n")]).unwrap_or_else(|_| helpers::root(&name));
            crate::trust::trust(&root);
            root.canonicalize().unwrap_or(root)
        })
        .collect();
    add(Rc::new(folders), 0, Readings::default());
}

/// Opens the `n`th workspace, then an AI tab in it, reading the footprint after each.
fn add(folders: Rc<Vec<PathBuf>>, n: usize, readings: Readings) {
    let Some(folder) = folders.get(n).cloned() else {
        return panel(folders, 0, readings);
    };
    if let Some(mtm) = MainThreadMarker::new() {
        crate::app::open_project(&crate::window::app(), mtm, folder.clone());
    }
    let probe = folder.clone();
    helpers::wait_until(
        move || helpers::window_of(&probe).is_some_and(|w| shown(&w)),
        move |opened| {
            if !opened {
                return give_up(NAME, "the workspace opens");
            }
            settled(move || {
                read(&readings, format!("workspace {}", n + 1));
                let Some(tab) = helpers::window_of(&folder).and_then(|w| ide_ui_agent::probe::open_replay(&w)) else {
                    return give_up(NAME, "an AI tab opens");
                };
                ide_ui_agent::probe::tab(&tab).feed(&super::agent::long_session());
                settled(move || {
                    read(&readings, format!("AI tab {}", n + 1));
                    add(folders, n + 1, readings);
                });
            });
        },
    );
}

/// Shows the `n`th panel of the workspace that shows.
fn panel(folders: Rc<Vec<PathBuf>>, n: usize, readings: Readings) {
    let Some(panel) = Panel::ALL.get(n).copied() else {
        return tabs(folders, readings);
    };
    let Some(controller) = folders.last().and_then(|folder| helpers::window_of(folder)) else {
        return give_up(NAME, "the last workspace is open");
    };
    controller.sidebar().activate_panel(panel);
    settled(move || {
        read(&readings, format!("panel {panel:?}"));
        self::panel(folders, n + 1, readings);
    });
}

/// The workspaces about to close, by their windows.
fn closing(folders: &[PathBuf]) -> Vec<WorkspaceId> {
    folders[1..]
        .iter()
        .filter_map(|folder| helpers::window_of(folder))
        .map(|controller| controller.handle().id())
        .collect()
}

/// Opens a terminal, the project's file and a browser tab at a local page in each workspace but the first, then shows
/// the first, so the others' tabs are out of view.
fn tabs(folders: Rc<Vec<PathBuf>>, readings: Readings) {
    let port = match super::browser::serve_page() {
        Ok(port) => port,
        Err(error) => return give_up_saying(NAME, "the page server starts", error.to_string()),
    };
    let url = format!("http://127.0.0.1:{port}/memory");
    for folder in &folders[1..] {
        let Some(controller) = helpers::window_of(folder) else {
            return give_up(NAME, "every workspace is open");
        };
        crate::terminal::open_tab(&controller, None);
        controller.tabs().open_file(&folder.join("main.rs"));
        crate::browser::open_tab(&controller, Some(&url));
    }
    let Some(first) = helpers::window_of(&folders[0]) else {
        return give_up(NAME, "the first workspace is open");
    };
    crate::window::workspaces::show(&first);
    let workspaces = closing(&folders);
    let others = folders[1..].to_vec();
    helpers::wait_until(
        move || {
            shown(&first)
                && (others.iter()).all(|folder| helpers::window_of(folder).is_some_and(|w| w.workspace().is_away()))
                && !ide_ui_browser::probe::web_content_pids(crate::window::app().browser()).is_empty()
        },
        move |loaded| {
            settled(move || {
                read(&readings, "terminal, editor and browser tabs".into());
                let pids = ide_ui_browser::probe::web_content_pids(crate::window::app().browser());
                check(
                    "the browser tabs of the hidden workspaces run their pages",
                    loaded,
                    format!("WebContent processes {pids:?}"),
                );
                discard(folders, workspaces, (url, pids), readings);
            });
        },
    );
}

/// Lets the web views of the hidden workspaces' browser tabs go, as a long time out of view does, and with them the
/// WebContent processes `pids`, then builds one again.
fn discard(
    folders: Rc<Vec<PathBuf>>,
    workspaces: Vec<WorkspaceId>,
    (url, pids): (String, Vec<i32>),
    readings: Readings,
) {
    let all = workspaces.clone();
    let ended = pids.clone();
    let discarded = move || {
        all.iter()
            .for_each(|id| ide_ui_browser::probe::discard_now(crate::window::app().browser(), *id));
        let tabs: Vec<bool> = all
            .iter()
            .flat_map(|id| ide_ui_browser::probe::discarded(crate::window::app().browser(), *id))
            .collect();
        let running = (ended.iter()).any(|pid| u32::try_from(*pid).is_ok_and(ide_core::system::exists));
        !tabs.is_empty() && tabs.iter().all(|d| *d) && !running
    };
    helpers::wait_until(discarded, move |discarded| {
        settled(move || {
            read(&readings, "browser tabs discarded".into());
            let running: Vec<&i32> = (pids.iter())
                .filter(|pid| u32::try_from(**pid).is_ok_and(ide_core::system::exists))
                .collect();
            check(
                "a browser tab out of view lets its web view and WebContent process go",
                discarded,
                format!("WebContent processes of {pids:?} still running {running:?}"),
            );
            let Some(first) = workspaces.first().copied() else {
                return give_up(NAME, "a workspace closes");
            };
            ide_ui_browser::probe::restore(crate::window::app().browser(), first);
            let page = url.clone();
            helpers::wait_until(
                move || {
                    ide_ui_browser::probe::discarded(crate::window::app().browser(), first)
                        .iter()
                        .all(|d| !*d)
                        && (ide_ui_browser::probe::inspect(crate::window::app().browser(), first).iter())
                            .any(|seen| seen.url.as_deref() == Some(&page))
                        && !ide_ui_browser::probe::web_content_pids(crate::window::app().browser()).is_empty()
                },
                move |restored| {
                    check(
                        "a discarded browser tab builds its page again at its address",
                        restored,
                        format!(
                            "{:?}",
                            ide_ui_browser::probe::inspect(crate::window::app().browser(), first)
                                .first()
                                .map(|seen| seen.url.clone())
                        ),
                    );
                    close(&folders, readings);
                },
            );
        });
    });
}

/// What the pages of every panel of `folders`' workspaces hold.
fn panel_views(folders: &[PathBuf]) -> Held {
    folders
        .iter()
        .filter_map(|folder| helpers::window_of(folder))
        .flat_map(|controller| Panel::ALL.map(|panel| (panel, crate::probe::panel_page(&controller, panel))))
        .filter_map(|(panel, page)| Some((panel, page?)))
        .flat_map(|(panel, page)| page.subviews().to_vec().into_iter().map(move |view| (panel, view)))
        .map(|(panel, view)| (format!("panel {panel:?}"), Weak::from(&*view)))
        .collect()
}

/// The views of the AI, terminal, browser and editor tabs of `folders`' workspaces.
fn tab_views(folders: &[PathBuf]) -> Held {
    folders
        .iter()
        .filter_map(|folder| helpers::window_of(folder))
        .flat_map(|controller| crate::probe::tab_views(&controller))
        .filter(|(kind, _)| {
            matches!(
                kind,
                TabKind::Agent | TabKind::Terminal | TabKind::Browser | TabKind::Editor
            )
        })
        .map(|(kind, view)| (format!("{kind:?} tab"), Weak::from(&*view)))
        .collect()
}

/// Closes every workspace but the first.
fn close(folders: &[PathBuf], readings: Readings) {
    let panels = panel_views(&folders[1..]);
    let tabs = tab_views(&folders[1..]);
    for folder in &folders[1..] {
        if let Some(controller) = helpers::window_of(folder) {
            controller.workspace().remove();
        }
    }
    let gone: Vec<PathBuf> = folders[1..].to_vec();
    helpers::wait_until(
        move || gone.iter().all(|folder| helpers::window_of(folder).is_none()),
        move |closed| {
            settled(move || {
                read(&readings, "one workspace left".into());
                released("a closed workspace's panels go with it", panels, 1, move || {
                    released(
                        "a closed workspace's tabs go with it",
                        tabs,
                        4 * (WORKSPACES - 1),
                        move || hidden(readings, closed),
                    );
                });
            });
        },
    );
}

/// The panels of `controller` that have their views, not the placeholder a page starts with.
fn built(controller: &crate::window::WindowController) -> Vec<Panel> {
    let waiting = crate::probe::waiting_panels(controller);
    let shows = |panel| crate::probe::panel_page(controller, panel).is_some_and(|page| !page.subviews().is_empty());
    let there = Panel::ALL.into_iter();
    there
        .filter(|panel| !waiting.contains(panel) && shows(*panel))
        .collect()
}

/// The bytes the app's heap holds, which freed pages waiting for their next use do not blur as they do the footprint.
fn heap() -> f64 {
    // SAFETY: It only reads the allocator's counters.
    unsafe { libc::mstats() }.bytes_used as f64 / MIB
}

/// Puts `HIDDEN` workspaces behind the one left, as a launch does, and reads what they take.
fn hidden(readings: Readings, closed: bool) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let cx = crate::window::app();
    let first = helpers::root("memory-0");
    let Some(front) = helpers::window_of(&first.canonicalize().unwrap_or(first)) else {
        return give_up(NAME, "the first workspace is still open");
    };
    let folders: Vec<PathBuf> = (0..HIDDEN)
        .map(|n| {
            let name = format!("memory-hidden-{n}");
            let root =
                helpers::make_project(&name, &[("main.rs", "fn main() {}\n")]).unwrap_or_else(|_| helpers::root(&name));
            let _ = super::workspaces_welcome::git(&root, &["init", "--quiet", "--initial-branch=main"]);
            crate::trust::trust(&root);
            root.canonicalize().unwrap_or(root)
        })
        .collect();
    let before = heap();
    for (n, folder) in folders.iter().enumerate() {
        let controller = crate::window::WindowController::open_hidden(&cx, mtm, Some(folder.clone()));
        crate::window::workspaces::rejoin(&front, None, &controller, None, n + 1);
    }
    let windows: Vec<_> = folders.iter().filter_map(|folder| helpers::window_of(folder)).collect();
    let Some(first) = windows.first().cloned() else {
        return give_up(NAME, "the hidden workspaces are open");
    };
    helpers::wait_until(
        move || (windows.iter()).all(|window| ide_ui_git::summary(window.context().git(), &**window).is_some()),
        move |loaded| {
            settled(move || {
                read(&readings, format!("{HIDDEN} hidden workspaces"));
                let each = (heap() - before) / HIDDEN as f64;
                let there = built(&first);
                check(
                    "a workspace behind the one that shows reads git and leaves its panels unbuilt",
                    loaded
                        && [Panel::Git, Panel::Agents, Panel::Tests, Panel::Debug]
                            .iter()
                            .all(|panel| !there.contains(panel)),
                    format!("git read {loaded}, built {there:?}"),
                );
                check(
                    "a workspace behind the one that shows holds little until it shows",
                    each <= HIDDEN_CEILING_MIB,
                    format!("{each:.2} MiB of heap each, ceiling {HIDDEN_CEILING_MIB} MiB"),
                );
                show_hidden(front, first, readings, closed);
            });
        },
    );
}

type Window = Retained<crate::window::WindowController>;

/// Shows `hidden`, which builds its panels, then `front` again, and has `hidden` let go of them as under memory
/// pressure and build them again.
fn show_hidden(front: Window, hidden: Window, readings: Readings, closed: bool) {
    let before = heap();
    crate::window::workspaces::show(&hidden);
    let all = |window: Window| move || built(&window).len() == Panel::ALL.len();
    helpers::wait_until(all(hidden.clone()), move |shown| {
        settled(move || {
            read(&readings, "one of them shown".into());
            let panels = heap() - before;
            check(
                "it builds its panels once it shows",
                shown,
                format!("{panels:.2} MiB of heap"),
            );
            crate::window::workspaces::show(&front);
            let before = heap();
            crate::memory::relieve(&crate::window::app(), std::time::Duration::ZERO);
            let left = built(&hidden);
            settled(move || {
                check(
                    "under memory pressure it lets go of the panels it can build again",
                    !left.contains(&Panel::Git) && !left.contains(&Panel::Containers) && left.contains(&Panel::Debug),
                    format!("{:.2} MiB of heap freed, left {left:?}", before - heap()),
                );
                crate::window::workspaces::show(&hidden);
                helpers::wait_until(all(hidden), move |shown| {
                    check("and builds them again as it shows", shown, "");
                    report(&readings.borrow(), closed);
                    finish(NAME);
                });
            });
        });
    });
}

/// Checks that each of `views`, at least `least` of them, was released, catching a retain cycle such as a block that
/// holds its view strongly, then runs `then`; a view still held by work the closing queued gets until the wait ends.
fn released(what: &'static str, views: Held, least: usize, then: impl FnOnce() + 'static) {
    let views = Rc::new(views);
    let probe = Rc::clone(&views);
    helpers::wait_until(
        move || probe.iter().all(|(_, view)| view.load().is_none()),
        move |_| {
            let kept: Vec<&str> = (views.iter())
                .filter(|(_, view)| view.load().is_some())
                .map(|(name, _)| name.as_str())
                .collect();
            check(
                what,
                views.len() >= least && kept.is_empty(),
                format!("{} views, still there: {kept:?}", views.len()),
            );
            then();
        },
    );
}

fn report(readings: &[(String, f64)], closed: bool) {
    let measured = &readings[..MEASURED.min(readings.len())];
    let peak = measured.iter().map(|(_, mib)| *mib).fold(0.0, f64::max);
    let told: Vec<String> = readings.iter().map(|(what, mib)| format!("{what} {mib:.0}")).collect();
    check(
        "the app's footprint is read at every step",
        closed && readings.len() == MEASURED + 5 && readings.iter().all(|(_, mib)| *mib > 0.0),
        format!("MiB: {}", told.join(", ")),
    );
    check(
        "six workspaces with an AI tab each stay below the memory ceiling",
        peak > 0.0 && peak <= CEILING_MIB,
        format!("peak {peak:.0} MiB, ceiling {CEILING_MIB:.0} MiB"),
    );
    if super::snappy::timed_run() {
        ide_core::perf::value("memory: six workspaces with an AI tab each", "MB", true, peak);
    }
}

/// The footprint of the app and of the WebContent processes of its browser tabs.
fn read(readings: &Readings, what: String) {
    let pages: u64 = ide_ui_browser::probe::web_content_pids(crate::window::app().browser())
        .into_iter()
        .filter_map(|pid| u32::try_from(pid).ok().and_then(physical_footprint))
        .sum();
    let bytes = physical_footprint(std::process::id()).unwrap_or_default() + pages;
    readings.borrow_mut().push((what, bytes as f64 / MIB));
}
