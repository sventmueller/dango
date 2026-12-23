//! The order screen's form for a draft (E254): its title, description, criteria and course to edit, the files it
//! brings along to read, and starting or discarding it. Edits are kept on the Mac when the user leaves the screen or
//! starts the draft.

use ide_companion::{Action, DraftEdit, OrderAct, OrderView};
use objc2::rc::{Retained, Weak};
use objc2::runtime::ProtocolObject;
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSIndexPath, NSInteger};
use objc2_ui_kit::{
    NSIndexPathUIKitAdditions, UIBackgroundConfiguration, UIButton, UIButtonConfiguration,
    UIButtonConfigurationCornerStyle, UIButtonConfigurationSize, UIColor, UIContentSizeCategoryAdjusting,
    UIControlEvents, UIEdgeInsets, UILayoutConstraintAxis, UIListContentConfiguration, UIReturnKeyType,
    UISegmentedControl, UIStackViewAlignment, UISwipeActionsConfiguration, UITableView, UITableViewCell,
    UITableViewScrollPosition, UITextField, UITextFieldViewMode, UITextView, UIView, UIViewController,
};
use splat_i18n::{t, tf};

use super::OrderController;
use super::cells::holding;
use crate::appearance::{cell, ns, symbol};
use crate::order_model::{Part, cleaned, unsaved};
use crate::ui_helpers::action;
use crate::view_kit::{Text, activate, label, stack, symbol as image_view};
use crate::{remote, screen};

/// The tag of a row's text field, so adding a criterion can focus it.
const FIELD: NSInteger = 1;
/// The tag of the description's placeholder.
const PLACEHOLDER: NSInteger = 2;

/// What the footer of `part` says for the draft in `view`.
pub(super) fn footer(part: Part, view: &OrderView) -> Option<String> {
    match part {
        Part::DraftCourse => Some(
            t("Mit Planung schreibt ein Planer aus deiner Beschreibung Spezifikation und Kriterien, die du freigibst. Direkt baut der Builder nach deinen Kriterien.")
                .to_owned(),
        ),
        Part::DraftFiles => Some(t("Anhänge änderst du am Mac.").to_owned()),
        Part::DraftStart => {
            let mut lines = view.draft.as_ref().map(|d| d.messages.clone()).unwrap_or_default();
            lines.push(t("Änderungen werden gesichert, wenn du zurückgehst.").to_owned());
            Some(lines.join("\n"))
        }
        _ => None,
    }
}

impl OrderController {
    pub(super) fn draft_rows(&self, part: Part, view: &OrderView) -> usize {
        match part {
            Part::DraftCriteria => self.ivars().form.borrow().as_ref().map_or(0, |f| f.criteria.len()) + 1,
            Part::DraftFiles => view.draft.as_ref().map_or(0, |d| d.files.len()),
            Part::DraftTitle | Part::DraftDescription | Part::DraftCourse | Part::DraftStart | Part::DraftDiscard => 1,
            _ => 0,
        }
    }

    pub(super) fn draft_cell(
        &self,
        table: &UITableView,
        view: &OrderView,
        part: Part,
        row: usize,
    ) -> Retained<UITableViewCell> {
        let mtm = self.mtm();
        let form = self.ivars().form.borrow().clone().unwrap_or_default();
        let busy = self.ivars().busy.get();
        match part {
            Part::DraftTitle => title_cell(self, &form.title, busy),
            Part::DraftDescription => description_cell(self, &form.description, busy),
            Part::DraftCriteria => match form.criteria.get(row) {
                Some(text) => criterion_cell(self, row, text, busy),
                None => add_cell(table, busy, mtm),
            },
            Part::DraftCourse => course_cell(self, form.planned, busy),
            Part::DraftFiles => match view.draft.as_ref().and_then(|d| d.files.get(row)) {
                Some(name) => file_cell(table, name, mtm),
                None => UITableViewCell::new(mtm),
            },
            Part::DraftStart => self.start_cell(),
            Part::DraftDiscard => discard_cell(table, busy, mtm),
            _ => UITableViewCell::new(mtm),
        }
    }

    pub(super) fn draft_highlights(&self, part: Part, path: &NSIndexPath) -> bool {
        let busy = self.ivars().busy.get();
        match part {
            Part::DraftCriteria => !busy && self.is_add_row(path),
            Part::DraftDiscard => !busy,
            _ => false,
        }
    }

    fn is_add_row(&self, path: &NSIndexPath) -> bool {
        let count = self.ivars().form.borrow().as_ref().map_or(0, |f| f.criteria.len());
        usize::try_from(path.row()).is_ok_and(|row| row == count)
    }

    pub(super) fn draft_selected(&self, part: Part, row: usize, view: &OrderView) {
        match part {
            Part::DraftCriteria => {
                let count = self.ivars().form.borrow().as_ref().map_or(0, |f| f.criteria.len());
                if row == count {
                    self.add_criterion();
                }
            }
            Part::DraftDiscard => self.confirm_discard(view),
            _ => {}
        }
    }

    pub(super) fn draft_swipes(&self, path: &NSIndexPath) -> Option<Retained<UISwipeActionsConfiguration>> {
        if self.part(path.section()) != Some(Part::DraftCriteria) || self.is_add_row(path) || self.ivars().busy.get() {
            return None;
        }
        let row = usize::try_from(path.row()).ok()?;
        let weak = Weak::from(self);
        let remove = screen::swipe(
            self.mtm(),
            t("Entfernen"),
            "trash",
            &UIColor::systemRedColor(),
            move || {
                if let Some(this) = weak.load() {
                    this.remove_criterion(row);
                }
            },
        );
        screen::swipes(self.mtm(), &[remove])
    }

    /// Changes the form with `f` and enables the start button to match.
    fn edit(&self, f: impl FnOnce(&mut DraftEdit)) {
        if let Some(form) = self.ivars().form.borrow_mut().as_mut() {
            f(form);
        }
        let button = self.ivars().start.borrow().as_ref().and_then(Weak::load);
        if let Some(button) = button {
            button.setEnabled(self.can_start());
        }
    }

    /// Whether starting is worth trying: the Mac says it can start, or the user changed what it read.
    fn can_start(&self) -> bool {
        let view = self.ivars().view.borrow();
        let Some(view) = view.as_ref() else { return false };
        let startable = view.draft.as_ref().is_some_and(|d| d.startable);
        let edited = self.ivars().form.borrow().as_ref().is_some_and(|f| unsaved(f, view));
        !self.ivars().busy.get() && (startable || edited)
    }

    pub(super) fn description_changed(&self, text: &UITextView) {
        let typed = text.text().to_string();
        if let Some(placeholder) = text.viewWithTag(PLACEHOLDER) {
            placeholder.setHidden(!typed.is_empty());
        }
        self.edit(|form| form.description = typed);
        if let Some(table) = self.tableView() {
            table.beginUpdates();
            table.endUpdates();
        }
    }

    fn criteria_section(&self) -> Option<NSInteger> {
        let index = self
            .ivars()
            .parts
            .borrow()
            .iter()
            .position(|p| *p == Part::DraftCriteria)?;
        NSInteger::try_from(index).ok()
    }

    /// Adds an empty criterion and puts the keyboard in it; an empty one is dropped on saving.
    fn add_criterion(&self) {
        let row = {
            let mut form = self.ivars().form.borrow_mut();
            let Some(form) = form.as_mut() else { return };
            form.criteria.push(String::new());
            form.criteria.len() - 1
        };
        let (Some(table), Some(section), Ok(row)) =
            (self.tableView(), self.criteria_section(), NSInteger::try_from(row))
        else {
            return;
        };
        table.reloadData();
        let path = NSIndexPath::indexPathForRow_inSection(row, section);
        table.scrollToRowAtIndexPath_atScrollPosition_animated(&path, UITableViewScrollPosition::None, false);
        table.layoutIfNeeded();
        if let Some(field) = table
            .cellForRowAtIndexPath(&path)
            .and_then(|c| c.contentView().viewWithTag(FIELD))
        {
            field.becomeFirstResponder();
        }
    }

    fn remove_criterion(&self, row: usize) {
        self.edit(|form| {
            if row < form.criteria.len() {
                form.criteria.remove(row);
            }
        });
        if let Some(table) = self.tableView() {
            table.reloadData();
        }
    }

    fn start_cell(&self) -> Retained<UITableViewCell> {
        let mtm = self.mtm();
        let config = UIButtonConfiguration::filledButtonConfiguration(mtm);
        config.setTitle(Some(&ns(t("Starten"))));
        config.setButtonSize(UIButtonConfigurationSize::Large);
        config.setCornerStyle(UIButtonConfigurationCornerStyle::Capsule);
        let tap = action(self, |this: &Self| this.start_draft());
        let button = UIButton::buttonWithConfiguration_primaryAction(&config, Some(&tap));
        button.setEnabled(self.can_start());
        *self.ivars().start.borrow_mut() = Some(Weak::from(&*button));
        let cell = holding(&button, mtm);
        cell.setBackgroundConfiguration(Some(&UIBackgroundConfiguration::clearConfiguration(mtm)));
        cell
    }

    /// Keeps the draft as edited and starts it; the order it becomes appears in the workspace's list.
    fn start_draft(&self) {
        let Some(edit) = self.ivars().form.borrow().as_ref().map(cleaned) else {
            return;
        };
        self.end_editing();
        self.send_then(OrderAct::StartDraft(edit), finished);
    }

    fn confirm_discard(&self, view: &OrderView) {
        let title = self
            .ivars()
            .form
            .borrow()
            .as_ref()
            .map(|f| f.title.trim().to_owned())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| view.title.clone());
        let weak = Weak::from(self);
        let me: &UIViewController = self.as_super().as_super();
        screen::confirm(
            me,
            &tf("Entwurf „{}“ verwerfen?", &[&title]),
            t("Beschreibung, Kriterien und die mitgebrachten Kopien von Dateien gehen verloren."),
            t("Verwerfen"),
            true,
            move || {
                if let Some(this) = weak.load() {
                    this.end_editing();
                    this.send_then(OrderAct::Delete, finished);
                }
            },
        );
    }

    fn end_editing(&self) {
        if let Some(view) = self.view() {
            view.endEditing(true);
        }
    }

    /// Keeps unsaved edits on the Mac as the user leaves the screen, telling over the screen in front if it refuses.
    pub(super) fn save_on_leaving(&self) {
        if self.ivars().busy.get() {
            return;
        }
        let edit = {
            let view = self.ivars().view.borrow();
            let form = self.ivars().form.borrow();
            match (form.as_ref(), view.as_ref()) {
                (Some(form), Some(view)) if unsaved(form, view) => cleaned(form),
                _ => return,
            }
        };
        let Some(navigation) = self.navigationController() else {
            return;
        };
        let action = Action::Order {
            session: self.ivars().session.clone(),
            act: OrderAct::EditDraft(edit),
        };
        remote::act(self.mtm(), action, self.ivars().demo, move |_, done| {
            if let (Err(why), Some(top)) = (done, navigation.topViewController()) {
                crate::ui_helpers::alert(&top, t("Entwurf nicht gesichert"), &why);
            }
        });
    }
}

/// Leaves the screen once the Mac started or discarded the draft, whose session is gone then; reads it again else.
fn finished(this: &OrderController, done: bool) {
    if !done {
        this.load();
        return;
    }
    *this.ivars().form.borrow_mut() = None;
    match this.navigationController() {
        Some(navigation) => {
            let _ = navigation.popViewControllerAnimated(true);
        }
        None => this.load(),
    }
}

/// A borderless one-line field showing `text`, `placeholder` while empty; Return puts the keyboard away.
fn field(owner: &OrderController, text: &str, placeholder: &str, busy: bool) -> Retained<UITextField> {
    let field = UITextField::new(owner.mtm());
    field.setPlaceholder(Some(&ns(placeholder)));
    field.setText(Some(&ns(text)));
    field.setFont(Some(&Text::Body.font()));
    field.setAdjustsFontForContentSizeCategory(true);
    field.setClearButtonMode(UITextFieldViewMode::WhileEditing);
    field.setEnabled(!busy);
    field.setTag(FIELD);
    crate::ui_helpers::set_traits(&*field, &[(objc2::sel!(setReturnKeyType:), UIReturnKeyType::Done.0)]);
    field.addAction_forControlEvents(
        &action(owner, |_: &OrderController| {}),
        UIControlEvents::EditingDidEndOnExit,
    );
    field
}

/// Calls `f` with the field's text whenever the user changes it.
fn on_change(owner: &OrderController, field: &UITextField, f: impl Fn(&OrderController, String) + 'static) {
    let weak = Weak::from(field);
    let typed = action(owner, move |owner: &OrderController| {
        if let Some(field) = weak.load() {
            f(owner, field.text().map(|t| t.to_string()).unwrap_or_default());
        }
    });
    field.addAction_forControlEvents(&typed, UIControlEvents::EditingChanged);
}

fn title_cell(owner: &OrderController, text: &str, busy: bool) -> Retained<UITableViewCell> {
    let field = field(owner, text, t("Titel"), busy);
    on_change(owner, &field, |owner, typed| owner.edit(|form| form.title = typed));
    holding(&field, owner.mtm())
}

fn criterion_cell(owner: &OrderController, row: usize, text: &str, busy: bool) -> Retained<UITableViewCell> {
    let mtm = owner.mtm();
    let field = field(owner, text, t("Woran erkennst du, dass es fertig ist?"), busy);
    on_change(owner, &field, move |owner, typed| {
        owner.edit(|form| {
            if let Some(criterion) = form.criteria.get_mut(row) {
                *criterion = typed;
            }
        });
    });
    let icon = image_view(mtm, "checklist", &UIColor::secondaryLabelColor(), Text::Body);
    let row = stack(
        mtm,
        &[&icon, &field],
        UILayoutConstraintAxis::Horizontal,
        12.0,
        UIStackViewAlignment::Center,
    );
    holding(&row, mtm)
}

/// The description's multi-line field, which grows with its text.
fn description_cell(owner: &OrderController, text: &str, busy: bool) -> Retained<UITableViewCell> {
    let mtm = owner.mtm();
    let view = UITextView::new(mtm);
    view.setText(Some(&ns(text)));
    // SAFETY: the font is a valid object the view retains; the controller owns the table and outlives the view.
    unsafe {
        view.setFont(Some(&Text::Body.font()));
        view.setDelegate(Some(ProtocolObject::from_ref(owner)));
    }
    view.setAdjustsFontForContentSizeCategory(true);
    view.setBackgroundColor(Some(&UIColor::clearColor()));
    view.setScrollEnabled(false);
    view.setEditable(!busy);
    view.setTextContainerInset(UIEdgeInsets {
        top: 0.0,
        left: 0.0,
        bottom: 0.0,
        right: 0.0,
    });
    view.textContainer().setLineFragmentPadding(0.0);
    let placeholder = label(
        mtm,
        t("Beschreibung"),
        &Text::Body.font(),
        &UIColor::placeholderTextColor(),
        1,
    );
    placeholder.setTag(PLACEHOLDER);
    placeholder.setHidden(!text.is_empty());
    placeholder.setTranslatesAutoresizingMaskIntoConstraints(false);
    view.addSubview(&placeholder);
    let frame = view.frameLayoutGuide();
    activate(&[
        placeholder
            .leadingAnchor()
            .constraintEqualToAnchor(&frame.leadingAnchor()),
        placeholder.topAnchor().constraintEqualToAnchor(&frame.topAnchor()),
        view.heightAnchor().constraintGreaterThanOrEqualToConstant(88.0),
    ]);
    let plain: &UIView = view.as_super().as_super();
    holding(plain, mtm)
}

fn course_cell(owner: &OrderController, planned: bool, busy: bool) -> Retained<UITableViewCell> {
    let mtm = owner.mtm();
    let control = UISegmentedControl::new(mtm);
    control.insertSegmentWithTitle_atIndex_animated(Some(&ns(t("Mit Planung"))), 0, false);
    control.insertSegmentWithTitle_atIndex_animated(Some(&ns(t("Direkt"))), 1, false);
    control.setSelectedSegmentIndex(if planned { 0 } else { 1 });
    control.setEnabled(!busy);
    let weak = Weak::from(&*control);
    let chosen = action(owner, move |owner: &OrderController| {
        if let Some(control) = weak.load() {
            let planned = control.selectedSegmentIndex() == 0;
            owner.edit(|form| form.planned = planned);
        }
    });
    control.addAction_forControlEvents(&chosen, UIControlEvents::ValueChanged);
    holding(&control, mtm)
}

fn add_cell(table: &UITableView, busy: bool, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
    let content = UIListContentConfiguration::cellConfiguration(mtm);
    content.setText(Some(&ns(t("Kriterium hinzufügen"))));
    let (text, icon) = if busy {
        (UIColor::tertiaryLabelColor(), UIColor::tertiaryLabelColor())
    } else {
        (UIColor::tintColor(), UIColor::systemGreenColor())
    };
    content.textProperties().setColor(&text);
    symbol(&content, "plus.circle.fill", &icon);
    cell(table, &content, false, mtm)
}

fn file_cell(table: &UITableView, name: &str, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
    let content = UIListContentConfiguration::cellConfiguration(mtm);
    content.setText(Some(&ns(name)));
    symbol(&content, "paperclip", &UIColor::secondaryLabelColor());
    cell(table, &content, false, mtm)
}

fn discard_cell(table: &UITableView, busy: bool, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
    let content = UIListContentConfiguration::cellConfiguration(mtm);
    content.setText(Some(&ns(t("Verwerfen"))));
    let colour = if busy {
        UIColor::tertiaryLabelColor()
    } else {
        UIColor::systemRedColor()
    };
    content.textProperties().setColor(&colour);
    cell(table, &content, false, mtm)
}
