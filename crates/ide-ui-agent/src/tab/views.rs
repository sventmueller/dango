//! The views of an agent tab and how they stand: the head, the conversation or what keeps the session from running, and
//! below them the queue, the notes about a reached limit and about trust, the composer and the status line.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use ide_thread::Thread;
use ide_ui_common::util::{activate, auto_layout};
use ide_ui_common::workspace_host::Workspace;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_app_kit::{NSLayoutConstraint, NSView, NSWindow};
use objc2_foundation::{NSNotificationCenter, NSObjectProtocol};
use splat_i18n::t;

use super::State;
use super::identity::Identity;
use super::queue::QueueRows;
use crate::composer::Composer;
use crate::field::{ComposeField, ComposerSetup};
use crate::header::Header;
use crate::limit_note::LimitNote;
use crate::measures::{INPUT_INSET, INPUT_WIDTH};
use crate::overlay::ProblemCard;
use crate::source::Problem;
use crate::status::StatusLine;
use crate::timeline::{Abilities, Timeline};
use crate::trust_note::TrustNote;
use crate::{AgentKey, ui};
use ide_ui_agent_composer::DictatedField;

/// The room on either side of the conversation, which takes the rest of the tab's width.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub const SIDE_MARGIN: f64 = 16.0;
/// The most of the tab's height the pinned requests take before they scroll.
const PINNED_SHARE: f64 = 0.5;
/// How strongly the composer fills the conversation's width up to `INPUT_WIDTH`: above the content's hugging and the
/// holding priority of the window's content, below the sidebar's, so a wide window neither narrows nor moves it.
const FILL_PRIORITY: f32 = 255.0;

pub(crate) struct Views {
    /// Takes the actions of the tab's controls, which hold it weakly.
    target: Retained<AnyObject>,
    root: Retained<NSView>,
    header: Header,
    timeline: Timeline,
    problem: ProblemCard,
    queue: QueueRows,
    limit_note: LimitNote,
    trust_note: TrustNote,
    composer: Composer,
    status: StatusLine,
    /// Hears that the user changed the text size.
    text_size: RefCell<Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>>,
}

impl Drop for Views {
    fn drop(&mut self) {
        if let Some(observer) = self.text_size.take() {
            // SAFETY: An observer this center handed out.
            unsafe { NSNotificationCenter::defaultCenter().removeObserver(observer.as_ref()) };
        }
    }
}

/// What a tab is made with that finds the tab again by its key.
pub(crate) struct Outside {
    /// Takes the actions of the tab's controls.
    pub(crate) target: Retained<AnyObject>,
    /// The view the window shows as the tab, which the others stand in.
    pub(crate) root: Retained<NSView>,
    /// The composer as a dictation sees it.
    pub(crate) dictated: Rc<dyn DictatedField>,
}

impl Views {
    /// The views of the tab `key` in `workspace` on `thread`, not laid out yet; `follows` says whether it shows a
    /// session it did not start.
    pub(crate) fn new(
        workspace: &Workspace,
        agents: &State,
        outside: Outside,
        key: AgentKey,
        identity: &Identity,
        thread: Arc<Thread>,
        follows: bool,
    ) -> Views {
        let mtm = workspace.mtm();
        let Outside { target, root, dictated } = outside;
        let cwd = identity.cwd().to_path_buf();
        let abilities = Abilities::of(identity.agent(), follows);
        let timeline = Timeline::new(mtm, &target, thread, cwd.clone(), abilities, agents.kit());
        let field = ComposeField::build(
            mtm,
            ComposerSetup {
                kit: agents.kit(),
                cwd,
                workspace: Some(workspace.id()),
                return_sends: true,
                placeholder: t("⌘Esc zum Fokussieren oder Verlassen").to_string(),
                outside_as_files: false,
                markdown: false,
            },
            crate::composer::GROWS,
            timeline.inputs().borrow().pictures.clone(),
            ide_ui_agent_composer::host::host().dictation(mtm),
        );
        let composer = Composer::new(mtm, field, &target);
        let mic = composer.field.mic.as_ref();
        let status = StatusLine::new(mtm, key, &agents.context_gauges, mic.map(|mic| &*mic.line), &target);
        if let Some(mic) = mic {
            ide_ui_agent_composer::host::host().dictate_into(mic, &composer.field.text_view, dictated);
        }
        Views {
            root,
            header: Header::new(mtm, &target),
            timeline,
            problem: ProblemCard::new(mtm),
            queue: QueueRows::new(mtm),
            limit_note: LimitNote::new(mtm, &target),
            trust_note: TrustNote::new(mtm, &target),
            composer,
            status,
            text_size: RefCell::new(None),
            target,
        }
    }

    pub(crate) fn target(&self) -> &AnyObject {
        &self.target
    }

    pub(crate) fn header(&self) -> &Header {
        &self.header
    }

    pub(crate) fn timeline(&self) -> &Timeline {
        &self.timeline
    }

    pub(crate) fn composer(&self) -> &Composer {
        &self.composer
    }

    pub(crate) fn status(&self) -> &StatusLine {
        &self.status
    }

    #[cfg(feature = "selftest")]
    pub(crate) fn problem(&self) -> &ProblemCard {
        &self.problem
    }

    #[cfg(feature = "selftest")]
    pub(crate) fn queue(&self) -> &QueueRows {
        &self.queue
    }

    #[cfg(feature = "selftest")]
    pub(crate) fn trust_note(&self) -> &TrustNote {
        &self.trust_note
    }

    /// The view the window shows as the tab.
    pub(crate) fn root(&self) -> Retained<NSView> {
        self.root.clone()
    }

    /// The window the tab stands in, unless it is out of every window.
    pub(crate) fn window(&self) -> Option<Retained<NSWindow>> {
        self.root.window()
    }

    pub(crate) fn is_shown(&self) -> bool {
        self.root.window().is_some_and(|w| crate::in_view::in_front(&w)) && !self.root.isHiddenOrHasHiddenAncestor()
    }

    /// Moves the keyboard focus to the composer, remembering where it was.
    pub(crate) fn take_focus(&self) {
        if let Some(window) = self.root.window() {
            self.composer.take_focus(&window);
        }
    }

    /// Gives the keyboard focus back to where it was before the composer took it.
    pub(crate) fn give_back_focus(&self) {
        if let Some(window) = self.root.window() {
            self.composer.give_back_focus(&window);
        }
    }

    /// Calls `changed` whenever the user changes the text size, until the tab goes.
    pub(crate) fn follow_text_size(&self, changed: impl Fn() + 'static) {
        *self.text_size.borrow_mut() = Some(crate::text_size::follow(changed));
    }

    /// Shows the head, the timeline, the composer and the status line at the text size the user chose.
    pub(crate) fn text_size_changed(&self) {
        self.header.text_size_changed();
        self.timeline.text_size_changed();
        self.composer.text_size_changed();
        self.status.text_size_changed();
        self.limit_note.text_size_changed();
        self.trust_note.text_size_changed();
    }

    /// Shows what keeps the session of `agent` from running, `methods` its ways to sign in, or takes it away; `note`
    /// says whether the composer stands below the note about trust. Without an agent that could start here there is
    /// nothing to write to, so the composer goes.
    pub(crate) fn show_problem(&self, problem: Option<(&Problem, &[ide_thread::AuthMethod])>, agent: &str, note: bool) {
        self.problem.show(&self.target, problem, agent);
        self.trust_note.show(note);
        let blocked = matches!(problem, Some((Problem::Untrusted(_) | Problem::NotFound, _)));
        self.composer.card().setHidden(blocked);
    }

    /// Shows or hides the note about the plan's limit or the thread's hand-over.
    pub(crate) fn show_limit(&self, note: Option<&crate::limit_note::Note>) {
        self.limit_note.show(note);
    }

    /// Says how far the installation of the agent got; whether an overlay shows that.
    pub(crate) fn show_progress(&self, text: &str) -> bool {
        self.problem.show_progress(text)
    }

    /// Shows the messages of `queue` that wait and whether the agent is `compacting`.
    pub(crate) fn show_queue(&self, compacting: bool, queue: &[(usize, String)]) {
        self.queue.show(&self.target, compacting, queue);
    }

    /// Lays the views out, with `first` above all others at the foot.
    pub(crate) fn lay_out(&self, mtm: MainThreadMarker, first: Option<&NSView>) {
        let root: &NSView = &self.root;
        let line = ui::separator(mtm);
        let column = NSView::new(mtm);
        column.setTranslatesAutoresizingMaskIntoConstraints(false);
        let foot: Vec<&NSView> = first
            .into_iter()
            .chain([
                self.timeline.pinned_view() as &NSView,
                self.queue.view() as &NSView,
                &self.composer.field.suggestions.view,
                self.limit_note.view(),
                self.trust_note.view(),
                self.composer.card(),
                &self.status.view,
            ])
            .collect();
        let bottom = ui::column(mtm, 6.0, &foot);
        ui::keep_spacing(&bottom, 6.0);
        for view in [&*self.header.view as &NSView, &line, &column] {
            root.addSubview(view);
        }
        let holder = self.problem.view();
        for view in [self.timeline.view() as &NSView, holder, &bottom] {
            column.addSubview(view);
        }
        auto_layout(&[holder]);
        let scroll = self.timeline.view();
        let constraints: Vec<Retained<NSLayoutConstraint>> = vec![
            self.header.view.topAnchor().constraintEqualToAnchor(&root.topAnchor()),
            self.header
                .view
                .leadingAnchor()
                .constraintEqualToAnchor(&root.leadingAnchor()),
            self.header
                .view
                .trailingAnchor()
                .constraintEqualToAnchor(&root.trailingAnchor()),
            line.topAnchor()
                .constraintEqualToAnchor(&self.header.view.bottomAnchor()),
            line.leadingAnchor().constraintEqualToAnchor(&root.leadingAnchor()),
            line.trailingAnchor().constraintEqualToAnchor(&root.trailingAnchor()),
            column.topAnchor().constraintEqualToAnchor(&line.bottomAnchor()),
            column.bottomAnchor().constraintEqualToAnchor(&root.bottomAnchor()),
            follows(
                column.leadingAnchor().constraintEqualToAnchor(&root.leadingAnchor()),
                SIDE_MARGIN,
            ),
            follows(
                column.trailingAnchor().constraintEqualToAnchor(&root.trailingAnchor()),
                -SIDE_MARGIN,
            ),
            scroll.topAnchor().constraintEqualToAnchor(&column.topAnchor()),
            scroll.leadingAnchor().constraintEqualToAnchor(&column.leadingAnchor()),
            scroll
                .trailingAnchor()
                .constraintEqualToAnchor(&column.trailingAnchor()),
            follows(scroll.bottomAnchor().constraintEqualToAnchor(&bottom.topAnchor()), -6.0),
            self.timeline
                .pinned_view()
                .heightAnchor()
                .constraintLessThanOrEqualToAnchor_multiplier(&column.heightAnchor(), PINNED_SHARE),
            holder.centerXAnchor().constraintEqualToAnchor(&scroll.centerXAnchor()),
            holder.centerYAnchor().constraintEqualToAnchor(&scroll.centerYAnchor()),
            holder
                .widthAnchor()
                .constraintLessThanOrEqualToAnchor(&scroll.widthAnchor()),
        ];
        activate(constraints.into_iter().chain(input_constraints(&bottom, &column)));
    }
}

/// The composer and what stands above and below it at the foot of `column`: as wide as the column but for its inset,
/// at most `INPUT_WIDTH`, in the middle.
fn input_constraints(bottom: &NSView, column: &NSView) -> Vec<Retained<NSLayoutConstraint>> {
    let fill = follows(
        bottom.widthAnchor().constraintEqualToAnchor(&column.widthAnchor()),
        -2.0 * INPUT_INSET,
    );
    fill.setPriority(FILL_PRIORITY);
    vec![
        bottom.centerXAnchor().constraintEqualToAnchor(&column.centerXAnchor()),
        follows(
            bottom
                .leadingAnchor()
                .constraintGreaterThanOrEqualToAnchor(&column.leadingAnchor()),
            INPUT_INSET,
        ),
        follows(
            bottom.widthAnchor().constraintLessThanOrEqualToConstant(INPUT_WIDTH),
            INPUT_WIDTH,
        ),
        fill,
        follows(
            bottom.bottomAnchor().constraintEqualToAnchor(&column.bottomAnchor()),
            -8.0,
        ),
    ]
}

/// `constraint`, kept at `points` at the text size the user chose.
fn follows(constraint: Retained<NSLayoutConstraint>, points: f64) -> Retained<NSLayoutConstraint> {
    ui::keep_length(&constraint, points);
    constraint
}
