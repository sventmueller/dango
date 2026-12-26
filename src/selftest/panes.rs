//! The `panes` scenario (E145): splitting takes the window's tabs into panes, right and below, nested, each with a bar of
//! its own in place of the window's; a file opens in a native tab of its own while the window is not split and in the
//! active pane once it is; tabs move between panes and to a pane's edge; a pane fills the window and closes; the
//! commands of a pane's bar and of the menu and the tree's Option click and pane menu act on panes; a Markdown
//! document's format bar sits in its own pane; a terminal and an AI thread keep running behind another document; the
//! panes come back when the folder opens again; and the last pane but one closing gives the documents native tabs
//! again.

use std::path::{Path, PathBuf};
use std::time::Duration;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSAlertThirdButtonReturn;
use objc2_foundation::{NSRange, NSRect};
use splat_i18n::{t, tf};

use super::helpers::tab_of_file as tab_of;
use super::helpers::window_drawn as drawn;
use super::{check, finish, give_up_saying, helpers, snapshot};
use crate::window::panes::Side;
use crate::window::{TabId, WindowController};

const SCENARIO: &str = "panes";
const PROJECT: &str = "panes-project";
const FILES: [&str; 5] = ["a.rs", "b.rs", "c.rs", "d.rs", "e.rs"];
const NOTES: &str = "notes.md";
/// How long a terminal and an AI thread behind another document must keep running.
const BEHIND: Duration = Duration::from_millis(1500);
const SESSION: &str = "51e1f7e5-0000-4000-8000-0000000000cc";

fn window_of(root: &Path) -> Option<Retained<WindowController>> {
    let controller = helpers::window_of(root);
    if controller.is_none() {
        give_up_saying(SCENARIO, "the folder gets its window", root.display().to_string());
    }
    controller
}

fn select(controller: &WindowController, id: Option<TabId>) {
    if let Some(id) = id {
        controller.tabs().select(id);
    }
}

fn lay_out(controller: &WindowController) {
    if let Some(content) = controller.window().and_then(|window| window.contentView()) {
        content.layoutSubtreeIfNeeded();
    }
}

pub(super) fn run() {
    let texts: Vec<String> = FILES
        .iter()
        .map(|name| format!("// {name}\nfn main() {{}}\n"))
        .collect();
    let mut files: Vec<(&str, &str)> = FILES.iter().copied().zip(texts.iter().map(String::as_str)).collect();
    files.push((NOTES, "# Notes\n\nA line.\n"));
    helpers::open_project(SCENARIO, PROJECT, &files, |_| opened(helpers::root(PROJECT)));
}

/// Splitting right takes the window's tabs into the first pane, hides the window's tab bar and gives every pane a
/// bar of its own; the empty new pane is the active one, which the next file fills.
fn opened(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return helpers::gone();
    };
    let welcome = controller.tabs().selected();
    controller.tabs().open_file(&root.join("a.rs"));
    if let Some(welcome) = welcome {
        controller.tabs().close(welcome);
    }
    controller.tabs().open_file(&root.join("b.rs"));
    check(
        "a file opens in a native tab of its own while the window is not split",
        crate::probe::window_tabs(&controller) == [vec!["a.rs".to_string()], vec!["b.rs".to_string()]]
            && crate::probe::tab_bar_visible(&controller),
        format!("{:?}", crate::probe::window_tabs(&controller)),
    );
    select(&controller, tab_of(&controller, &root, "a.rs"));
    crate::probe::split_pane(&controller, Side::Right);
    lay_out(&controller);
    let empty = crate::probe::pane_shape(&controller);
    check(
        "splitting takes the window's tabs into the first pane, hides the window's tab bar and shows every pane's bar",
        empty == "H([a.rs*, b.rs] []!)"
            && controller.tabs().windows().len() == 1
            && !crate::probe::tab_bar_visible(&controller)
            && crate::probe::pane_bars(&controller).iter().all(|(bar, _)| *bar),
        format!(
            "{empty} {:?}, bar {}",
            crate::probe::pane_bars(&controller),
            crate::probe::tab_bar_visible(&controller)
        ),
    );
    controller.tabs().open_file(&root.join("c.rs"));
    controller.tabs().open_file(&root.join("d.rs"));
    lay_out(&controller);
    check(
        "a file opened in a split window lands in the active pane, also the empty one",
        crate::probe::pane_shape(&controller) == "H([a.rs*, b.rs] [c.rs, d.rs*]!)"
            && controller.tabs().windows().len() == 1,
        crate::probe::pane_shape(&controller),
    );
    drawn(&root.clone(), move || format_bar(root));
}

/// Whether two heights in window coordinates are the same.
fn level(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.5
}

/// A Markdown document opened in a split window has its format bar in its own pane, below that pane's bar and as wide
/// as the pane, every pane's bar stays where it was, and the format bar stays as another pane takes the focus; the
/// document goes again with its preview.
fn format_bar(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return helpers::gone();
    };
    let (before, _) = crate::probe::pane_frames(&controller);
    controller.tabs().open_file(&root.join(NOTES));
    let probe = root.clone();
    helpers::wait_until(
        move || helpers::window_of(&probe).is_some_and(|controller| crate::probe::pane_frames(&controller).1.is_some()),
        move |_| format_bar_placed(root, &before),
    );
}

/// Checks where the format bar of the Markdown document that opened sits, `before` holding each pane's frame and its
/// bar's from before it did, and closes the document again.
fn format_bar_placed(root: PathBuf, before: &[(usize, NSRect, NSRect)]) {
    let Some(controller) = window_of(&root) else {
        return helpers::gone();
    };
    lay_out(&controller);
    let notes = tab_of(&controller, &root, NOTES);
    let pane = notes.and_then(|id| crate::probe::pane_of(&controller, id));
    let (panes, bar) = crate::probe::pane_frames(&controller);
    let own = panes.iter().find(|(number, _, _)| Some(*number) == pane);
    let placed = own.zip(bar).is_some_and(|((_, frame, tabs), bar)| {
        level(bar.origin.x, frame.origin.x)
            && level(bar.size.width, frame.size.width)
            && level(bar.origin.y + bar.size.height, tabs.origin.y)
    });
    let kept = !before.is_empty()
        && before.iter().all(|(number, _, tabs)| {
            panes
                .iter()
                .find(|(other, _, _)| other == number)
                .is_some_and(|(_, _, now)| level(now.origin.y, tabs.origin.y))
        });
    check(
        "a Markdown document in a split window has its format bar below its own pane's bar, as wide as that pane, and \
         no pane's bar moves",
        placed && kept,
        format!("pane {pane:?}, bar {bar:?}, panes {panes:?}, before {before:?}"),
    );
    if let Some(window) = controller.window() {
        snapshot(&window, "panes-format-bar");
    }
    select(&controller, tab_of(&controller, &root, "a.rs"));
    lay_out(&controller);
    let (_, still) = crate::probe::pane_frames(&controller);
    let kept_bar = bar.zip(still).is_some_and(|(was, now)| {
        level(now.origin.x, was.origin.x)
            && level(now.origin.y, was.origin.y)
            && level(now.size.height, was.size.height)
    });
    check(
        "the format bar stays over its document as another pane takes the focus, so the document does not move",
        kept_bar && tab_of(&controller, &root, "a.rs").and_then(|id| crate::probe::pane_of(&controller, id)) != pane,
        format!("{bar:?} then {still:?}"),
    );
    if let Some(notes) = notes {
        controller.tabs().close(notes);
    }
    select(&controller, tab_of(&controller, &root, "d.rs"));
    lay_out(&controller);
    check(
        "the Markdown document closes with its preview and leaves the panes as they were",
        crate::probe::pane_shape(&controller) == "H([a.rs*, b.rs] [c.rs, d.rs*]!)",
        crate::probe::pane_shape(&controller),
    );
    drawn(&root.clone(), move || below(root));
}

/// Splitting a pane of two below moves its document in front into the new pane; a file open elsewhere comes to the
/// front where it is; the Option-Shift menu names every pane.
fn below(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return helpers::gone();
    };
    if let Some(window) = controller.window() {
        snapshot(&window, "panes-bars");
    }
    crate::probe::split_pane(&controller, Side::Below);
    lay_out(&controller);
    check(
        "splitting below moves the document in front into a new pane under it, nested in the split",
        crate::probe::pane_shape(&controller) == "H([a.rs*, b.rs] V([c.rs] [d.rs]!))",
        crate::probe::pane_shape(&controller),
    );
    let b = tab_of(&controller, &root, "b.rs");
    controller.tabs().open_file(&root.join("b.rs"));
    check(
        "a file already open comes to the front of its pane",
        b.is_some()
            && controller.tabs().selected() == b
            && crate::probe::pane_shape(&controller) == "H([a.rs, b.rs*]! V([c.rs] [d.rs]))",
        format!(
            "{:?} in {}",
            controller.tabs().selected(),
            crate::probe::pane_shape(&controller)
        ),
    );
    select(&controller, tab_of(&controller, &root, "d.rs"));
    let menu = crate::probe::file_pane_menu(&controller);
    let first = tf("Im Bereich {}: {}", &["1", "b.rs"]);
    check(
        "Option-Shift on a file offers each pane by its document, beside and below",
        menu.len() == 5 && menu.first() == Some(&first),
        format!("{menu:?}"),
    );
    drawn(&root.clone(), move || dragging(root));
}

/// A tab dropped into another pane moves there and the pane it leaves goes; dropped at a pane's right edge it gets a
/// pane of its own there.
fn dragging(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return helpers::gone();
    };
    if let Some(window) = controller.window() {
        snapshot(&window, "panes-split");
    }
    let (a, c, d) = (
        tab_of(&controller, &root, "a.rs"),
        tab_of(&controller, &root, "c.rs"),
        tab_of(&controller, &root, "d.rs"),
    );
    let (Some(a), Some(c), Some(d)) = (a, c, d) else {
        return check("the documents are open", false, crate::probe::pane_shape(&controller));
    };
    if let Some(into) = crate::probe::pane_of(&controller, a) {
        crate::probe::drop_tab_on_pane(&controller, c, into, 0.5, 0.5);
    }
    lay_out(&controller);
    let moved = crate::probe::pane_shape(&controller);
    if let Some(edge) = crate::probe::pane_of(&controller, d) {
        crate::probe::drop_tab_on_pane(&controller, c, edge, 0.92, 0.5);
    }
    lay_out(&controller);
    check(
        "a tab dropped into another pane moves there, the pane it leaves goes; at a pane's right edge it gets its own",
        moved == "H([a.rs, b.rs, c.rs*]! [d.rs])"
            && crate::probe::pane_shape(&controller) == "H([a.rs, b.rs*] [d.rs] [c.rs]!)",
        format!("{moved} then {}", crate::probe::pane_shape(&controller)),
    );
    crate::probe::zoom_pane(&controller);
    lay_out(&controller);
    let zoomed = crate::probe::pane_bars(&controller);
    crate::probe::zoom_pane(&controller);
    lay_out(&controller);
    check(
        "a pane fills the tab alone and gives the others their place back",
        zoomed.iter().map(|(_, shown)| *shown).collect::<Vec<_>>() == [false, false, true]
            && crate::probe::pane_bars(&controller).iter().all(|(_, shown)| *shown),
        format!("{zoomed:?} then {:?}", crate::probe::pane_bars(&controller)),
    );
    crate::probe::close_pane(&controller);
    let closed = crate::probe::pane_shape(&controller);
    if let Some(c) = tab_of(&controller, &root, "c.rs") {
        controller.tabs().close(c);
    }
    check(
        "closing a pane gives its room and its documents to the one before, which keeps its document in front",
        closed == "H([a.rs, b.rs*] [d.rs*, c.rs]!)",
        closed,
    );
    commands(root, a);
}

/// The commands of a pane's bar and of the menu: what the menu offers, a double click on a tab, the next document
/// of a pane, a document split off into a pane of its own, and an empty pane closed by its number.
fn commands(root: PathBuf, a: TabId) {
    let Some(controller) = window_of(&root) else {
        return helpers::gone();
    };
    let (Some(b), Some(d)) = (tab_of(&controller, &root, "b.rs"), tab_of(&controller, &root, "d.rs")) else {
        return check("the documents are open", false, crate::probe::pane_shape(&controller));
    };
    let state = crate::probe::pane_menu_state(&controller);
    let holds = (
        crate::probe::pane_has_more(&controller, a),
        crate::probe::pane_has_more(&controller, d),
    );
    check(
        "the menu sees two panes, the active one with one document and not filling the tab; only the first holds more",
        state == Some((2, 1, false)) && holds == (true, false),
        format!("{state:?}, {holds:?}"),
    );
    crate::probe::click_pane_tab(&controller, a, 2);
    let clicked = crate::probe::pane_shape(&controller);
    crate::probe::step_pane_tab(&controller, 1);
    check(
        "a click on a pane's tab brings its document and pane to the front, and the menu steps to the next document",
        clicked == "H([a.rs*, b.rs]! [d.rs])"
            && crate::probe::pane_shape(&controller) == "H([a.rs, b.rs*]! [d.rs])"
            && controller.tabs().selected() == Some(b),
        format!("{clicked} then {}", crate::probe::pane_shape(&controller)),
    );
    crate::probe::split_off_pane(&controller, b, Side::Below);
    lay_out(&controller);
    let split = (
        crate::probe::pane_menu_state(&controller),
        crate::probe::pane_of(&controller, a),
        crate::probe::pane_of(&controller, b),
    );
    if let Some(into) = crate::probe::pane_of(&controller, a) {
        crate::probe::drop_tab_on_pane(&controller, b, into, 0.5, 0.5);
    }
    lay_out(&controller);
    check(
        "a document split off gets a pane of its own below and goes back by a drop",
        split.0.map(|(panes, _, _)| panes) == Some(3)
            && split.1.zip(split.2).is_some_and(|(a, b)| a != b)
            && crate::probe::pane_shape(&controller) == "H([a.rs, b.rs*]! [d.rs])",
        format!("{split:?}, then {}", crate::probe::pane_shape(&controller)),
    );
    controller.tabs().select(d);
    crate::probe::split_pane(&controller, Side::Right);
    let empty = controller
        .panes()
        .choices()
        .into_iter()
        .find(|(_, front)| front.is_none());
    let with_empty = crate::probe::pane_shape(&controller);
    if let Some((number, _)) = empty {
        crate::probe::close_pane_numbered(&controller, number);
    }
    lay_out(&controller);
    check(
        "an empty pane closes by its number and gives its room back",
        with_empty == "H([a.rs, b.rs*] [d.rs] []!)"
            && crate::probe::pane_shape(&controller).replace('!', "") == "H([a.rs, b.rs*] [d.rs])",
        format!("{with_empty} then {}", crate::probe::pane_shape(&controller)),
    );
    from_tree(root, a, d);
}

/// The tree's Option click opens a file beside the document in front, its pane menu opens one in the pane picked; then
/// the other documents of that pane are to close, one of them changed.
fn from_tree(root: PathBuf, a: TabId, d: TabId) {
    let Some(controller) = window_of(&root) else {
        return helpers::gone();
    };
    let beside = crate::probe::option_click_file(&controller, &root.join("c.rs"));
    let missing = crate::probe::option_click_file(&controller, &root.join("missing.rs"));
    lay_out(&controller);
    let c = tab_of(&controller, &root, "c.rs");
    let own = c.and_then(|c| crate::probe::pane_of(&controller, c));
    check(
        "an Option click on a file in the tree opens it in a pane of its own beside, on no row it does nothing",
        beside
            && !missing
            && own.is_some()
            && own != crate::probe::pane_of(&controller, a)
            && own != crate::probe::pane_of(&controller, d)
            && crate::probe::pane_menu_state(&controller).map(|(panes, _, _)| panes) == Some(3),
        format!("{beside} {missing} {}", crate::probe::pane_shape(&controller)),
    );
    if let Some(number) = crate::probe::pane_of(&controller, d) {
        crate::probe::choose_pane_for_file(&controller, &root.join("e.rs"), number);
    }
    let e = tab_of(&controller, &root, "e.rs");
    let picked = e.and_then(|e| crate::probe::pane_of(&controller, e));
    let b = tab_of(&controller, &root, "b.rs");
    let (Some(b), Some(into)) = (b, crate::probe::pane_of(&controller, d)) else {
        return give_up_saying(
            SCENARIO,
            "b.rs and d.rs are open",
            crate::probe::pane_shape(&controller),
        );
    };
    crate::probe::drop_tab_on_pane(&controller, b, into, 0.5, 0.5);
    lay_out(&controller);
    let Some(view) = helpers::editor_in(&controller, &root.join("b.rs")) else {
        return give_up_saying(SCENARIO, "b.rs has its editor", crate::probe::pane_shape(&controller));
    };
    helpers::type_at(&view, NSRange::new(0, 0), "x");
    let cancelled =
        helpers::answer_alert_saying(tf("Änderungen an „{}“ sichern?", &["b.rs"]), NSAlertThirdButtonReturn);
    let asking = root.clone();
    ide_core::main_thread::main_on_run_loop(move || {
        if let Some(controller) = helpers::window_of(&asking) {
            crate::probe::close_others_in_pane(&controller, d);
        }
    });
    helpers::wait_until(
        move || cancelled.get() && helpers::no_alert(),
        move |asked| close_others_given_up(root, [a, b, d], picked, asked),
    );
}

/// Closing the other documents of the pane of `d` was cancelled at the changed `b`: all of them stay. Then `b` is saved
/// and goes back to the pane of `a`.
fn close_others_given_up(root: PathBuf, [a, b, d]: [TabId; 3], picked: Option<usize>, asked: bool) {
    let Some(controller) = window_of(&root) else {
        return helpers::gone();
    };
    check(
        "cancelling the question about one of a pane's other documents closes none of them",
        asked
            && ["b.rs", "e.rs"]
                .iter()
                .all(|name| tab_of(&controller, &root, name).is_some()),
        format!("asked {asked}, {}", crate::probe::pane_shape(&controller)),
    );
    let Some(view) = helpers::editor_in(&controller, &root.join("b.rs")) else {
        return give_up_saying(SCENARIO, "b.rs stays open", crate::probe::pane_shape(&controller));
    };
    ide_ui_editor::probe::save_view(&view);
    helpers::wait_until(
        move || !view.document().is_dirty(),
        move |_| {
            let Some(controller) = window_of(&root) else {
                return helpers::gone();
            };
            if let Some(into) = crate::probe::pane_of(&controller, a) {
                crate::probe::drop_tab_on_pane(&controller, b, into, 0.5, 0.5);
            }
            lay_out(&controller);
            close_others(root, a, d, picked);
        },
    );
}

/// Closing the other documents of the pane of `d` closes the file picked into it, and closing a pane hands its document
/// on.
fn close_others(root: PathBuf, a: TabId, d: TabId, picked: Option<usize>) {
    let Some(controller) = window_of(&root) else {
        return helpers::gone();
    };
    let c = tab_of(&controller, &root, "c.rs");
    crate::probe::close_others_in_pane(&controller, d);
    check(
        "a file picked from the tree's pane menu opens in that pane, and closing the others of the pane closes it again",
        picked.is_some()
            && picked == crate::probe::pane_of(&controller, d)
            && tab_of(&controller, &root, "e.rs").is_none(),
        format!("{picked:?} {}", crate::probe::pane_shape(&controller)),
    );
    select(&controller, c);
    crate::probe::close_pane(&controller);
    lay_out(&controller);
    let heir = c.and_then(|c| crate::probe::pane_of(&controller, c));
    if let Some(c) = c {
        controller.tabs().close(c);
    }
    lay_out(&controller);
    check(
        "closing the opened pane hands its document to a pane beside, and a split without Option goes right",
        heir.is_some()
            && (heir == crate::probe::pane_of(&controller, a) || heir == crate::probe::pane_of(&controller, d))
            && crate::probe::pane_shape(&controller).replace('!', "") == "H([a.rs, b.rs*] [d.rs])"
            && crate::probe::split_side() == Side::Right,
        format!("{heir:?} {}", crate::probe::pane_shape(&controller)),
    );
    behind(root, a);
}

/// A terminal and an AI thread opened into a pane keep running while another document of the pane is in front.
fn behind(root: PathBuf, a: TabId) {
    let Some(controller) = window_of(&root) else {
        return helpers::gone();
    };
    controller.tabs().select(a);
    crate::terminal::open_tab(&controller, None);
    let terminal = controller.tabs().selected();
    let shell = ide_ui_terminal::probe::latest().map(|(id, _)| id);
    let replayed = super::panels::replay_agent(&controller, SESSION);
    let agent = controller.tabs().selected();
    controller.tabs().select(a);
    let shape = crate::probe::pane_shape(&controller);
    let alive = move || {
        shell
            .and_then(ide_ui_terminal::probe::view)
            .is_some_and(|view| !view.has_exited())
    };
    let probe = root.clone();
    let session = move || {
        helpers::window_of(&probe).is_some_and(|controller| {
            ide_ui_agent::of_workspace(&ide_ui_agent::state(), &controller)
                .iter()
                .any(|tab| tab.session_id().as_deref() == Some(SESSION))
        })
    };
    let running = session.clone();
    helpers::stays(
        BEHIND,
        move || alive() && running(),
        move |held| {
            let Some(controller) = window_of(&root) else {
                return helpers::gone();
            };
            let ids = controller.tabs().ids();
            let (alive, session) = (alive(), session());
            check(
                "a terminal and an AI thread behind another document of their pane keep running",
                replayed
                    && shape.starts_with("H([a.rs*, ")
                    && terminal
                        .zip(agent)
                        .is_some_and(|(t, g)| ids.contains(&t) && ids.contains(&g))
                    && held,
                format!("{shape}, held {held}, alive {alive}, session {session}"),
            );
            let closed: Vec<TabId> = [terminal, agent].into_iter().flatten().collect();
            for id in &closed {
                controller.tabs().close(*id);
            }
            let probe = root.clone();
            helpers::wait_until(
                move || {
                    helpers::window_of(&probe)
                        .is_some_and(|controller| closed.iter().all(|id| !controller.tabs().ids().contains(id)))
                },
                move |_| saving(root),
            );
        },
    );
}

/// The panes, nested, with their shares, come back when the folder opens again.
fn saving(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return helpers::gone();
    };
    select(&controller, tab_of(&controller, &root, "d.rs"));
    controller.tabs().open_file_beside(&root.join("e.rs"), Side::Below);
    if let Some(a) = tab_of(&controller, &root, "a.rs") {
        crate::probe::set_share_of(&controller, a, 0.4);
    }
    lay_out(&controller);
    let shape = crate::probe::pane_shape(&controller).replace('!', "");
    let share = crate::probe::tab_shares(&controller).into_iter().flatten().next();
    crate::probe::close_all_tabs(&controller);
    let probe = root.clone();
    helpers::wait_until(
        move || {
            helpers::window_of(&probe).is_none()
                && ide_layout::load(&probe).is_some_and(|layout| layout.document_count() == 4)
        },
        move |_| {
            let Some(mtm) = MainThreadMarker::new() else { return };
            crate::app::open_project(&crate::window::app(), mtm, root.clone());
            let probe = root.clone();
            helpers::wait_until(
                move || {
                    helpers::window_of(&probe)
                        .is_some_and(|c| c.tabs().windows().len() == 1 && c.tabs().ids().len() == 4)
                },
                move |_| drawn(&root.clone(), move || restored(root, shape, share)),
            );
        },
    );
}

fn restored(root: PathBuf, shape: String, share: Option<f64>) {
    let Some(controller) = window_of(&root) else {
        return helpers::gone();
    };
    select(&controller, tab_of(&controller, &root, "a.rs"));
    lay_out(&controller);
    let now = crate::probe::pane_shape(&controller).replace('!', "");
    let share_now = crate::probe::tab_shares(&controller).into_iter().flatten().next();
    check(
        "the panes come back nested as they were, with their shares, when the folder opens again",
        shape.starts_with("H([a.rs*, b.rs] V([d.rs] [e.rs]")
            && now == shape
            && share
                .zip(share_now)
                .is_some_and(|(before, now)| (before - now).abs() < 0.05),
        format!("{shape} {share:.2?} then {now} {share_now:.2?}"),
    );
    if let Some(window) = controller.window() {
        snapshot(&window, "panes-restored");
    }
    for name in ["e.rs", "d.rs"] {
        if let Some(id) = tab_of(&controller, &root, name) {
            controller.tabs().close(id);
        }
    }
    check(
        "closing the last pane but one gives every document a native tab of its own again, with the window's bar",
        crate::probe::window_tabs(&controller) == [vec!["a.rs".to_string()], vec!["b.rs".to_string()]]
            && crate::probe::tab_bar_visible(&controller),
        format!(
            "{:?}, bar {}",
            crate::probe::window_tabs(&controller),
            crate::probe::tab_bar_visible(&controller)
        ),
    );
    let menu = crate::probe::file_pane_menu(&controller);
    check(
        "without panes, Option-Shift on a file offers beside, below and a window tab of its own",
        menu == [t("Daneben öffnen"), t("Darunter öffnen"), t("In neuem Tab öffnen")],
        format!("{menu:?}"),
    );
    finish(SCENARIO);
}
