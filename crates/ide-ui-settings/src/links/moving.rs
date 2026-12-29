//! The sheet that moves the central workspace to another server: where to, what will be missing there, which projects it
//! sees, and then how far it is, with the ways out where it breaks off.

use std::cell::{Cell, OnceCell, RefCell};

use ide_core::explain::Explained;
use ide_peering::wire::{CentralPlace, CentralStep};
use ide_ui_common::style::{self, space};
use ide_ui_common::util::{guarded, ns, set_label};
use ide_ui_common::{build, scale};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSControlSize, NSFont, NSProgressIndicator, NSStackView, NSTextField, NSView, NSWindow,
};
use objc2_foundation::{NSObjectNSDelayedPerforming, NSObjectProtocol};
use splat_i18n::{t, tf};

use super::LinksSection;
use crate::form;
use crate::form::sheet::{self as frame, INSET, WIDTH};
use crate::model::moving::{self, Course, Key, Plan, Step, Target};
use crate::model::named::{Named, no_project};

/// How often the old server is asked how far it is, in seconds.
const LOOK: f64 = 1.0;
/// How high the projects may stand before they scroll.
const TALLEST: f64 = 220.0;

pub(crate) struct Ivars {
    section: Weak<LinksSection>,
    plan: Plan,
    fields: OnceCell<Fields>,
    step: Cell<Step>,
    /// The place of the chosen target.
    target: Cell<usize>,
    /// The projects it may see there, by their ids.
    chosen: RefCell<Vec<String>>,
    choices: RefCell<Vec<(String, Retained<NSButton>)>>,
    /// Whether the user passed the projects, which a sheet that opens for a move under way has not shown yet.
    has_projects: Cell<bool>,
    /// The id of the move once the new server gave one.
    id: RefCell<Option<String>>,
    course: RefCell<Course>,
    bar: RefCell<Option<Bar>>,
    asks: Cell<bool>,
    looks: Cell<bool>,
    has_ended: Cell<bool>,
}

struct Fields {
    window: Retained<NSWindow>,
    content: Retained<NSStackView>,
    heading: Retained<NSTextField>,
    /// What the step shows.
    body: Retained<NSStackView>,
    problem: Retained<NSTextField>,
    spinner: Retained<NSProgressIndicator>,
    cancel: Retained<NSButton>,
    back: Retained<NSButton>,
    next: Retained<NSButton>,
}

struct Bar {
    bar: Retained<NSProgressIndicator>,
    words: Retained<NSTextField>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `MovingSheet` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEServerMovingSheet"]
    #[ivars = Ivars]
    pub(crate) struct MovingSheet;

    unsafe impl NSObjectProtocol for MovingSheet {}

    impl MovingSheet {
        #[unsafe(method(ideMovingTarget:))]
        fn target_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                self.ivars().target.set(form::chosen(sender).unwrap_or(0));
                self.ivars().chosen.borrow_mut().clear();
                self.draw();
            });
        }

        #[unsafe(method(ideMovingProject:))]
        fn project_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.note_choices());
        }

        #[unsafe(method(ideMovingNext:))]
        fn next_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                // Ending the sheet lets go of it.
                let me = self.retain();
                me.go_on();
            });
        }

        #[unsafe(method(ideMovingBack:))]
        fn back_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(step) = self.ivars().step.get().back() {
                    self.ivars().step.set(step);
                    self.draw();
                }
            });
        }

        #[unsafe(method(ideMovingCancel:))]
        fn cancel_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let me = self.retain();
                me.cancel();
            });
        }

        #[unsafe(method(ideMovingLook))]
        fn look_action(&self) {
            guarded((), || {
                self.ivars().looks.set(false);
                self.look();
            });
        }
    }
);

impl MovingSheet {
    pub(super) fn new(section: &LinksSection, plan: Plan) -> Retained<MovingSheet> {
        let (step, id) = match &plan.begun {
            Some(begun) if begun.runs => (Step::Progress, Some(begun.id.clone())),
            Some(begun) => (Step::Projects, Some(begun.id.clone())),
            None => (Step::Target, None),
        };
        let this = Self::alloc(section.mtm()).set_ivars(Ivars {
            section: Weak::from(section),
            plan,
            fields: OnceCell::new(),
            step: Cell::new(step),
            target: Cell::new(0),
            chosen: RefCell::default(),
            choices: RefCell::default(),
            has_projects: Cell::new(false),
            id: RefCell::new(id),
            course: RefCell::new(Course::Runs(None)),
            bar: RefCell::new(None),
            asks: Cell::new(false),
            looks: Cell::new(false),
            has_ended: Cell::new(false),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let sheet: Retained<MovingSheet> = unsafe { msg_send![super(this), init] };
        let _ = sheet.ivars().fields.set(Fields::new(&sheet));
        sheet.draw();
        if step == Step::Progress {
            sheet.look();
        }
        sheet
    }

    pub(super) fn begin(&self, parent: &NSWindow) {
        if let Some(fields) = self.ivars().fields.get() {
            parent.beginSheet_completionHandler(&fields.window, None);
        }
    }

    fn end(&self) {
        self.ivars().has_ended.set(true);
        if let Some(fields) = self.ivars().fields.get() {
            frame::end(&fields.window);
        }
        if let Some(section) = self.ivars().section.load() {
            section.moving_ended();
        }
    }

    fn target(&self) -> Option<&Target> {
        self.ivars().plan.targets.get(self.ivars().target.get())
    }

    /// Has the server `at` carry out `step`.
    fn ask(
        &self,
        at: &Key,
        step: CentralStep,
        then: impl FnOnce(&MovingSheet, Result<CentralPlace, Explained>) + 'static,
    ) {
        let me = Weak::from(self);
        let then = move |done: Result<CentralPlace, Explained>| {
            // Without the sheet the user closed it; the page shows how it stands.
            if let Some(me) = me.load().filter(|me| !me.ivars().has_ended.get()) {
                then(&me, done);
            }
        };
        if let Some(section) = self.ivars().section.load() {
            section.with_host(|host| host.central_step(at.as_deref(), step, Box::new(then)));
        }
    }

    fn go_on(&self) {
        let ivars = self.ivars();
        if ivars.asks.get() {
            return;
        }
        match ivars.step.get() {
            Step::Target | Step::Losses => {
                ivars.step.set(ivars.step.get().next());
                self.draw();
            }
            Step::Projects => self.go(),
            Step::Progress if matches!(*ivars.course.borrow(), Course::Broken(_)) => {
                if ivars.has_projects.get() {
                    return self.go();
                }
                ivars.step.set(Step::Projects);
                self.draw();
            }
            Step::Progress => self.end(),
        }
    }

    /// Has the new server wait for it, then the old one bring it.
    fn go(&self) {
        let ivars = self.ivars();
        let Some(target) = self.target().cloned() else { return };
        ivars.has_projects.set(true);
        ivars.asks.set(true);
        self.show(None);
        let wait = CentralStep::Await {
            from: ivars.plan.from_id.clone(),
            id: ivars.id.borrow().clone(),
            projects: ivars.chosen.borrow().clone(),
        };
        let key = target.key.clone();
        self.ask(&key, wait, move |me, waits| {
            let id = waits.map(|place| place.arrives.map(|arrives| arrives.id).unwrap_or_default());
            let id = match id {
                Ok(id) => id,
                Err(Explained(why)) => return me.refused(&why),
            };
            *me.ivars().id.borrow_mut() = Some(id.clone());
            let step = CentralStep::Move {
                to: target.id.clone(),
                id,
            };
            let from = me.ivars().plan.from.clone();
            me.ask(&from, step, |me, moves| match moves {
                Ok(place) => {
                    me.ivars().asks.set(false);
                    me.ivars().step.set(Step::Progress);
                    me.take(&place);
                }
                Err(Explained(why)) => me.refused(&why),
            });
        });
    }

    fn refused(&self, why: &str) {
        self.ivars().asks.set(false);
        self.show(Some(why));
    }

    fn cancel(&self) {
        let ivars = self.ivars();
        let is_under_way = ivars.step.get() == Step::Progress || ivars.asks.get();
        if !is_under_way {
            return self.end();
        }
        ivars.asks.set(true);
        self.show(None);
        let from = ivars.plan.from.clone();
        self.ask(&from, CentralStep::Stop {}, |me, stopped| match stopped {
            Ok(_) => me.leave(),
            // The old one never left, so only the new one may wait.
            Err(_) if me.ivars().step.get() != Step::Progress => me.leave(),
            Err(Explained(why)) => {
                me.refused(&why);
                me.look();
            }
        });
    }

    /// Closes the sheet once the old one works again; the new one, which would learn of it later too, waits no more.
    fn leave(&self) {
        if let Some(target) = self.target() {
            self.ask(&target.key, CentralStep::Stop {}, |_, _| {});
        }
        self.end();
    }

    /// Asks the old server how far it is.
    fn look(&self) {
        if self.ivars().has_ended.get() {
            return;
        }
        let from = self.ivars().plan.from.clone();
        self.ask(&from, CentralStep::Look {}, |me, place| match place {
            Ok(place) => me.take(&place),
            Err(Explained(why)) => {
                me.show(Some(&why));
                me.look_soon();
            }
        });
    }

    fn look_soon(&self) {
        if self.ivars().looks.replace(true) {
            return;
        }
        let object: &NSObject = self;
        // SAFETY: A selector without arguments that this class answers; the run loop retains the object until the call.
        unsafe { object.performSelector_withObject_afterDelay(sel!(ideMovingLook), None, LOOK) };
    }

    /// Shows how it stands by what the old server says in `place`.
    fn take(&self, place: &CentralPlace) {
        let ivars = self.ivars();
        let id = ivars.id.borrow().clone().unwrap_or_default();
        let course = moving::course(place, &id);
        let goes_on = matches!(course, Course::Runs(_) | Course::Waits);
        let before = ivars.course.replace(course);
        let is_new = std::mem::discriminant(&before) != std::mem::discriminant(&*ivars.course.borrow());
        if ivars.bar.borrow().is_none() {
            self.draw();
        } else {
            self.show(None);
        }
        if is_new {
            let words = self.words();
            ide_ui_common::panel::announce(self.mtm(), &words);
        }
        if goes_on {
            self.look_soon();
        }
    }

    /// Builds what the step shows.
    fn draw(&self) {
        let ivars = self.ivars();
        let Some(fields) = ivars.fields.get() else { return };
        for view in &fields.body.arrangedSubviews() {
            view.removeFromSuperview();
        }
        ivars.choices.borrow_mut().clear();
        *ivars.bar.borrow_mut() = None;
        let step = ivars.step.get();
        fields.heading.setStringValue(&ns(step.title()));
        let views = match step {
            Step::Target => self.targets(),
            Step::Losses => self.losses(),
            Step::Projects => self.projects(),
            Step::Progress => self.progress(),
        };
        for view in &views {
            fields.body.addArrangedSubview(view);
        }
        scale::follow(&fields.body);
        self.show(None);
        fields.window.recalculateKeyViewLoop();
    }

    fn note(&self, words: &str) -> Retained<NSView> {
        form::note_field(self.mtm(), words, WIDTH).into_super().into_super()
    }

    fn targets(&self) -> Vec<Retained<NSView>> {
        let mtm = self.mtm();
        let ivars = self.ivars();
        let names = ivars.plan.targets.iter().map(|target| target.name.clone());
        let popup = form::popup(mtm, (self, sel!(ideMovingTarget:)), names, ivars.target.get());
        set_label(&popup, Some(t("Neuer Server")));
        let grid = frame::grid(mtm);
        frame::add_line(&grid, t("Bisher"), &form::value(mtm, &ivars.plan.from_name));
        frame::add_line(&grid, t("Neuer Server"), &popup);
        let mut views = vec![
            self.note(t(
                "Es arbeitet immer nur eine Zentrale. Während des Umzugs hält sie an, bis sie auf dem neuen Server beginnt.",
            )),
            grid.into_super(),
        ];
        views.extend(self.target().map(|target| self.note(&moving::advice(target))));
        views
    }

    fn losses(&self) -> Vec<Retained<NSView>> {
        let mtm = self.mtm();
        let Some(target) = self.target() else { return Vec::new() };
        let mut views = Vec::new();
        for (heading, lines) in moving::losses(&self.ivars().plan, target) {
            let title = build::wrapping(mtm, heading);
            title.setFont(Some(&NSFont::boldSystemFontOfSize(style::BODY)));
            let text = self.note(&lines.join("\n"));
            views.push(build::column(mtm, space::XS, &[&title, &text]).into_super());
        }
        views
    }

    fn projects(&self) -> Vec<Retained<NSView>> {
        let mtm = self.mtm();
        let ivars = self.ivars();
        let Some(target) = self.target() else { return Vec::new() };
        let chosen = ivars.chosen.borrow();
        let choices: Vec<_> = (target.projects.iter())
            .map(|project| {
                let choice = build::checkbox(mtm, &project.name);
                choice.setState(isize::from(chosen.contains(&project.project)));
                ide_ui_common::util::set_action(&choice, self, sel!(ideMovingProject:));
                (project.project.clone(), choice)
            })
            .collect();
        drop(chosen);
        let mut views = vec![self.note(&target.named().say(
            t("Welche Projekte auf diesem Mac sieht die Zentrale? Ohne Auswahl keines. Du kannst das hier jederzeit ändern."),
            |name| {
                tf(
                    "Welche Projekte auf {} sieht die Zentrale? Ohne Auswahl keines. Du kannst das dort jederzeit ändern.",
                    &[name],
                )
            },
        ))];
        if choices.is_empty() {
            views.push(self.note(&no_project(&target.named())));
        } else {
            let buttons: Vec<&NSView> = choices.iter().map(|(_, choice)| &***choice as &NSView).collect();
            views.push(super::connect::scrolling(mtm, &buttons, TALLEST));
        }
        *ivars.choices.borrow_mut() = choices;
        views
    }

    fn note_choices(&self) {
        let choices = self.ivars().choices.borrow();
        let chosen = choices.iter().filter(|(_, choice)| choice.state() != 0);
        *self.ivars().chosen.borrow_mut() = chosen.map(|(project, _)| project.clone()).collect();
    }

    fn progress(&self) -> Vec<Retained<NSView>> {
        let mtm = self.mtm();
        let bar = build::progress_bar(mtm);
        build::fixed_width(&bar, WIDTH);
        bar.setAccessibilityLabel(Some(&ns(t("Umzug der Zentrale"))));
        let words = form::note_field(mtm, &self.words(), WIDTH);
        let views = vec![bar.clone().into_super(), words.clone().into_super().into_super()];
        *self.ivars().bar.borrow_mut() = Some(Bar { bar, words });
        views
    }

    /// How it stands.
    fn words(&self) -> String {
        let from = self.ivars().plan.from_named();
        let to = self
            .target()
            .map_or_else(|| Named::Server(String::new()), Target::named);
        match &*self.ivars().course.borrow() {
            Course::Runs(None) => from.say(t("Die Zentrale kommt auf diesem Mac zur Ruhe …"), |name| {
                tf("Die Zentrale kommt auf {} zur Ruhe …", &[name])
            }),
            Course::Runs(Some(share)) => {
                let share = format!("{:.0}", (share * 100.0).floor());
                let on_the_mac = tf("Zu {} % auf diesem Mac angekommen und geprüft", &[&share]);
                to.say(&on_the_mac, |name| {
                    tf("Zu {} % auf {} angekommen und geprüft", &[&share, name])
                })
            }
            Course::Broken(_) => from.say(
                t("Der Umzug ist unterbrochen. Setze ihn fort oder kehre auf diesen Mac zurück. Bis dahin arbeitet keine Zentrale."),
                |name| {
                    tf(
                        "Der Umzug ist unterbrochen. Setze ihn fort oder kehre auf {} zurück. Bis dahin arbeitet keine Zentrale.",
                        &[name],
                    )
                },
            ),
            Course::Waits => format!(
                "{} {}",
                moving::on_its_way(&from, &to),
                t("Du musst nichts mehr tun.")
            ),
            Course::Done => to.say(t("Die Zentrale arbeitet jetzt auf diesem Mac."), |name| {
                tf("Die Zentrale arbeitet jetzt auf {}.", &[name])
            }),
            Course::Over => t("Der Umzug wurde abgebrochen.").to_owned(),
        }
    }

    /// Shows the buttons and the progress as they are now, with what is wrong.
    fn show(&self, problem: Option<&str>) {
        let ivars = self.ivars();
        let Some(fields) = ivars.fields.get() else { return };
        let (step, asks) = (ivars.step.get(), ivars.asks.get());
        let course = ivars.course.borrow().clone();
        let in_course = |is: bool| step == Step::Progress && is;
        let broken = match &course {
            Course::Broken(why) if step == Step::Progress => Some(why.as_str()),
            _ => None,
        };
        let has_left = in_course(matches!(course, Course::Waits | Course::Done | Course::Over));
        let next = match step {
            Step::Target | Step::Losses => t("Weiter"),
            Step::Projects if ivars.plan.begun.is_none() => t("Umziehen"),
            Step::Progress if has_left => t("Fertig"),
            Step::Projects | Step::Progress => t("Fortsetzen"),
        };
        fields.next.setTitle(&ns(next));
        fields.next.setHidden(in_course(matches!(course, Course::Runs(_))));
        fields.next.setEnabled(!asks);
        let is_back = step.back().is_some() && ivars.plan.begun.is_none();
        fields.back.setHidden(!is_back);
        fields.back.setEnabled(!asks);
        let cancel = if broken.is_some() {
            t("Zurückkehren")
        } else {
            t("Abbrechen")
        };
        fields.cancel.setTitle(&ns(cancel));
        fields.cancel.setHidden(has_left);
        for (_, choice) in ivars.choices.borrow().iter() {
            choice.setEnabled(!asks);
        }
        if let Some(Bar { bar, words }) = &*ivars.bar.borrow() {
            words.setStringValue(&ns(&self.words()));
            bar.setHidden(!matches!(course, Course::Runs(_)));
            let share = match course {
                Course::Runs(share) => share,
                _ => None,
            };
            bar.setIndeterminate(share.is_none());
            bar.setDoubleValue(share.unwrap_or_default() * 100.0);
            build::spin(bar, matches!(course, Course::Runs(None)));
        }
        build::spin(&fields.spinner, asks);
        let problem = problem.or(broken);
        fields.problem.setStringValue(&ns(problem.unwrap_or_default()));
        fields.problem.setHidden(problem.is_none());
        frame::fit(&fields.window, &fields.content);
        if let Some(why) = problem {
            ide_ui_common::panel::announce(self.mtm(), why);
        }
    }
}

impl Fields {
    fn new(sheet: &MovingSheet) -> Fields {
        let mtm = sheet.mtm();
        let heading = build::wrapping(mtm, Step::Target.title());
        heading.setFont(Some(&NSFont::boldSystemFontOfSize(style::PAGE_HEADING)));
        let body = build::column(mtm, space::SECTION, &[]);
        let problem = form::problem(mtm);
        problem.setPreferredMaxLayoutWidth(WIDTH);
        let spinner = build::spinner(mtm, NSControlSize::Small);
        let cancel = build::button(mtm, t("Abbrechen"), sheet, sel!(ideMovingCancel:));
        cancel.setKeyEquivalent(&ns("\u{1b}"));
        let back = build::button(mtm, t("Zurück"), sheet, sel!(ideMovingBack:));
        let next = build::button(mtm, t("Weiter"), sheet, sel!(ideMovingNext:));
        next.setKeyEquivalent(&ns("\r"));
        let buttons = build::row(mtm, space::M, &[&cancel, &build::spacer(mtm), &spinner, &back, &next]);
        build::fixed_width(&buttons, WIDTH);
        let content = build::column(mtm, space::SECTION, &[&heading, &body, &problem, &buttons]);
        content.setEdgeInsets(build::even_insets(INSET));
        build::fixed_width(&content, WIDTH + 2.0 * INSET);
        let window = frame::window(mtm);
        window.setTitle(&ns(Step::Target.title()));
        window.setContentView(Some(&content));
        scale::follow(&content);
        Fields {
            window,
            content,
            heading,
            body,
            problem,
            spinner,
            cancel,
            back,
            next,
        }
    }
}
