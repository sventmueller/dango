//! An overlay over an agent tab as it stands: which one it is, its frame with the list and the buttons, and what a tab
//! keeps of its overlays. What each one shows and does is `dialogs`'s.

pub(crate) mod frame;
pub(crate) mod lines;
pub(crate) mod listing;

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use ide_session::manage::model::Aside;
use splat_i18n::t;

use frame::Frame;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Dialog {
    /// `/status`.
    Status,
    /// `/export`.
    Export,
    /// `/mcp`.
    Mcp,
    /// `/permissions`.
    Permissions,
    /// `/hooks`.
    Hooks,
    /// `/memory`.
    Memory,
    /// `/config`, `/settings` and `/output-style`.
    Config,
    /// `/skills`.
    Skills,
    /// `/plugins` and `/plugin`.
    Plugins,
    /// `/logout` and `/login`.
    Account,
    /// `/bug` and `/feedback`.
    Feedback,
    /// `/btw`, with the question typed after it.
    Aside(String),
    /// `/resume`.
    Resume,
    /// `/review`.
    Review,
    /// `/goal`.
    Goal,
    /// `/apps`.
    Apps,
    /// `/experimental`.
    Features,
}

impl Dialog {
    /// The command that opens it, without the slash.
    pub(crate) fn command(&self) -> &'static str {
        match self {
            Dialog::Status => "status",
            Dialog::Export => "export",
            Dialog::Mcp => "mcp",
            Dialog::Permissions => "permissions",
            Dialog::Hooks => "hooks",
            Dialog::Memory => "memory",
            Dialog::Config => "config",
            Dialog::Skills => "skills",
            Dialog::Plugins => "plugins",
            Dialog::Account => "logout",
            Dialog::Feedback => "bug",
            Dialog::Aside(_) => "btw",
            Dialog::Resume => "resume",
            Dialog::Review => "review",
            Dialog::Goal => "goal",
            Dialog::Apps => "apps",
            Dialog::Features => "experimental",
        }
    }

    pub(crate) fn title(&self) -> &'static str {
        match self {
            Dialog::Status => t("Status"),
            Dialog::Export => t("Unterhaltung exportieren"),
            Dialog::Mcp => t("MCP-Server"),
            Dialog::Permissions => t("Berechtigungen"),
            Dialog::Hooks => t("Hooks"),
            Dialog::Memory => t("Gedächtnis und Anweisungen"),
            Dialog::Config => t("Einstellungen des Agenten"),
            Dialog::Skills => t("Skills"),
            Dialog::Plugins => t("Plugins"),
            Dialog::Account => t("Konto"),
            Dialog::Feedback => t("Fehler melden"),
            Dialog::Aside(_) => t("Frage nebenbei"),
            Dialog::Resume => t("Sitzung fortsetzen"),
            Dialog::Review => t("Review"),
            Dialog::Goal => t("Ziel"),
            Dialog::Apps => t("Apps"),
            Dialog::Features => t("Experimentelle Funktionen"),
        }
    }

    /// The symbol before its title.
    pub(crate) fn symbol(&self) -> &'static str {
        match self {
            Dialog::Status => "info.circle",
            Dialog::Export => "square.and.arrow.up",
            Dialog::Mcp => "server.rack",
            Dialog::Permissions => "lock.shield",
            Dialog::Hooks => "link",
            Dialog::Memory => "brain",
            Dialog::Config => "gearshape",
            Dialog::Skills => "wand.and.stars",
            Dialog::Plugins => "puzzlepiece.extension",
            Dialog::Account => "person.crop.circle",
            Dialog::Feedback => "ladybug",
            Dialog::Aside(_) => "bubble.left.and.text.bubble.right",
            Dialog::Resume => "clock.arrow.circlepath",
            Dialog::Review => "checkmark.bubble",
            Dialog::Goal => "target",
            Dialog::Apps => "square.grid.2x2",
            Dialog::Features => "flask",
        }
    }
}

/// What a button of an overlay does.
pub(crate) type Action<T> = Rc<dyn Fn(&T)>;

/// A field of a form.
pub(crate) struct Field {
    key: &'static str,
    control: objc2::rc::Retained<objc2_app_kit::NSControl>,
    /// What it held before the user typed.
    initial: String,
}

/// An open overlay of a tab.
pub(crate) struct Open<T> {
    pub(crate) dialog: Dialog,
    pub(crate) frame: Frame,
    /// Tells answers for this overlay from answers for one closed before.
    pub(crate) generation: Cell<u64>,
    pub(crate) tab: Weak<T>,
    /// Whether it waits for the session to start, to fill itself then.
    pub(crate) waiting: Cell<bool>,
    /// What each button does, by its tag.
    pub(crate) actions: RefCell<Vec<Action<T>>>,
    /// The form's fields.
    pub(crate) fields: RefCell<Vec<Field>>,
}

impl<T> Open<T> {
    /// Keeps `control`, with what it holds now, as the form's field `key`.
    pub(crate) fn keep_field(&self, key: &'static str, control: &objc2_app_kit::NSControl) {
        self.fields.borrow_mut().push(Field {
            key,
            control: objc2::Message::retain(control),
            initial: control.stringValue().to_string(),
        });
    }

    /// Whether the user typed something into a field that closing the overlay would lose.
    pub(crate) fn holds_input(&self) -> bool {
        self.fields.borrow().iter().any(|field| {
            let object: &objc2::runtime::AnyObject = &field.control;
            object.downcast_ref::<objc2_app_kit::NSTextField>().is_some()
                && field.control.stringValue().to_string() != field.initial
        })
    }

    /// The text of the form's field `key`, trimmed; empty when there is none.
    pub(crate) fn text(&self, key: &str) -> String {
        self.fields
            .borrow()
            .iter()
            .find(|field| field.key == key)
            .map(|field| field.control.stringValue().to_string().trim().to_string())
            .unwrap_or_default()
    }

    /// Moves the keyboard focus to the form's field `key`.
    pub(crate) fn focus(&self, key: &str) {
        let fields = self.fields.borrow();
        let field = fields.iter().find(|field| field.key == key);
        if let Some((control, window)) = field.and_then(|f| Some((&f.control, f.control.window()?))) {
            window.makeFirstResponder(Some(control));
        }
    }

    /// The index chosen in the form's pop-up `key`.
    pub(crate) fn chosen(&self, key: &str) -> Option<usize> {
        let fields = self.fields.borrow();
        let field = fields.iter().find(|field| field.key == key)?;
        let object: &objc2::runtime::AnyObject = &field.control;
        let popup = object.downcast_ref::<objc2_app_kit::NSPopUpButton>()?;
        usize::try_from(popup.indexOfSelectedItem()).ok()
    }

    /// Forgets the form's fields, before the overlay shows other rows.
    pub(crate) fn clear_fields(&self) {
        self.fields.borrow_mut().clear();
    }

    /// Keeps `act` for a button; the tag to give it.
    pub(crate) fn action(&self, act: impl Fn(&T) + 'static) -> isize {
        let mut actions = self.actions.borrow_mut();
        actions.push(Rc::new(act));
        isize::try_from(actions.len() - 1).unwrap_or(-1)
    }
}

/// A tab's overlays: the one open over it, how many it opened, which tells an answer for the open one from one for an
/// earlier, and the questions asked beside the conversation with `/btw`, which the next one builds on.
pub(crate) struct Overlays<T> {
    pub(crate) open: RefCell<Option<Rc<Open<T>>>>,
    pub(crate) opened: Cell<u64>,
    pub(crate) asides: RefCell<Vec<Aside>>,
}

impl<T> Default for Overlays<T> {
    fn default() -> Overlays<T> {
        Overlays {
            open: RefCell::default(),
            opened: Cell::default(),
            asides: RefCell::default(),
        }
    }
}

impl<T> Overlays<T> {
    pub(crate) fn current(&self) -> Option<Rc<Open<T>>> {
        self.open.borrow().clone()
    }

    /// The questions asked beside the conversation so far, with their answers.
    pub(crate) fn asides(&self) -> Vec<Aside> {
        self.asides.borrow().clone()
    }

    /// Keeps `aside` for the next question beside the conversation.
    pub(crate) fn add_aside(&self, aside: Aside) {
        self.asides.borrow_mut().push(aside);
    }
}
