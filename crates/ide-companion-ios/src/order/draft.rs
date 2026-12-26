//! The order screen's form for a draft (E254): its title, description, criteria and course to edit, the files it
//! brings along to read, and starting or discarding it. Edits are kept on the Mac when the user leaves the screen or
//! starts the draft.

use ide_companion::{Action, DraftEdit, OrderAct};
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

use super::cells::holding;
use super::{OrderController, count, index};
use crate::appearance::{cell, ns, symbol};
use crate::order_model::Part;
use crate::order_model::state::Order;
use crate::ui_helpers::action;
use crate::view_kit::{Text, activate, label, stack, symbol as image_view};
use crate::{remote, screen};

/// The tag of a row's text field, so adding a criterion can focus it.
const FIELD: NSInteger = 1;
const PLACEHOLDER: NSInteger = 2;

impl OrderController {
    pub(super) fn draft_cell(
        &self,
        table: &UITableView,
        order: &Order,
        part: Part,
        row: usize,
    ) -> Retained<UITableViewCell> {
        let mtm = self.mtm();
        let form = order.form().cloned().unwrap_or_default();
        let busy = order.busy();
        match part {
            Part::DraftTitle => title_cell(self, &form.title, busy),
            Part::DraftDescription => description_cell(self, &form.description, busy),
            Part::DraftCriteria => match form.criteria.get(row) {
                Some(text) => criterion_cell(self, row, text, busy),
                None => add_cell(table, busy, mtm),
            },
            Part::DraftCourse => course_cell(self, form.planned, busy),
            Part::DraftFiles => match (order.view().and_then(|v| v.draft.as_ref())).and_then(|d| d.files.get(row)) {
                Some(name) => file_cell(table, name, mtm),
                None => UITableViewCell::new(mtm),
            },
            Part::DraftStart => self.start_cell(order.can_start()),
            Part::DraftDiscard => discard_cell(table, busy, mtm),
            _ => UITableViewCell::new(mtm),
        }
    }

    pub(super) fn draft_swipes(&self, path: &NSIndexPath) -> Option<Retained<UISwipeActionsConfiguration>> {
        let row = index(path.row());
        if !(self.ivars().order.borrow()).removable(index(path.section()), row) {
            return None;
        }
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
        let ready = {
            let mut order = self.ivars().order.borrow_mut();
            order.edit(f);
            order.can_start()
        };
        let button = self.ivars().start.borrow().as_ref().and_then(Weak::load);
        if let Some(button) = button {
            button.setEnabled(ready);
        }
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

    /// Adds an empty criterion and puts the keyboard in it.
    pub(super) fn add_criterion(&self) {
        let added = {
            let mut order = self.ivars().order.borrow_mut();
            order.add_criterion().zip(order.section_of(Part::DraftCriteria))
        };
        let (Some((row, section)), Some(table)) = (added, self.tableView()) else {
            return;
        };
        table.reloadData();
        let path = NSIndexPath::indexPathForRow_inSection(count(row), count(section));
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
        self.ivars().order.borrow_mut().remove_criterion(row);
        if let Some(table) = self.tableView() {
            table.reloadData();
        }
    }

    fn start_cell(&self, ready: bool) -> Retained<UITableViewCell> {
        let mtm = self.mtm();
        let config = UIButtonConfiguration::filledButtonConfiguration(mtm);
        config.setTitle(Some(&ns(t("Starten"))));
        config.setButtonSize(UIButtonConfigurationSize::Large);
        config.setCornerStyle(UIButtonConfigurationCornerStyle::Capsule);
        let tap = action(self, |this: &Self| this.start_draft());
        let button = UIButton::buttonWithConfiguration_primaryAction(&config, Some(&tap));
        button.setEnabled(ready);
        *self.ivars().start.borrow_mut() = Some(Weak::from(&*button));
        let cell = holding(&button, mtm);
        cell.setBackgroundConfiguration(Some(&UIBackgroundConfiguration::clearConfiguration(mtm)));
        cell
    }

    /// Keeps the draft as edited and starts it; the order it becomes appears in the workspace's list.
    fn start_draft(&self) {
        let Some(act) = self.ivars().order.borrow().start() else {
            return;
        };
        self.end_editing();
        self.send_then(act, finished);
    }

    pub(super) fn confirm_discard(&self, title: &str) {
        let weak = Weak::from(self);
        let me: &UIViewController = self.as_super().as_super();
        screen::confirm(
            me,
            &tf("Entwurf „{}“ verwerfen?", &[title]),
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
        let Some(act) = self.ivars().order.borrow().leaving() else {
            return;
        };
        let Some(navigation) = self.navigationController() else {
            return;
        };
        let action = Action::Order {
            session: self.ivars().session.clone(),
            act,
        };
        remote::act(self.mtm(), action, self.ivars().demo, move |_, done| {
            if let (Err(why), Some(top)) = (done, navigation.topViewController()) {
                crate::ui_helpers::alert(&top, t("Entwurf nicht gesichert"), why.reason());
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
    this.ivars().order.borrow_mut().gone();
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
