//! The sheet with the log of a run: how it ended and why, what it did at connected services and what it said.

use std::cell::{Cell, OnceCell, RefCell};

use block2::RcBlock;
use ide_automations::words::{sent, why};
use ide_automations::{Automation, Need, Run, Sent, SentStep, Work, readable};
use ide_central::model::Line;
use ide_central::wire::{Call, EntryPlace, Plans, RunsOf};
use ide_core::explain::Explained;
use ide_ui_agent_cards::text::CardText;
use ide_ui_agent_kit::markdown::{self, Tone};
use ide_ui_automation::model::{Words, heading};
use ide_ui_automation::when::day_and_time;
use ide_ui_common::util::{guarded, hide_from_voiceover, ns, set_label, symbol};
use ide_ui_common::workspace_host::WorkspaceId;
use ide_ui_common::{build, paint, style};
use ide_ui_settings::form::{self, Row};
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSButton, NSImageView, NSModalResponse, NSView, NSWindow};
use objc2_foundation::{NSObject, NSObjectProtocol};
use splat_i18n::t;

use crate::buttons::default_button;
use crate::host::{ask, host};

/// The height of the part with the text.
const HEIGHT: f64 = 400.0;

/// The run whose log shows, among those of its automation that the user can turn to.
pub(crate) struct Log {
    automation: Automation,
    /// The latest first, each with the end of its output alone.
    runs: Vec<Run>,
    at: Cell<usize>,
    /// The window whose list it was opened from and what the list says of it; none where the automation itself shows.
    from: Option<(WorkspaceId, Line)>,
}

impl Log {
    /// The log of `run` of one of the central workspace's own automations, opened where that is set up.
    pub(crate) fn of_plan(automation: &Automation, run: &Run) -> Log {
        Log {
            automation: automation.clone(),
            runs: vec![run.clone()],
            at: Cell::new(0),
            from: None,
        }
    }

    /// The log of the run at `at` of `runs`, opened from `line` of the list in the window `workspace`.
    pub(crate) fn of_run(workspace: WorkspaceId, (of, line): (&RunsOf, &Line), runs: Vec<Run>, at: usize) -> Log {
        Log {
            automation: of.listed.automation.clone(),
            runs,
            at: Cell::new(at),
            from: Some((workspace, line.clone())),
        }
    }

    fn run(&self) -> Option<&Run> {
        self.runs.get(self.at.get())
    }

    /// Reads all of the run that shows.
    fn read(&self) -> Option<Call> {
        let started = self.run()?.started;
        let id = self.automation.id.clone();
        Some(match self.from {
            Some(_) => Call::ReadRun {
                automation: id,
                started,
            },
            None => Call::ReadPlan {
                plan: id,
                started: Some(started),
            },
        })
    }

    /// What the button for the thread opens; none where the run left no tab.
    fn thread(&self) -> Option<Line> {
        let (_, line) = self.from.as_ref()?;
        let tab = self.run()?.tab.clone()?;
        Some(Line {
            place: EntryPlace {
                tab: Some(tab),
                automation: None,
                ..line.place.clone()
            },
            ..line.clone()
        })
    }

    /// What the button for the automation opens.
    fn setup(&self) -> Option<Line> {
        let (_, line) = self.from.as_ref()?;
        let mut line = line.clone();
        line.place.automation.as_mut()?.run = None;
        Some(line)
    }
}

struct Ui {
    window: Retained<NSWindow>,
    body: Retained<NSView>,
    earlier: Retained<NSButton>,
    later: Retained<NSButton>,
    thread: Retained<NSButton>,
}

struct Ivars {
    log: Log,
    ui: OnceCell<Ui>,
    /// The runs the user turned to and that were read whole.
    whole: RefCell<Vec<Run>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `LogSheet` does not implement Drop.
    /// What the sheet's buttons tell; the block of the sheet keeps it.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECentralLog"]
    #[ivars = Ivars]
    struct LogSheet;

    unsafe impl NSObjectProtocol for LogSheet {}

    impl LogSheet {
        #[unsafe(method(ideLogDone:))]
        fn done_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.end());
        }

        #[unsafe(method(ideLogEarlier:))]
        fn earlier_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.turn(1));
        }

        #[unsafe(method(ideLogLater:))]
        fn later_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.turn(-1));
        }

        #[unsafe(method(ideLogThread:))]
        fn thread_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open(self.ivars().log.thread()));
        }

        #[unsafe(method(ideLogSetup:))]
        fn setup_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open(self.ivars().log.setup()));
        }
    }
);

/// Shows `log` on `parent`: the end of the output at once, all of it once it was read.
pub(crate) fn show(parent: &NSWindow, log: Log) {
    let mtm = parent.mtm();
    let this = LogSheet::alloc(mtm).set_ivars(Ivars {
        log,
        ui: OnceCell::new(),
        whole: RefCell::default(),
    });
    // SAFETY: NSObject's initializer, called once on the newly allocated object.
    let sheet: Retained<LogSheet> = unsafe { msg_send![super(this), init] };
    let ui = sheet.build(mtm);
    let window = ui.window.clone();
    let _ = sheet.ivars().ui.set(ui);
    sheet.show();
    let kept = RcBlock::new(move |_: NSModalResponse| {
        guarded((), || {
            let _ = &sheet;
        });
    });
    parent.beginSheet_completionHandler(&window, Some(&kept));
}

impl LogSheet {
    fn build(&self, mtm: MainThreadMarker) -> Ui {
        let log = &self.ivars().log;
        let done = default_button(mtm, t("Fertig"), self, sel!(ideLogDone:));
        let step = |name: &str, label: &str, action| {
            let button = build::push_button(mtm, "", self, action);
            button.setImage(symbol(name, label).as_deref());
            button.setToolTip(Some(&ns(label)));
            set_label(&button, Some(label));
            button
        };
        let earlier = step("chevron.backward", t("Früherer Lauf"), sel!(ideLogEarlier:));
        let later = step("chevron.forward", t("Späterer Lauf"), sel!(ideLogLater:));
        let thread = build::push_button(mtm, t("Thread öffnen"), self, sel!(ideLogThread:));
        let setup = build::push_button(mtm, t("Automation öffnen"), self, sel!(ideLogSetup:));
        let mut leading: Vec<&NSView> = Vec::new();
        if log.runs.len() > 1 {
            leading.extend([&**earlier as &NSView, &later]);
        }
        if log.from.is_some() {
            leading.extend([&**setup as &NSView, &thread]);
        }
        let body = ide_ui_common::util::flipped(mtm);
        build::fixed_width(&body, form::WIDTH);
        let page = form::page(mtm, &body);
        let content = crate::sheet::framed(mtm, &page, (HEIGHT, true), &leading, &[&done]);
        let window = form::sheet::window(mtm);
        window.setTitle(&ns(&log.automation.name));
        window.setContentView(Some(&content));
        Ui {
            window,
            body,
            earlier,
            later,
            thread,
        }
    }

    fn end(&self) {
        if let Some(ui) = self.ivars().ui.get() {
            form::sheet::end(&ui.window);
        }
    }

    fn open(&self, line: Option<Line>) {
        self.end();
        let from = self.ivars().log.from.as_ref();
        if let Some(((workspace, _), line)) = from.zip(line) {
            host().open(*workspace, &line);
        }
    }

    /// Shows the run `by` places before the one that shows.
    fn turn(&self, by: isize) {
        let log = &self.ivars().log;
        let to = log.at.get().checked_add_signed(by);
        if let Some(to) = to.filter(|to| *to < log.runs.len()) {
            log.at.set(to);
            self.show();
        }
    }

    /// Shows the run that is chosen, and reads all of it where that was not done yet.
    fn show(&self) {
        let ivars = self.ivars();
        let (Some(run), Some(ui)) = (ivars.log.run(), ivars.ui.get()) else {
            return;
        };
        ui.earlier.setEnabled(ivars.log.at.get() + 1 < ivars.log.runs.len());
        ui.later.setEnabled(ivars.log.at.get() > 0);
        ui.thread.setHidden(ivars.log.thread().is_none());
        let whole = ivars
            .whole
            .borrow()
            .iter()
            .find(|whole| whole.started == run.started)
            .cloned();
        if let Some(whole) = whole {
            return self.fill(&whole, None);
        }
        self.fill(run, None);
        let Some(call) = ivars.log.read() else { return };
        let (me, started) = (Weak::from(self), run.started);
        ask(call, move |answer: Result<Run, Explained>| {
            let Some(me) = me.load() else { return };
            let shown = me.ivars().log.run().filter(|run| run.started == started);
            match answer {
                Ok(run) => {
                    if shown.is_some() {
                        me.fill(&run, None);
                        me.see(&run);
                    }
                    me.ivars().whole.borrow_mut().push(run);
                }
                Err(why) => {
                    if let Some(run) = shown {
                        me.fill(run, Some(&why.0));
                    }
                }
            }
        });
    }

    /// What the user reads of one of the central workspace's own reports no longer waits for them.
    fn see(&self, run: &Run) {
        let log = &self.ivars().log;
        let is_own = matches!(log.automation.work, Work::Brief(_));
        if is_own && log.from.is_some() && matches!(run.need, Some(Need::Finding | Need::Failure)) {
            let call = Call::SeePlan {
                plan: log.automation.id.clone(),
                started: run.started,
            };
            ask::<Plans>(call, |answer| {
                if let Err(why) = answer {
                    ide_core::diag::report("taking note of a report", why);
                }
            });
        }
    }

    /// Shows `run`, and `problem` where not all of it could be read.
    fn fill(&self, run: &Run, problem: Option<&str>) {
        let Some(ui) = self.ivars().ui.get() else { return };
        for old in ui.body.subviews().iter() {
            old.removeFromSuperview();
        }
        let views = views(self.mtm(), (&self.ivars().log.automation, run), problem);
        let stack = form::stack(self.mtm(), &views);
        ui.body.addSubview(&stack);
        ide_ui_common::util::pin_edges(&stack, &ui.body);
    }
}

fn red(mtm: MainThreadMarker, words: &str) -> Retained<NSView> {
    let problem = form::problem(mtm);
    problem.setStringValue(&ns(words));
    problem.setHidden(false);
    Retained::into_super(Retained::into_super(problem))
}

fn views(
    mtm: MainThreadMarker,
    (automation, run): (&Automation, &Run),
    problem: Option<&str>,
) -> Vec<Retained<NSView>> {
    let words = Words {
        time: &day_and_time,
        days: &[],
    };
    let mut views = vec![
        form::heading(mtm, &automation.name),
        form::note(mtm, &heading(run, &words)),
    ];
    views.extend(problem.map(|problem| red(mtm, problem)));
    if run.fails() {
        views.extend(why(run).map(|why| red(mtm, &why)));
    }
    if !run.steps.is_empty() {
        let rows: Vec<Row> = run.steps.iter().map(|step| step_row(mtm, step)).collect();
        views.push(form::heading(mtm, t("Aktionen")));
        views.push(form::grid(mtm, &rows));
    }
    views.push(form::heading(mtm, t("Ausgabe")));
    let size = ide_ui_common::ui_size::scaled(style::BODY);
    let laid = markdown::render(mtm, &said(automation, run), size, Tone::Primary);
    views.push(CardText::new(mtm, &laid, form::WIDTH, true).as_view());
    views
}

/// What the run said as Markdown; what a script printed keeps its lines.
fn said(automation: &Automation, run: &Run) -> String {
    let output = run.output.trim();
    if output.is_empty() {
        t("Der Lauf hat nichts gemeldet.").to_owned()
    } else if matches!(automation.work, Work::Script { .. }) {
        let longest = output.split(|c| c != '`').map(str::len).max().unwrap_or_default();
        let fence = "`".repeat(longest.max(2) + 1);
        format!("{fence}\n{output}\n{fence}")
    } else {
        readable(output)
    }
}

fn step_row(mtm: MainThreadMarker, step: &SentStep) -> Row {
    let (name, colour) = match step.sent {
        Sent::Done => ("checkmark.circle.fill", paint::green()),
        Sent::Shown => ("eye", paint::gray()),
        Sent::Failed => ("xmark.octagon.fill", paint::red()),
        Sent::Unclear => ("questionmark.circle.fill", paint::orange()),
    };
    let image = NSImageView::new(mtm);
    image.setImage(symbol(name, "").as_deref());
    image.setContentTintColor(Some(&colour));
    hide_from_voiceover(&image);
    let title = format!("{} · {}", step.connection, step.action);
    Row::new(mtm, &title, &form::value(mtm, ""))
        .detail(mtm, &sent(step))
        .before(&image)
}
