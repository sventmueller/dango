//! The setup above a draft while its project's check commands are not confirmed (E227): the check commands, what the
//! worktrees copy along, the path dependencies they reach, the sandbox level and the agents per role, then the trial
//! run on the base branch and "Einrichtung bestätigen", which only a green trial of the same choices allows.

use std::cell::{Cell, RefCell};

use ide_factory::workflow::GateSandbox;
use ide_ui_common::style::space;
use ide_ui_common::util::ns;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, Message, sel};
use objc2_app_kit::{
    NSButton, NSControlStateValueOn, NSLayoutConstraint, NSPopUpButton, NSStackView, NSTextField, NSView,
};
use objc2_foundation::NSRange;
use splat_i18n::{t, tf};

use super::{DraftTab, NARROWEST, message_color, selected};
use crate::model::settings::gate_sandbox_words;
use crate::model::setup::{Setup, Trial};
use crate::ui;

/// How wide the setup's notes and command fields are at most.
const WIDTH: f64 = 560.0;

pub(super) struct SetupView {
    pub(super) column: Retained<NSStackView>,
    pub(super) commands: Retained<NSStackView>,
    pub(super) copies: Retained<NSStackView>,
    dependencies: Retained<NSTextField>,
    pub(super) services: Retained<NSTextField>,
    pub(super) sandbox: Retained<NSPopUpButton>,
    roles: Retained<NSTextField>,
    trial: Retained<NSTextField>,
    excerpt: Retained<NSTextField>,
    pub(super) try_run: Retained<NSButton>,
    pub(super) confirm: Retained<NSButton>,
    /// The commands' names and the offered paths the rows were built for.
    shape: RefCell<Option<(Vec<String>, Vec<String>)>>,
    /// How wide the command fields are, as the tab fits the setup to its width.
    width: Cell<f64>,
    field_widths: RefCell<Vec<Retained<NSLayoutConstraint>>>,
}

impl SetupView {
    pub(super) fn new(mtm: MainThreadMarker, tab: &DraftTab) -> SetupView {
        let me: &AnyObject = tab.as_ref();
        let column = ui::column(mtm, space::S);
        column.addArrangedSubview(&ui::subheading(mtm, t("Einrichtung")));
        column.addArrangedSubview(&ui::note(
            mtm,
            t("Vor dem ersten Auftrag läuft der Prüfbefehl einmal auf dem Basis-Branch. Ist er grün, schreibt „Einrichtung bestätigen“ die Datei .dango/factory.toml."),
            NARROWEST,
        ));
        let commands = ui::column(mtm, space::XS);
        let copies = ui::column(mtm, space::XS);
        let dependencies = ui::note(mtm, "", NARROWEST);
        let services = ui::note(mtm, "", NARROWEST);
        let sandbox = ui::following(NSPopUpButton::new(mtm));
        for level in GateSandbox::ALL {
            sandbox.addItemWithTitle(&ns(gate_sandbox_words(level)));
        }
        ide_ui_common::util::set_action(&sandbox, me, sel!(ideFactoryDraftSetupChanged:));
        let level = ui::row(mtm, space::S);
        let caption = ui::label(mtm, t("Sandbox der Prüfbefehle"));
        ide_ui_common::util::set_title_element(&sandbox, &caption);
        level.addArrangedSubview(&caption);
        level.addArrangedSubview(&sandbox);
        let roles = ui::note(mtm, "", NARROWEST);
        let trial = ui::note(mtm, "", NARROWEST);
        let excerpt = ui::code(mtm, "", NARROWEST);
        let try_run = ui::button(mtm, t("Probelauf"), me, sel!(ideFactoryDraftTrial:), 0);
        let confirm = ui::button(
            mtm,
            t("Einrichtung bestätigen"),
            me,
            sel!(ideFactoryDraftConfirmSetup:),
            0,
        );
        let buttons = ui::row(mtm, space::M);
        buttons.addArrangedSubview(&try_run);
        buttons.addArrangedSubview(&confirm);
        for view in [
            &*commands as &NSView,
            &copies,
            &dependencies,
            &services,
            &level,
            &roles,
            &trial,
            &excerpt,
            &buttons,
        ] {
            column.addArrangedSubview(view);
        }
        column.setAlignment(objc2_app_kit::NSLayoutAttribute::Leading);
        column.setHidden(true);
        SetupView {
            column,
            commands,
            copies,
            dependencies,
            services,
            sandbox,
            roles,
            trial,
            excerpt,
            try_run,
            confirm,
            shape: RefCell::new(None),
            width: Cell::new(NARROWEST),
            field_widths: RefCell::new(Vec::new()),
        }
    }

    /// Narrows the setup to `width`, up to its widest: its notes wrap there and the command fields take it.
    pub(super) fn fit(&self, width: f64) {
        let width = width.min(ide_ui_common::ui_size::scaled(WIDTH));
        self.width.set(width);
        ui::wrap(&self.column, width);
        for constraint in self.field_widths.borrow().iter() {
            constraint.setConstant(width);
        }
    }

    /// Builds the rows of commands and copies again where `setup` has others than shown.
    fn rows(&self, tab: &DraftTab, setup: &Setup) {
        let names: Vec<String> = setup.commands().iter().map(|c| c.name().to_string()).collect();
        let paths: Vec<String> = setup.copy().iter().map(|c| c.path().to_string()).collect();
        let shape = Some((names, paths));
        if *self.shape.borrow() == shape {
            return;
        }
        let mtm = tab.mtm();
        let me: &AnyObject = tab.as_ref();
        let editing = self.editing();
        let typed: Vec<String> = (self.fields().iter().map(|f| f.stringValue().to_string())).collect();
        let before = self.shape.borrow().as_ref().map(|(names, _)| names.clone());
        let same_fields =
            before.is_some_and(|before| before.is_empty() || Some(&before) == shape.as_ref().map(|s| &s.0));
        ui::clear(&self.commands);
        self.field_widths.borrow_mut().clear();
        let caption = ui::label(mtm, t("Prüfbefehl"));
        self.commands.addArrangedSubview(&caption);
        for (at, (name, run)) in command_lines(setup).into_iter().enumerate() {
            let run = newest(typed.get(at).filter(|_| same_fields), run);
            let field = crate::actions::line_field(mtm, run, t("Prüfbefehl, etwa make test"));
            ide_ui_common::ui_size::set_font(&field, &ide_ui_common::style::mono(ide_ui_common::style::CODE));
            if !name.is_empty() {
                field.setToolTip(Some(&ns(name)));
            }
            ide_ui_common::util::set_title_element(&field, &caption);
            // SAFETY: The field holds its delegate weakly; the tab outlives its own views.
            unsafe { field.setDelegate(Some(ProtocolObject::from_ref(tab))) };
            self.commands.addArrangedSubview(&field);
            let field_width = field.widthAnchor().constraintEqualToConstant(self.width.get());
            field_width.setActive(true);
            self.field_widths.borrow_mut().push(field_width);
        }
        if let Some((index, range)) = editing {
            self.edit_again(index, range);
        }
        ui::clear(&self.copies);
        if !setup.copy().is_empty() {
            self.copies.addArrangedSubview(&ui::label(mtm, t("Mitkopieren")));
        }
        for choice in setup.copy() {
            // SAFETY: The tab answers the action and outlives its views.
            let check = unsafe {
                NSButton::checkboxWithTitle_target_action(
                    &ns(choice.path()),
                    Some(me),
                    Some(sel!(ideFactoryDraftSetupChanged:)),
                    mtm,
                )
            };
            check.setState(ui::state(choice.chosen()));
            self.copies.addArrangedSubview(&ui::following(check));
        }
        *self.shape.borrow_mut() = shape;
    }

    pub(super) fn fields(&self) -> Vec<Retained<NSTextField>> {
        (self.commands.arrangedSubviews().iter())
            .filter_map(|view| {
                view.downcast_ref::<NSTextField>()
                    .filter(|f| f.isEditable())
                    .map(|f| f.retain())
            })
            .collect()
    }

    /// The command field being typed in, by its place among them, and the selection in it.
    fn editing(&self) -> Option<(usize, NSRange)> {
        (self.fields().iter().enumerate()).find_map(|(i, field)| field.currentEditor().map(|e| (i, e.selectedRange())))
    }

    /// Goes on typing in the command field at `index` with `range` selected, as before its row was built again: the
    /// first character typed into the empty field names the command, which builds the rows anew.
    fn edit_again(&self, index: usize, range: NSRange) {
        let (Some(field), Some(window)) = (self.fields().into_iter().nth(index), self.commands.window()) else {
            return;
        };
        window.makeFirstResponder(Some(&field));
        if let Some(editor) = field.currentEditor() {
            editor.setSelectedRange(clamped(range, field.stringValue().length()));
        }
    }

    /// Shows `setup`, or hides itself without one; `chain` names the agents of the draft's course.
    pub(super) fn show(&self, tab: &DraftTab, setup: Option<&Setup>, chain: Option<&str>) {
        let Some(setup) = setup else {
            self.column.setHidden(true);
            return;
        };
        self.column.setHidden(false);
        self.rows(tab, setup);
        self.sandbox.selectItemAtIndex(
            GateSandbox::ALL
                .iter()
                .position(|level| *level == setup.sandbox())
                .and_then(|i| isize::try_from(i).ok())
                .unwrap_or(0),
        );
        let dependencies = setup.dependencies().join(", ");
        self.dependencies
            .setStringValue(&ns(&tf("Pfad-Abhängigkeiten: {}", &[&dependencies])));
        self.dependencies.setHidden(dependencies.is_empty());
        let services = setup.services().join(", ");
        self.services.setStringValue(&ns(&tf("Testdienste: {}", &[&services])));
        self.services.setHidden(services.is_empty());
        let roles = chain.map_or_else(
            || t("Kein Builder ist bereit.").to_string(),
            |c| tf("Agenten: {}", &[c]),
        );
        self.roles.setStringValue(&ns(&roles));
        let trial = setup.trial();
        self.trial.setStringValue(&ns(&setup.trial_line()));
        self.trial
            .setTextColor(Some(&message_color(!matches!(trial, Trial::Failed { .. }))));
        let excerpt = excerpt_tail(trial);
        self.excerpt.setStringValue(&ns(&excerpt));
        self.excerpt.setHidden(excerpt.is_empty());
        self.try_run.setEnabled(setup.can_try());
        self.try_run.setTitle(&ns(if *trial == Trial::Running {
            t("Probelauf läuft …")
        } else {
            t("Probelauf")
        }));
        self.confirm.setEnabled(setup.can_confirm());
        // As with "Starten": a disabled button drawn as the main action leaves its title barely legible.
        ui::prominent(&self.confirm, setup.can_confirm());
    }

    /// The user's choices: the command lines in order, which offered paths are copied and the sandbox level.
    pub(super) fn read(&self) -> (Vec<String>, Vec<bool>, GateSandbox) {
        let runs = self
            .commands
            .arrangedSubviews()
            .iter()
            .filter_map(|view| {
                view.downcast_ref::<NSTextField>()
                    .filter(|f| f.isEditable())
                    .map(|f| f.stringValue().to_string())
            })
            .collect();
        let copied = self
            .copies
            .arrangedSubviews()
            .iter()
            .filter_map(|view| {
                view.downcast_ref::<NSButton>()
                    .map(|b| b.state() == NSControlStateValueOn)
            })
            .collect();
        let sandbox = GateSandbox::ALL
            .get(selected(&self.sandbox))
            .copied()
            .unwrap_or_default();
        (runs, copied, sandbox)
    }
}

/// How many of the last lines of a failed trial's output the setup shows.
const EXCERPT_LINES: usize = 12;

/// The name and command line of each field: one empty field where no check command was found.
fn command_lines(setup: &Setup) -> Vec<(&str, &str)> {
    if setup.commands().is_empty() {
        vec![("", "")]
    } else {
        setup.commands().iter().map(|c| (c.name(), c.run())).collect()
    }
}

/// What a command field built again holds: what the user `typed` in it, which a server may answer only a part of yet
/// (E430), else the setup's `run`.
fn newest<'a>(typed: Option<&'a String>, run: &'a str) -> &'a str {
    typed
        .map(String::as_str)
        .filter(|typed| !typed.is_empty())
        .unwrap_or(run)
}

/// The end of what a failed trial printed; nothing for any other trial.
fn excerpt_tail(trial: &Trial) -> String {
    let excerpt = match trial {
        Trial::Failed { excerpt, .. } => excerpt.trim(),
        _ => "",
    };
    let tail: Vec<&str> = excerpt.lines().rev().take(EXCERPT_LINES).collect();
    let tail: Vec<&str> = tail.into_iter().rev().collect();
    tail.join("\n")
}

/// `range` cut to a text of `length`, as the field may have become shorter while it was built again.
fn clamped(range: NSRange, length: usize) -> NSRange {
    let location = range.location.min(length);
    NSRange::new(location, range.length.min(length - location))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::setup::SetupCommand;

    fn failed(excerpt: &str) -> Trial {
        Trial::Failed {
            reason: "exit 1".into(),
            excerpt: excerpt.into(),
        }
    }

    #[test]
    fn a_setup_without_commands_offers_one_empty_field() {
        let setup = Setup::new(Vec::new(), Vec::new(), Vec::new(), GateSandbox::default(), Vec::new());
        assert_eq!(command_lines(&setup), [("", "")]);
    }

    #[test]
    fn each_found_command_gets_its_field_in_order() {
        let commands = vec![
            SetupCommand::new("test", "make test"),
            SetupCommand::new("lint", "make lint"),
        ];
        let setup = Setup::new(commands, Vec::new(), Vec::new(), GateSandbox::default(), Vec::new());
        assert_eq!(command_lines(&setup), [("test", "make test"), ("lint", "make lint")]);
    }

    #[test]
    fn a_field_built_again_keeps_what_was_typed_past_the_setups_answer() {
        assert_eq!(newest(Some(&"make test".into()), "m"), "make test");
        assert_eq!(newest(Some(&String::new()), "make test"), "make test");
        assert_eq!(newest(None, "make test"), "make test");
    }

    #[test]
    fn only_a_failed_trial_has_an_excerpt() {
        assert_eq!(excerpt_tail(&Trial::NotRun), "");
        assert_eq!(excerpt_tail(&Trial::Running), "");
        assert_eq!(
            excerpt_tail(&Trial::Passed {
                took: 10,
                tests: Some(3)
            }),
            ""
        );
        assert_eq!(excerpt_tail(&failed("  \n\n ")), "");
    }

    #[test]
    fn the_excerpt_keeps_the_last_lines_in_their_order() {
        let output: Vec<String> = (1..=20).map(|n| format!("line {n}")).collect();
        let tail = excerpt_tail(&failed(&output.join("\n")));
        let expected: Vec<String> = (9..=20).map(|n| format!("line {n}")).collect();
        assert_eq!(tail, expected.join("\n"));
    }

    #[test]
    fn trailing_blank_lines_do_not_count_against_the_excerpt() {
        let output: Vec<String> = (1..=12).map(|n| format!("line {n}")).collect();
        let tail = excerpt_tail(&failed(&format!("{}\n\n\n\n", output.join("\n"))));
        assert!(tail.starts_with("line 1\n"), "{tail}");
        assert!(tail.ends_with("line 12"), "{tail}");
    }

    #[test]
    fn a_selection_within_the_text_stays() {
        let range = clamped(NSRange::new(2, 3), 10);
        assert_eq!((range.location, range.length), (2, 3));
    }

    #[test]
    fn a_selection_past_the_end_moves_to_the_end() {
        let range = clamped(NSRange::new(8, 4), 5);
        assert_eq!((range.location, range.length), (5, 0));
        let range = clamped(NSRange::new(3, 0), 0);
        assert_eq!((range.location, range.length), (0, 0));
    }

    #[test]
    fn a_selection_reaching_past_the_end_is_shortened() {
        let range = clamped(NSRange::new(3, 10), 5);
        assert_eq!((range.location, range.length), (3, 2));
    }
}
