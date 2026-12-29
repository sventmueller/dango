//! The text the user writes, as a building block of its own: a text view that takes attachments by pasting, dragging
//! and an open panel, completes `@` mentions of the project's files, dictates where the app can, and colours Markdown
//! where asked. The agent tab's composer is built on it; a view without an agent takes it with [`ComposeField::new`].

mod attach;
mod attached;
mod chips;
mod colour;
mod complete;
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
mod view;

use std::cell::RefCell;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use ide_thread::Attachment;
use ide_ui_common::paint;
use ide_ui_common::util::{Observation, activate, ns};
use ide_ui_common::workspace_host::WorkspaceId;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAccessibility, NSAutoresizingMaskOptions, NSButton, NSImageSymbolConfiguration, NSLayoutConstraint,
    NSLayoutConstraintOrientation, NSResponder, NSScrollView, NSStackView, NSTextField, NSView, NSWindow,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::suggest::{Item, Suggestions};
use super::{style, ui};
use attached::Attached;
pub use chips::chip_name;
pub use view::{FieldTarget, FieldText};

/// What a compose field tells the view that holds it, which has no agent behind it.
pub trait ComposerOwner {
    /// The text or the attachments changed, by the user or as an attachment arrived.
    fn changed(&self);
    /// ⌘Return, and Return where the field's setup has it send.
    fn submit(&self) {}
}

/// How a compose field behaves.
#[derive(Clone)]
pub struct ComposerSetup {
    /// The project's folder, which decides what lies outside it and where the open panel starts.
    pub cwd: PathBuf,
    /// The kit's state, which holds the picture shown large.
    pub kit: Rc<ide_ui_agent_kit::State>,
    /// The workspace whose files `@` completes; none completes no files.
    pub workspace: Option<WorkspaceId>,
    /// Whether Return submits; otherwise it starts a new line and only ⌘Return submits.
    pub return_sends: bool,
    /// What the empty field says.
    pub placeholder: String,
    /// Whether a file from outside the project stays a file with its path instead of going along as its text.
    pub outside_as_files: bool,
    /// Whether Markdown is coloured while it is typed; the text itself never changes.
    pub markdown: bool,
}

/// What the agent tab's composer learns of its field beyond what a [`ComposerOwner`] does.
pub trait Hooks {
    fn text_changed(&self);
    fn attachments_changed(&self);
    fn submit(&self);
    fn focused(&self, _focused: bool) {}
    /// Esc with no completion open and no dictation running.
    fn escape(&self) {}
    /// Completions the owner offers at `caret`, a byte offset in `text`, before any mention, with the range they
    /// replace.
    fn completions(&self, _text: &str, _caret: usize) -> Option<(Range<usize>, Vec<Item>)> {
        None
    }
    /// The mentions besides files that start with `query`, in lower case.
    fn mention_items(&self, _query: &str) -> Vec<Item> {
        Vec::new()
    }
    /// The name of what is offered to attach with one click, such as the editor's selection.
    fn offer(&self) -> Option<String> {
        None
    }
    fn use_offer(&self) {}
    /// Whether files, pictures and web pages may go along; otherwise a paste or a drop only brings its text.
    fn takes_attachments(&self) -> bool {
        true
    }
}

struct Public(Weak<dyn ComposerOwner>);

impl Hooks for Public {
    fn text_changed(&self) {
        if let Some(owner) = self.0.upgrade() {
            owner.changed();
        }
    }

    fn attachments_changed(&self) {
        self.text_changed();
    }

    fn submit(&self) {
        if let Some(owner) = self.0.upgrade() {
            owner.submit();
        }
    }
}

/// How tall the text view is.
#[derive(Debug, Clone, Copy)]
pub enum Shape {
    /// As tall as its text between `min`, at the default text size, and `max`, then it scrolls; the composer lays
    /// out the parts itself.
    Grows { min: f64, max: f64 },
    /// As tall as the view that holds the field makes it, the parts in a column.
    Fills,
}

/// A text view with its attachments, the list of completions and the microphone.
pub struct ComposeField {
    mtm: MainThreadMarker,
    setup: ComposerSetup,
    shape: Shape,
    pub text_view: Retained<FieldText>,
    pub scroll: Retained<NSScrollView>,
    /// The text, its placeholder and the microphone.
    pub editor: Retained<NSView>,
    placeholder: Retained<NSTextField>,
    pub chips: Retained<NSStackView>,
    pub suggestions: Suggestions,
    column: Option<Retained<NSStackView>>,
    target: Retained<FieldTarget>,
    height: Option<Retained<NSLayoutConstraint>>,
    attached: RefCell<Attached>,
    pictures: ui::Pictures,
    hooks: RefCell<Weak<dyn Hooks>>,
    /// The hooks of a field made by [`ComposeField::new`], which `hooks` points to.
    public: RefCell<Option<Rc<dyn Hooks>>>,
    /// Follows the text size in a field made by [`ComposeField::new`]; the composer does so itself.
    sized: RefCell<Option<Observation>>,
    /// Where the keyboard focus was before the field took it.
    previous_focus: RefCell<Option<objc2::rc::Weak<NSResponder>>>,
    /// The microphone, which dictates into the text view, where the app has dictation.
    pub mic: Option<crate::Dictation>,
    /// The parse the Markdown colours of the text come from.
    colours: RefCell<colour::Colours>,
}

impl ComposeField {
    /// A field that fills the room its holder gives `view()`, telling `owner` what changes.
    pub fn new(mtm: MainThreadMarker, setup: ComposerSetup, owner: Weak<dyn ComposerOwner>) -> Rc<ComposeField> {
        let mic = crate::host::host().dictation(mtm);
        let field = ComposeField::build(mtm, setup, Shape::Fills, ui::Pictures::default(), mic);
        let public: Rc<dyn Hooks> = Rc::new(Public(owner));
        field.set_hooks(Rc::downgrade(&public));
        *field.public.borrow_mut() = Some(public);
        let me = Rc::downgrade(&field);
        *field.sized.borrow_mut() = Some(ide_ui_agent_kit::text_size::watch(mtm, move || {
            if let Some(field) = me.upgrade() {
                field.text_size_changed();
                field.refresh_chips();
            }
        }));
        if let Some(mic) = &field.mic {
            let dictated = crate::dictated::PlainField(field.setup.workspace);
            crate::host::host().dictate_into(mic, &field.text_view, Rc::new(dictated));
        }
        field.set_label(&field.setup.placeholder);
        field
    }

    /// The field before anything listens to it; `pictures` keeps the decoded pictures of its chips.
    pub fn build(
        mtm: MainThreadMarker,
        setup: ComposerSetup,
        shape: Shape,
        pictures: ui::Pictures,
        mic: Option<crate::Dictation>,
    ) -> Rc<ComposeField> {
        Rc::new_cyclic(|me| {
            let target = FieldTarget::new(mtm, me.clone());
            let start = match shape {
                Shape::Grows { min, .. } => min,
                Shape::Fills => style::BODY,
            };
            let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(400.0, start));
            let text_view = view::text_view(mtm, me.clone(), &target, frame);
            let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
            scroll.setDrawsBackground(false);
            scroll.setHasVerticalScroller(true);
            scroll.setAutohidesScrollers(true);
            scroll.setDocumentView(Some(&text_view));
            scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
            let height = match shape {
                Shape::Grows { min, .. } => {
                    let height = scroll.heightAnchor().constraintEqualToConstant(min);
                    height.setActive(true);
                    Some(height)
                }
                Shape::Fills => {
                    fill(&text_view);
                    None
                }
            };
            let placeholder = ui::label(mtm, &setup.placeholder, &style::chat_body(), &paint::placeholder());
            let chips = ui::row(mtm, 4.0, &[]);
            ui::keep_spacing(&chips, 4.0);
            chips.setHidden(true);
            let editor = editor(mtm, &scroll, &placeholder, mic.as_ref());
            let suggestions = Suggestions::new(mtm, &target);
            let column = matches!(shape, Shape::Fills).then(|| {
                editor.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Vertical);
                let column = ui::column(mtm, 8.0, &[&suggestions.view, &chips, &editor]);
                ui::keep_spacing(&column, 8.0);
                column
            });
            let hooks: Weak<dyn Hooks> = Weak::<Public>::new();
            ComposeField {
                mtm,
                setup,
                shape,
                text_view,
                scroll,
                editor,
                placeholder,
                chips,
                suggestions,
                column,
                target,
                height,
                attached: RefCell::default(),
                pictures,
                hooks: RefCell::new(hooks),
                public: RefCell::new(None),
                sized: RefCell::new(None),
                previous_focus: RefCell::new(None),
                mic,
                colours: RefCell::default(),
            }
        })
    }

    pub fn set_hooks(&self, hooks: Weak<dyn Hooks>) {
        *self.hooks.borrow_mut() = hooks;
    }

    pub fn hooks(&self) -> Option<Rc<dyn Hooks>> {
        self.hooks.borrow().upgrade()
    }

    /// The field: the completions, the attachments and the text with its microphone, one below the other.
    pub fn view(&self) -> &NSView {
        self.column.as_deref().map_or(&self.editor, |column| column)
    }

    pub fn text(&self) -> String {
        self.text_view.string().to_string()
    }

    /// Puts `text` into the field, as the user's.
    pub fn set_text(&self, text: &str) {
        self.text_view.setString(&ns(text));
        self.fit();
        self.colour_all();
    }

    pub fn clear(&self) {
        self.set_text("");
    }

    pub fn attachments(&self) -> Vec<Attachment> {
        self.attached.borrow().list().to_vec()
    }

    /// Whether dropped or pasted files and pictures are still being read into the field.
    pub fn arriving(&self) -> bool {
        self.attached.borrow().arrivals() > 0
    }

    /// Makes `list` what goes along with the text.
    pub fn set_attachments(&self, list: Vec<Attachment>) {
        self.replace_attachments(list);
        self.refresh_chips();
    }

    pub fn replace_attachments(&self, list: Vec<Attachment>) {
        self.attached.borrow_mut().replace(list);
    }

    /// Adds `attachments` without showing them yet.
    pub fn push(&self, attachments: impl IntoIterator<Item = Attachment>) {
        self.attached.borrow_mut().attach(attachments);
    }

    /// Takes the attachments off for the message that goes out.
    pub fn take_attachments(&self) -> Vec<Attachment> {
        self.attached.borrow_mut().take()
    }

    /// Whether anything goes along besides the text, or is on its way.
    pub fn has_attachments(&self) -> bool {
        self.attached.borrow().has_any()
    }

    /// Whether the message waits for an attachment on its way; the owner's `submit` then runs once it is there.
    pub fn holds_send(&self) -> bool {
        self.attached.borrow_mut().holds_send()
    }

    pub fn remove(&self, index: usize) {
        self.attached.borrow_mut().remove(index);
        self.attachments_changed();
    }

    fn attachments_changed(&self) {
        self.refresh_chips();
        if let Some(hooks) = self.hooks() {
            hooks.attachments_changed();
        }
    }

    pub fn set_placeholder(&self, text: &str) {
        self.placeholder.setStringValue(&ns(text));
    }

    /// What VoiceOver calls the text.
    pub fn set_label(&self, label: &str) {
        self.text_view.setAccessibilityLabel(Some(&ns(label)));
    }

    /// Follows a change of the text by the user.
    pub fn text_did_change(&self) {
        self.fit();
        self.colour();
        if let Some(hooks) = self.hooks() {
            hooks.text_changed();
        }
        self.update_suggestions(&self.text());
    }

    /// Shows the placeholder when the text is empty and, where the text view grows, fits it to its text.
    pub fn fit(&self) {
        let empty = self.text_view.string().length() == 0;
        self.placeholder.setHidden(!empty);
        let (Shape::Grows { min, max }, Some(constraint)) = (self.shape, &self.height) else {
            return;
        };
        // SAFETY: The field's text view is a TextKit 1 view by choice; its layout manager is only read here.
        let layout = unsafe { self.text_view.layoutManager() };
        // SAFETY: A text view keeps its text container alive as long as it lives.
        let container = unsafe { self.text_view.textContainer() };
        let used = match (layout, container) {
            (Some(layout), Some(container)) => {
                layout.ensureLayoutForTextContainer(&container);
                layout.usedRectForTextContainer(&container).size.height
            }
            _ => min,
        };
        let height = (used + 4.0).clamp(style::chat(min), style::chat(max));
        if (constraint.constant() - height).abs() > 0.5 {
            constraint.setConstant(height);
        }
    }

    /// Takes the text size the user chose for the agent tabs.
    pub fn text_size_changed(&self) {
        self.text_view.setFont(Some(&style::chat_body()));
        self.placeholder.setFont(Some(&style::chat_body()));
        self.suggestions.text_size_changed();
        if let Some(mic) = &self.mic {
            size_mic(mic);
        }
        self.fit();
        self.colour_all();
    }

    /// Moves the keyboard focus into the text.
    pub fn take_focus(&self) {
        if let Some(window) = self.text_view.window() {
            self.take_focus_in(&window);
        }
    }

    /// Moves the keyboard focus in `window` to the text, remembering where it was.
    pub fn take_focus_in(&self, window: &NSWindow) {
        if self.has_focus() {
            return;
        }
        let previous = window.firstResponder().map(|r| objc2::rc::Weak::from(&*r));
        *self.previous_focus.borrow_mut() = previous;
        window.makeFirstResponder(Some(&self.text_view));
    }

    /// Gives the keyboard focus in `window` back to where it was before the field took it.
    pub fn give_back_focus(&self, window: &NSWindow) {
        let previous = self.previous_focus.borrow_mut().take().and_then(|w| w.load());
        window.makeFirstResponder(previous.as_deref());
    }

    pub fn has_focus(&self) -> bool {
        let Some(window) = self.text_view.window() else {
            return false;
        };
        let ours: &AnyObject = &self.text_view;
        window.firstResponder().is_some_and(|responder| {
            let responder: &AnyObject = &responder;
            std::ptr::eq(responder, ours)
        })
    }

    fn focused(&self, focused: bool) {
        if let Some(hooks) = self.hooks() {
            hooks.focused(focused);
        }
    }

    /// The field itself, for an answer that comes back on the main thread.
    fn me(&self) -> Weak<ComposeField> {
        self.target.weak()
    }
}

/// Lets `text` grow with its text and take the width of the scroll view it lies in.
fn fill(text: &FieldText) {
    text.setVerticallyResizable(true);
    text.setHorizontallyResizable(false);
    text.setMaxSize(NSSize::new(f64::MAX, f64::MAX));
    text.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    // SAFETY: A text view keeps its text container alive as long as it lives.
    if let Some(container) = unsafe { text.textContainer() } {
        container.setWidthTracksTextView(true);
    }
    // SAFETY: Asking for the layout manager switches the text view to TextKit 1 for good, which the field is by
    // choice, as the composer's text is.
    let _ = unsafe { text.layoutManager() };
}

/// Shows the microphone and its line at the text size of the agent tabs.
fn size_mic(mic: &crate::Dictation) {
    if let Some(button) = mic.button.downcast_ref::<NSButton>() {
        button.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithPointSize_weight(
            style::chat(ide_ui_common::style::symbol::SMALL),
            ide_ui_common::constant!(objc2_app_kit::NSFontWeightRegular),
        )));
    }
    mic.line.setFont(Some(&style::chat_small()));
}

/// The text in `scroll`, its `placeholder` below it and the microphone beside it.
fn editor(
    mtm: MainThreadMarker,
    scroll: &NSScrollView,
    placeholder: &NSTextField,
    mic: Option<&crate::Dictation>,
) -> Retained<NSView> {
    let editor = NSView::new(mtm);
    editor.setTranslatesAutoresizingMaskIntoConstraints(false);
    // Under the text view, which draws no background, so a click on the placeholder reaches the text.
    editor.addSubview(placeholder);
    editor.addSubview(scroll);
    placeholder.setTranslatesAutoresizingMaskIntoConstraints(false);
    let trailing = match mic {
        Some(mic) => {
            size_mic(mic);
            editor.addSubview(&mic.view);
            mic.view.setTranslatesAutoresizingMaskIntoConstraints(false);
            activate([
                mic.view
                    .trailingAnchor()
                    .constraintLessThanOrEqualToAnchor(&editor.trailingAnchor()),
                mic.view.topAnchor().constraintEqualToAnchor(&editor.topAnchor()),
            ]);
            (mic.view.leadingAnchor(), -6.0)
        }
        None => (editor.trailingAnchor(), 0.0),
    };
    activate([
        scroll.leadingAnchor().constraintEqualToAnchor(&editor.leadingAnchor()),
        scroll.topAnchor().constraintEqualToAnchor(&editor.topAnchor()),
        scroll.bottomAnchor().constraintEqualToAnchor(&editor.bottomAnchor()),
        scroll
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&trailing.0, trailing.1),
        placeholder
            .leadingAnchor()
            .constraintEqualToAnchor(&scroll.leadingAnchor()),
        placeholder
            .topAnchor()
            .constraintEqualToAnchor_constant(&scroll.topAnchor(), 2.0),
        placeholder
            .trailingAnchor()
            .constraintLessThanOrEqualToAnchor(&scroll.trailingAnchor()),
    ]);
    editor
}
