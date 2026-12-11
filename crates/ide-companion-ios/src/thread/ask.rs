//! The panel of a question request over the thread, below its navigation bar, as Claude's own app shows one: each
//! question in full, its options as rows that check when picked, a field for an own answer, and buttons to cancel or
//! send the answers.

use std::cell::{Cell, OnceCell, RefCell};
use std::ptr::NonNull;

use block2::RcBlock;
use ide_companion::{Asked, Request};
use objc2::rc::{Retained, Weak};
use objc2::runtime::NSObject;
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::NSObjectProtocol;
use objc2_ui_kit::{
    NSObjectUIAccessibility, UIAction, UIButton, UIButtonConfiguration, UIButtonConfigurationCornerStyle,
    UIButtonConfigurationSize, UIButtonType, UIColor, UIContentSizeCategoryAdjusting, UIControl, UIControlEvents,
    UIFontDescriptorSymbolicTraits, UILayoutConstraintAxis, UIResponder, UIReturnKeyType, UIScrollView,
    UIScrollViewKeyboardDismissMode, UIStackViewAlignment, UIStackViewDistribution, UITextField, UIView,
    UIViewController,
};
use splat_i18n::{t, tf};

use crate::ask_model::Picks;
use crate::kit::{Text, activate, hug, label, stack, symbol};
use crate::look::{guarded, ns};

/// What the user decided in the panel.
pub(super) enum Decided {
    /// The answer to each question in turn.
    Answers(Vec<String>),
    /// The question is declined.
    Cancel,
}

/// The row of an option and its checkmark.
type OptionRow = (Retained<UIControl>, Retained<UIView>);

pub(crate) struct Ivars {
    request: Request,
    picks: RefCell<Picks>,
    /// The option rows of each question with their checkmarks.
    rows: RefCell<Vec<Vec<OptionRow>>>,
    fields: RefCell<Vec<Retained<UITextField>>>,
    send: OnceCell<Retained<UIButton>>,
    /// The buttons that decline the question, which a question the agent cannot decline lacks.
    declines: RefCell<Vec<Retained<UIButton>>>,
    /// The answer is on its way to the Mac, which leaves the panel as it is until the receipt.
    sending: Cell<bool>,
    /// The demo's `-ask` has filled it.
    filled: Cell<bool>,
    decide: Box<dyn Fn(Decided)>,
}

define_class!(
    // SAFETY: UIViewController has no subclassing requirements and `AskController` does not implement Drop.
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionAsk"]
    #[ivars = Ivars]
    pub(crate) struct AskController;

    unsafe impl NSObjectProtocol for AskController {}
);

/// Shows the questions of `request` in a panel over `parent`'s view below its navigation bar, which stays usable;
/// `decide` gets what the user sent or that they cancelled.
pub(super) fn embed(
    parent: &UIViewController,
    request: &Request,
    decide: impl Fn(Decided) + 'static,
) -> Retained<AskController> {
    let mtm = parent.mtm();
    let this = AskController::alloc(mtm).set_ivars(Ivars {
        request: request.clone(),
        picks: RefCell::new(Picks::new(&request.questions)),
        rows: RefCell::new(Vec::new()),
        fields: RefCell::new(Vec::new()),
        send: OnceCell::new(),
        declines: RefCell::new(Vec::new()),
        sending: Cell::new(false),
        filled: Cell::new(false),
        decide: Box::new(decide),
    });
    // SAFETY: `init` calls UIViewController's designated initializer and the ivars are set.
    let this: Retained<AskController> = unsafe { msg_send![super(this), init] };
    this.build(mtm);
    parent.addChildViewController(&this);
    if let (Some(view), Some(into)) = (this.view(), parent.view()) {
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        into.addSubview(&view);
        activate(&[
            view.topAnchor()
                .constraintEqualToAnchor(&into.safeAreaLayoutGuide().topAnchor()),
            view.leadingAnchor().constraintEqualToAnchor(&into.leadingAnchor()),
            view.trailingAnchor().constraintEqualToAnchor(&into.trailingAnchor()),
            view.bottomAnchor().constraintEqualToAnchor(&into.bottomAnchor()),
        ]);
    }
    this.didMoveToParentViewController(Some(parent));
    this
}

impl AskController {
    /// The entry of the request the panel answers.
    pub(super) fn entry(&self) -> u64 {
        self.ivars().request.entry
    }

    /// Shows the answer as on its way to the Mac while `sending`, with every button off, or takes input again.
    pub(super) fn set_sending(&self, sending: bool) {
        if self.ivars().sending.replace(sending) != sending {
            self.refresh();
        }
    }

    /// Takes the panel off its parent.
    pub(super) fn remove(&self) {
        self.willMoveToParentViewController(None);
        if let Some(view) = self.view() {
            view.removeFromSuperview();
        }
        self.removeFromParentViewController();
    }

    fn questions(&self) -> &[Asked] {
        &self.ivars().request.questions
    }

    fn build(&self, mtm: MainThreadMarker) {
        let Some(view) = self.view() else { return };
        view.setBackgroundColor(Some(&UIColor::systemBackgroundColor()));
        let close = UIButton::buttonWithType(UIButtonType::Close, mtm);
        close.addAction_forControlEvents(&self.action(Self::cancel), UIControlEvents::PrimaryActionTriggered);
        close.setAccessibilityLabel(Some(&ns(t("Abbrechen"))), mtm);
        close.setHidden(!self.ivars().request.declinable);
        self.ivars().declines.borrow_mut().push(close.clone());
        hug(&close);
        let content = stack(
            mtm,
            &[],
            UILayoutConstraintAxis::Vertical,
            28.0,
            UIStackViewAlignment::Fill,
        );
        for n in 0..self.questions().len() {
            content.addArrangedSubview(&self.question(mtm, n));
        }
        let scroll = UIScrollView::new(mtm);
        scroll.setKeyboardDismissMode(UIScrollViewKeyboardDismissMode::Interactive);
        scroll.addSubview(&content);
        let buttons = self.buttons(mtm);
        for part in [
            close.as_super().as_super(),
            scroll.as_super(),
            content.as_super(),
            &*buttons,
        ] {
            part.setTranslatesAutoresizingMaskIntoConstraints(false);
        }
        for part in [close.as_super().as_super(), scroll.as_super(), &*buttons] {
            view.addSubview(part);
        }
        let safe = view.safeAreaLayoutGuide();
        let (inside, frame) = (scroll.contentLayoutGuide(), scroll.frameLayoutGuide());
        activate(&[
            close
                .topAnchor()
                .constraintEqualToAnchor_constant(&safe.topAnchor(), 16.0),
            close
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&safe.trailingAnchor(), -16.0),
            scroll
                .topAnchor()
                .constraintEqualToAnchor_constant(&close.bottomAnchor(), 4.0),
            scroll.leadingAnchor().constraintEqualToAnchor(&view.leadingAnchor()),
            scroll.trailingAnchor().constraintEqualToAnchor(&view.trailingAnchor()),
            scroll
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&buttons.topAnchor(), -12.0),
            content.topAnchor().constraintEqualToAnchor(&inside.topAnchor()),
            content
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&inside.bottomAnchor(), -8.0),
            content
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&inside.leadingAnchor(), 20.0),
            content
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&inside.trailingAnchor(), -20.0),
            content
                .widthAnchor()
                .constraintEqualToAnchor_constant(&frame.widthAnchor(), -40.0),
            buttons
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&safe.leadingAnchor(), 20.0),
            buttons
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&safe.trailingAnchor(), -20.0),
            buttons
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&view.keyboardLayoutGuide().topAnchor(), -12.0),
        ]);
        self.refresh();
    }

    /// Question `n`: which of how many and its title, the question in full, its options and the own answer's field.
    fn question(&self, mtm: MainThreadMarker, n: usize) -> Retained<UIView> {
        let questions = self.questions();
        let Some(asked) = questions.get(n) else {
            return UIView::new(mtm);
        };
        let column = stack(
            mtm,
            &[],
            UILayoutConstraintAxis::Vertical,
            12.0,
            UIStackViewAlignment::Fill,
        );
        let mut over: Vec<String> = Vec::new();
        if questions.len() > 1 {
            over.push(tf(
                "Frage {} von {}",
                &[&(n + 1).to_string(), &questions.len().to_string()],
            ));
        }
        over.extend(asked.header.clone());
        if asked.multi {
            over.push(t("Mehrere möglich").to_owned());
        }
        if !over.is_empty() {
            let caption = label(
                mtm,
                &over.join(" · "),
                &Text::Footnote.font(),
                &UIColor::secondaryLabelColor(),
                0,
            );
            column.addArrangedSubview(&caption);
            column.setCustomSpacing_afterView(4.0, &caption);
        }
        let font = Text::Title3.with(UIFontDescriptorSymbolicTraits::TraitBold);
        column.addArrangedSubview(&label(mtm, &asked.question, &font, &UIColor::labelColor(), 0));
        let options = stack(
            mtm,
            &[],
            UILayoutConstraintAxis::Vertical,
            0.0,
            UIStackViewAlignment::Fill,
        );
        let mut rows = Vec::new();
        for (o, offered) in asked.options.iter().enumerate() {
            let (row, check) = self.option(mtm, n, o, &offered.label, offered.description.as_deref());
            options.addArrangedSubview(&row);
            options.addArrangedSubview(&hairline(mtm));
            rows.push((row, check));
        }
        self.ivars().rows.borrow_mut().push(rows);
        options.addArrangedSubview(&self.own_field(mtm, n));
        column.addArrangedSubview(&options);
        column.into_super()
    }

    /// The row of option `o` of question `n`, which picks it on a tap, and its checkmark.
    fn option(
        &self,
        mtm: MainThreadMarker,
        n: usize,
        o: usize,
        title: &str,
        description: Option<&str>,
    ) -> (Retained<UIControl>, Retained<UIView>) {
        let words = stack(
            mtm,
            &[],
            UILayoutConstraintAxis::Vertical,
            2.0,
            UIStackViewAlignment::Fill,
        );
        let bold = Text::Body.with(UIFontDescriptorSymbolicTraits::TraitBold);
        words.addArrangedSubview(&label(mtm, title, &bold, &UIColor::labelColor(), 0));
        if let Some(description) = description.filter(|d| !d.trim().is_empty()) {
            let font = Text::Subheadline.font();
            words.addArrangedSubview(&label(mtm, description, &font, &UIColor::secondaryLabelColor(), 0));
        }
        let check = symbol(mtm, "checkmark", &UIColor::tintColor(), Text::Body).into_super();
        let line = stack(
            mtm,
            &[&words, &check],
            UILayoutConstraintAxis::Horizontal,
            12.0,
            UIStackViewAlignment::Center,
        );
        line.setUserInteractionEnabled(false);
        line.setTranslatesAutoresizingMaskIntoConstraints(false);
        let row = UIControl::new(mtm);
        row.addSubview(&line);
        activate(&[
            line.topAnchor()
                .constraintEqualToAnchor_constant(&row.topAnchor(), 14.0),
            line.bottomAnchor()
                .constraintEqualToAnchor_constant(&row.bottomAnchor(), -14.0),
            line.leadingAnchor().constraintEqualToAnchor(&row.leadingAnchor()),
            line.trailingAnchor().constraintEqualToAnchor(&row.trailingAnchor()),
        ]);
        row.addAction_forControlEvents(
            &self.action(move |this| this.pick(n, o)),
            UIControlEvents::TouchUpInside,
        );
        row.setIsAccessibilityElement(true, mtm);
        let spoken = description.map_or_else(|| title.to_owned(), |d| format!("{title}, {d}"));
        row.setAccessibilityLabel(Some(&ns(&spoken)), mtm);
        (row, check)
    }

    /// The field for an own answer to question `n`, which the options leave out or add to.
    fn own_field(&self, mtm: MainThreadMarker, n: usize) -> Retained<UIView> {
        let field = UITextField::new(mtm);
        field.setPlaceholder(Some(&ns(t("Andere Antwort …"))));
        field.setFont(Some(&Text::Body.font()));
        field.setAdjustsFontForContentSizeCategory(true);
        crate::screen::set_traits(&*field, &[(objc2::sel!(setReturnKeyType:), UIReturnKeyType::Done.0)]);
        field.addAction_forControlEvents(&self.action(move |this| this.typed(n)), UIControlEvents::EditingChanged);
        let done = Weak::from(&*field);
        let leave = RcBlock::new(move |_: NonNull<UIAction>| {
            if let Some(field) = done.load() {
                field.resignFirstResponder();
            }
        });
        // SAFETY: the action copies the block, which holds the field weakly.
        let leave = unsafe { UIAction::actionWithHandler(RcBlock::as_ptr(&leave), mtm) };
        field.addAction_forControlEvents(&leave, UIControlEvents::PrimaryActionTriggered);
        activate(&[field.heightAnchor().constraintGreaterThanOrEqualToConstant(48.0)]);
        self.ivars().fields.borrow_mut().push(field.clone());
        field.into_super().into_super()
    }

    /// Cancelling and sending side by side, each half the width.
    fn buttons(&self, mtm: MainThreadMarker) -> Retained<UIView> {
        let skip = UIButtonConfiguration::plainButtonConfiguration(mtm);
        skip.setBaseForegroundColor(Some(&UIColor::labelColor()));
        let background = skip.background();
        background.setStrokeColor(Some(&UIColor::separatorColor()));
        background.setStrokeWidth(1.0);
        skip.setBackground(&background);
        let several = self.questions().len() > 1;
        let send = UIButtonConfiguration::filledButtonConfiguration(mtm);
        let buttons: Vec<Retained<UIButton>> = [
            (skip, t("Abbrechen"), Self::cancel as fn(&Self)),
            (
                send,
                if several {
                    t("Antworten senden")
                } else {
                    t("Antwort senden")
                },
                Self::submit as fn(&Self),
            ),
        ]
        .into_iter()
        .map(|(config, title, act)| {
            config.setTitle(Some(&ns(title)));
            config.setButtonSize(UIButtonConfigurationSize::Large);
            config.setCornerStyle(UIButtonConfigurationCornerStyle::Capsule);
            let mut insets = config.contentInsets();
            (insets.leading, insets.trailing) = (8.0, 8.0);
            config.setContentInsets(insets);
            UIButton::buttonWithConfiguration_primaryAction(&config, Some(&self.action(act)))
        })
        .collect();
        let _ = self.ivars().send.set(buttons[1].clone());
        buttons[0].setHidden(!self.ivars().request.declinable);
        self.ivars().declines.borrow_mut().push(buttons[0].clone());
        let row = stack(
            mtm,
            &[&buttons[0], &buttons[1]],
            UILayoutConstraintAxis::Horizontal,
            12.0,
            UIStackViewAlignment::Fill,
        );
        row.setDistribution(UIStackViewDistribution::FillEqually);
        row.into_super()
    }

    /// An action that runs `f` with the panel while it exists.
    fn action(&self, f: impl Fn(&Self) + 'static) -> Retained<UIAction> {
        let weak = Weak::from(self);
        let block = RcBlock::new(move |_: NonNull<UIAction>| {
            if let Some(this) = weak.load() {
                guarded((), || f(&this));
            }
        });
        // SAFETY: the action copies the block, which holds the panel weakly.
        unsafe { UIAction::actionWithHandler(RcBlock::as_ptr(&block), self.mtm()) }
    }

    /// Fills the panel once as the demo's `-ask` asks: `pick` checks options, `type` writes the last question's own
    /// answer.
    pub(super) fn fill(&self, how: &str) {
        if self.ivars().filled.replace(true) {
            return;
        }
        match how {
            "pick" => {
                for (n, asked) in self.questions().iter().enumerate() {
                    let last = asked.options.len().saturating_sub(1);
                    let picks = if asked.multi { vec![0, last] } else { vec![0] };
                    for o in picks {
                        self.pick(n, o);
                    }
                }
            }
            "type" => {
                let last = self.ivars().fields.borrow().len().saturating_sub(1);
                let field = self.ivars().fields.borrow().get(last).cloned();
                if let Some(field) = field {
                    field.becomeFirstResponder();
                    field.setText(Some(&ns("Whichever loads fastest")));
                    self.typed(last);
                }
            }
            _ => {}
        }
    }

    fn pick(&self, n: usize, o: usize) {
        self.ivars().picks.borrow_mut().toggle(self.questions(), n, o);
        if let Some(field) = self.ivars().fields.borrow().get(n) {
            let own = self.ivars().picks.borrow().own(n).to_owned();
            if field.text().is_some_and(|text| text.to_string() != own) {
                field.setText(Some(&ns(&own)));
            }
        }
        self.refresh();
    }

    fn typed(&self, n: usize) {
        let text = (self.ivars().fields.borrow().get(n))
            .and_then(|field| field.text())
            .map(|text| text.to_string())
            .unwrap_or_default();
        self.ivars().picks.borrow_mut().type_own(self.questions(), n, &text);
        self.refresh();
    }

    /// Shows which options are picked, and allows sending once every question has an answer and none is on its way.
    fn refresh(&self) {
        let picks = self.ivars().picks.borrow();
        let sending = self.ivars().sending.get();
        for field in self.ivars().fields.borrow().iter() {
            field.setEnabled(!sending);
        }
        for (n, rows) in self.ivars().rows.borrow().iter().enumerate() {
            for (o, (row, check)) in rows.iter().enumerate() {
                row.setEnabled(!sending);
                let picked = picks.picked(n, o);
                check.setAlpha(if picked { 1.0 } else { 0.0 });
                // SAFETY: the traits are constants UIKit exports.
                let traits = unsafe {
                    objc2_ui_kit::UIAccessibilityTraitButton
                        | if picked {
                            objc2_ui_kit::UIAccessibilityTraitSelected
                        } else {
                            0
                        }
                };
                row.setAccessibilityTraits(traits, self.mtm());
            }
        }
        if let Some(send) = self.ivars().send.get() {
            send.setEnabled(!sending && picks.answers(self.questions()).is_some());
            if let Some(config) = send.configuration() {
                config.setShowsActivityIndicator(sending);
                send.setConfiguration(Some(&config));
            }
        }
        for decline in self.ivars().declines.borrow().iter() {
            decline.setEnabled(!sending);
        }
    }

    fn submit(&self) {
        if self.ivars().sending.get() {
            return;
        }
        let answers = self.ivars().picks.borrow().answers(self.questions());
        let Some(answers) = answers else { return };
        (self.ivars().decide)(Decided::Answers(answers));
    }

    fn cancel(&self) {
        if self.ivars().sending.get() || !self.ivars().request.declinable {
            return;
        }
        (self.ivars().decide)(Decided::Cancel);
    }
}

/// A line one pixel high in the separator's colour.
fn hairline(mtm: MainThreadMarker) -> Retained<UIView> {
    let line = UIView::new(mtm);
    line.setBackgroundColor(Some(&UIColor::separatorColor()));
    // SAFETY: reading the scale of the trait collection UIKit holds for the main thread.
    let scale = unsafe { objc2_ui_kit::UITraitCollection::currentTraitCollection().displayScale() }.max(1.0);
    activate(&[line.heightAnchor().constraintEqualToConstant(1.0 / scale)]);
    line
}
