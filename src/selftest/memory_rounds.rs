//! The `memory-rounds` scenario (E315): the same workspace with an editor, a terminal and an AI tab opened, used,
//! hidden behind another workspace, restored and closed, round after round, every other round relieved while hidden as
//! memory pressure does. After the warm-up rounds what stays held once the workspace closed must stop growing, in the
//! app's own account and in its footprint, and each round's peak is reported beside its time to usable again, so relief
//! that lowers the peak shows what it costs on return. Relief keeps the editor's selection and the AI tab's
//! conversation. Each round also reads the account while the workspace is open and once it closed, by kind: what is
//! shared counts once, so the open account must not climb from round to round, no card may hold a version of its entry
//! the thread replaced, and what the closed workspace's editors, timelines and terminals held must be gone.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ide_core::memory::held::{Kind, Reading, Round, verdict};
use ide_core::system::physical_footprint;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_foundation::NSRange;

use super::helpers::drawn_and_given_back as settled;
use super::helpers::on_screen as shown;
use super::{check, finish, give_up, helpers};
use crate::window::WindowController;

const NAME: &str = "memory-rounds";
const ROUNDS: usize = 6;
/// The rounds that fill the caches that stay for the app's life: fonts, glyph atlases, highlight tables.
const WARM_UP: usize = 2;
/// What the app's account may grow by over the rounds after warm-up: next to nothing, as everything it counts goes
/// with the closed workspace.
const ACCOUNT_SLACK: u64 = 256 << 10;
/// What the footprint may grow by over the same rounds, room for the allocator's own bookkeeping but not for a
/// workspace's worth of leaked tabs.
const FOOTPRINT_SLACK: u64 = 24 << 20;
/// The longest a restored workspace may take until its AI tab shows its cards again, relieved or not.
const USABLE_MOST: Duration = Duration::from_secs(3);
const SELECTION: NSRange = NSRange::new(3, 4);

/// The scenario's folders and what each round measured.
struct Run {
    base: PathBuf,
    folder: PathBuf,
    /// Per round: the footprint once the workspace closed.
    footprint: RefCell<Vec<Round>>,
    /// Per round: the app's account once the workspace closed.
    account: RefCell<Vec<Round>>,
    /// The highest footprint read in the round under way.
    peak: RefCell<u64>,
    /// The app's account before the first round.
    before: RefCell<Option<Reading>>,
    /// Per round: the app's account while the workspace was open, and once it closed.
    open: RefCell<Vec<Reading>>,
    closed: RefCell<Vec<Reading>>,
}

/// The kinds the round's workspace alone holds: its editors, timelines and terminals.
const OWN_KINDS: [Kind; 3] = [Kind::Editors, Kind::Timelines, Kind::TerminalHistory];

fn relieved(n: usize) -> bool {
    n % 2 == 1
}

pub(super) fn run() {
    let project = |name: &str| {
        let root =
            helpers::make_project(name, &[("main.rs", "fn main() {}\n")]).unwrap_or_else(|_| helpers::root(name));
        crate::trust::trust(&root);
        root.canonicalize().unwrap_or(root)
    };
    let run = Rc::new(Run {
        base: project("memory-rounds-base"),
        folder: project("memory-rounds"),
        footprint: RefCell::default(),
        account: RefCell::default(),
        peak: RefCell::new(0),
        before: RefCell::default(),
        open: RefCell::default(),
        closed: RefCell::default(),
    });
    open_folder(&run.base);
    let probe = run.base.clone();
    helpers::wait_until(
        move || helpers::window_of(&probe).is_some_and(|w| shown(&w)),
        move |opened| {
            if !opened {
                return give_up(NAME, "the base workspace opens");
            }
            let before = run.clone();
            crate::memory::read(&crate::window::app(), move |reading| {
                before.before.replace(Some(reading));
            });
            round(run, 0);
        },
    );
}

fn open_folder(folder: &std::path::Path) {
    if let Some(mtm) = MainThreadMarker::new() {
        crate::app::open_project(&crate::window::app(), mtm, folder.to_path_buf());
    }
}

/// Opens the workspace of round `n` with an editor, a terminal and an AI tab fed a long session.
fn round(run: Rc<Run>, n: usize) {
    *run.peak.borrow_mut() = 0;
    open_folder(&run.folder);
    let probe = run.folder.clone();
    helpers::wait_until(
        move || helpers::window_of(&probe).is_some_and(|w| shown(&w)),
        move |opened| {
            let Some(controller) = helpers::window_of(&run.folder).filter(|_| opened) else {
                return give_up(NAME, "the workspace opens");
            };
            crate::terminal::open_tab(&controller, None);
            // From the third round on the file comes back with the layout and loads only once it is in front.
            helpers::wait_for_editor(&run.folder.clone(), &run.folder.join("main.rs"), move |view| {
                let Some(view) = view else {
                    return give_up(NAME, "main.rs opens in an editor");
                };
                view.setSelectedRange(SELECTION);
                fed(run, n, controller);
            });
        },
    );
}

/// Opens an AI tab fed a long session in round `n`, then hides the workspace once it settled.
fn fed(run: Rc<Run>, n: usize, controller: Retained<WindowController>) {
    let Some(tab) = ide_ui_agent::probe::open_replay(&controller) else {
        return give_up(NAME, "an AI tab opens");
    };
    ide_ui_agent::probe::tab(&tab).feed(&super::agent::long_session());
    settled(move || {
        peak(&run);
        check(
            "no card of an open AI tab holds a version of its entry the thread replaced",
            ide_ui_agent::probe::timeline(&tab).stale_cards() == 0,
            format!(
                "round {}: {} cards",
                n + 1,
                ide_ui_agent::probe::timeline(&tab).stale_cards()
            ),
        );
        let open = run.clone();
        crate::memory::read(&crate::window::app(), move |reading| {
            open.open.borrow_mut().push(reading)
        });
        hide(run, n, controller);
    });
}

/// Shows the base workspace, so the round's tabs are out of view, and relieves them as memory pressure does in every
/// other round.
fn hide(run: Rc<Run>, n: usize, controller: Retained<WindowController>) {
    let Some(base) = helpers::window_of(&run.base) else {
        return give_up(NAME, "the base workspace is open");
    };
    crate::window::workspaces::show(&base);
    let away = controller.clone();
    helpers::wait_until(
        move || away.workspace().is_away(),
        move |away| {
            if !away {
                return give_up(NAME, "the workspace goes out of view");
            }
            settled(move || {
                if relieved(n) {
                    crate::memory::relieve(&crate::window::app(), Duration::ZERO);
                    let parked = ide_ui_agent::of_workspace(&ide_ui_agent::state(), &*controller)
                        .iter()
                        .all(|tab| ide_ui_agent::probe::timeline(tab).rows_in_table() == 0);
                    check(
                        "relief lets a hidden AI tab go of its cards",
                        parked,
                        format!("round {}", n + 1),
                    );
                }
                settled(move || {
                    peak(&run);
                    restore(run, n, controller);
                });
            });
        },
    );
}

/// Shows the round's workspace again and times it until its AI tab shows the cards in view.
fn restore(run: Rc<Run>, n: usize, controller: Retained<WindowController>) {
    let count = ide_ui_agent::of_workspace(&ide_ui_agent::state(), &*controller)
        .first()
        .map_or(0, |tab| ide_ui_agent::probe::timeline(tab).count());
    let start = Instant::now();
    crate::window::workspaces::show(&controller);
    let probe = controller.clone();
    helpers::wait_until(
        move || {
            shown(&probe)
                && ide_ui_agent::of_workspace(&ide_ui_agent::state(), &*probe)
                    .first()
                    .is_some_and(|tab| {
                        ide_ui_agent::probe::timeline(tab).rows_in_table() == ide_ui_agent::probe::timeline(tab).count()
                            && !ide_ui_agent::probe::tab(tab).inspect().visible.is_empty()
                    })
        },
        move |usable| {
            helpers::wait_windows_drawn(move || {
                let took = start.elapsed();
                let (rows, selection) = (
                    ide_ui_agent::of_workspace(&ide_ui_agent::state(), &*controller)
                        .first()
                        .map_or(0, |tab| ide_ui_agent::probe::timeline(tab).count()),
                    helpers::editor(&controller, "main.rs").map(|view| view.selectedRange()),
                );
                check(
                    "a restored workspace's tabs keep their conversation and selection",
                    usable && rows == count && selection == Some(SELECTION),
                    format!("round {}: {rows} of {count} rows, selection {selection:?}", n + 1),
                );
                peak(&run);
                close(run, n, controller, took);
            });
        },
    );
}

/// Closes the round's workspace and reads what stays held, in the footprint and in the app's account.
fn close(run: Rc<Run>, n: usize, controller: Retained<WindowController>, usable: Duration) {
    controller.workspace().remove();
    drop(controller);
    let gone = run.folder.clone();
    helpers::wait_until(
        move || helpers::window_of(&gone).is_none(),
        move |closed| {
            if !closed {
                return give_up(NAME, "the workspace closes");
            }
            settled(move || {
                let held = footprint();
                let peak = *run.peak.borrow();
                run.footprint.borrow_mut().push(Round { held, peak, usable });
                crate::memory::read(&crate::window::app(), move |reading| {
                    run.account.borrow_mut().push(Round {
                        held: reading.total(),
                        peak,
                        usable,
                    });
                    run.closed.borrow_mut().push(reading);
                    after(n)(run, n + 1);
                });
            });
        },
    );
}

/// The next round after round `n`, or the report after the last.
fn after(n: usize) -> fn(Rc<Run>, usize) {
    [round, reported][usize::from(n + 1 == ROUNDS)]
}

fn reported(run: Rc<Run>, _: usize) {
    report(&run);
}

fn report(run: &Run) {
    let footprint = run.footprint.borrow();
    let account = run.account.borrow();
    let mib = |bytes: u64| bytes as f64 / (1024.0 * 1024.0);
    let told = |rounds: &[Round]| -> String {
        let told: Vec<String> = (rounds.iter().enumerate())
            .map(|(n, round)| {
                format!(
                    "{}{}: held {:.1} MiB, peak {:.0} MiB, usable after {} ms",
                    n + 1,
                    if relieved(n) { " relieved" } else { "" },
                    mib(round.held),
                    mib(round.peak),
                    round.usable.as_millis()
                )
            })
            .collect();
        told.join("; ")
    };
    let by_footprint = verdict(&footprint, WARM_UP, FOOTPRINT_SLACK);
    check(
        "the footprint left once the same workspace closed stops growing after warm-up",
        by_footprint.is_some_and(|v| v.growth <= FOOTPRINT_SLACK.cast_signed()),
        format!("{by_footprint:?}; {}", told(&footprint)),
    );
    let by_account = verdict(&account, WARM_UP, ACCOUNT_SLACK);
    check(
        "the app's account of what stays held settles after warm-up",
        by_account.is_some_and(|v| v.settled),
        format!("{by_account:?}; {}", told(&account)),
    );
    let after = footprint.get(WARM_UP..).unwrap_or_default();
    let slowest = after.iter().map(|round| round.usable).max().unwrap_or_default();
    check(
        "a restored workspace is usable again soon, relieved or not",
        !after.is_empty() && slowest <= USABLE_MOST,
        format!(
            "slowest {} ms of at most {} ms; median {} ms relieved, {} ms kept",
            slowest.as_millis(),
            USABLE_MOST.as_millis(),
            median_usable(after, true).as_millis(),
            median_usable(after, false).as_millis()
        ),
    );
    report_kinds(run);
    finish(NAME);
}

/// What the account held by kind while the workspace was open and once it closed, round by round.
fn report_kinds(run: &Run) {
    let (open, closed) = (run.open.borrow(), run.closed.borrow());
    let mib = |bytes: u64| bytes as f64 / (1024.0 * 1024.0);
    let own = |reading: &Reading| OWN_KINDS.iter().map(|kind| reading.get(*kind)).sum::<u64>();
    let rounds: Vec<String> = (open.iter().zip(closed.iter()).enumerate())
        .map(|(n, (open, closed))| format!("{}: open {open}; closed {closed}", n + 1))
        .collect();
    let opened = open.get(WARM_UP..).unwrap_or_default();
    let open_growth = opened.first().zip(opened.last()).map_or(0, |(first, last)| {
        last.total().cast_signed() - first.total().cast_signed()
    });
    check(
        "an open workspace holds no more round after round, as what it shares counts once",
        opened.len() >= 2 && open_growth <= ACCOUNT_SLACK.cast_signed(),
        format!(
            "growth {:.2} MiB after warm-up; {}",
            open_growth as f64 / (1024.0 * 1024.0),
            rounds.join("; ")
        ),
    );
    let before = run.before.borrow().as_ref().map_or(0, own);
    let left = closed.iter().map(own).max().unwrap_or(u64::MAX);
    check(
        "what the closed workspace's editors, timelines and terminals held is let go once it closed",
        closed.len() == ROUNDS && left <= before + ACCOUNT_SLACK,
        format!(
            "at most {:.2} MiB left, {:.2} MiB before the first round",
            mib(left),
            mib(before)
        ),
    );
}

/// The median time back to usable of the rounds after warm-up that were `relieved`, or were not.
fn median_usable(after: &[Round], relieved_too: bool) -> Duration {
    let mut times: Vec<Duration> = (after.iter().enumerate())
        .filter(|(n, _)| relieved(n + WARM_UP) == relieved_too)
        .map(|(_, round)| round.usable)
        .collect();
    times.sort();
    times.get(times.len() / 2).copied().unwrap_or_default()
}

/// Notes the footprint as a candidate for the round's peak.
fn peak(run: &Run) {
    let now = footprint();
    let mut peak = run.peak.borrow_mut();
    *peak = (*peak).max(now);
}

fn footprint() -> u64 {
    physical_footprint(std::process::id()).unwrap_or_default()
}
