//! The setup above a draft while its project's check commands are not confirmed (E227): the check commands, what the
//! worktrees copy along, the path dependencies they reach, the sandbox level and the agents per role, then the trial
//! run on the base branch and "Einrichtung bestätigen", which only a green trial of the same choices allows.

use std::cell::RefCell;

use ide_factory::workflow::GateSandbox;
use ide_ui_common::style::space;
use ide_ui_common::util::ns;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSButton, NSControlStateValueOn, NSPopUpButton, NSStackView, NSTextField, NSView};
use splat_i18n::{t, tf};

use super::{DraftTab, message_color, selected, state};
use crate::model::settings::gate_sandbox_words;
use crate::model::setup::{Setup, Trial};
use crate::ui;

/// How wide the setup's notes are.
const WIDTH: f64 = 560.0;

pub(super) struct SetupView {
    pub(super) column: Retained<NSStackView>,
    pub(super) commands: Retained<NSStackView>,
    pub(super) copies: Retained<NSStackView>,
    dependencies: Retained<NSTextField>,
    pub(super) sandbox: Retained<NSPopUpButton>,
    roles: Retained<NSTextField>,
    trial: Retained<NSTextField>,
    excerpt: Retained<NSTextField>,
    pub(super) try_run: Retained<NSButton>,
    pub(super) confirm: Retained<NSButton>,
    /// The commands' names and the offered paths the rows were built for.
    shape: RefCell<Option<(Vec<String>, Vec<String>)>>,
}

impl SetupView {
    pub(super) fn new(mtm: MainThreadMarker, tab: &DraftTab) -> SetupView {
        let me: &AnyObject = tab.as_ref();
        let column = ui::column(mtm, space::S);
        column.addArrangedSubview(&ui::subheading(mtm, t("Einrichtung")));
        column.addArrangedSubview(&ui::note(
            mtm,
            t("Vor dem ersten Auftrag läuft der Prüfbefehl einmal auf dem Basis-Branch. Ist er grün, schreibt „Einrichtung bestätigen“ die Datei .dango/factory.toml."),
            WIDTH,
        ));
        let commands = ui::column(mtm, space::XS);
        let copies = ui::column(mtm, space::XS);
        let dependencies = ui::note(mtm, "", WIDTH);
        let sandbox = NSPopUpButton::new(mtm);
        for level in GateSandbox::ALL {
            sandbox.addItemWithTitle(&ns(gate_sandbox_words(level)));
        }
        ide_ui_common::util::set_action(&sandbox, me, sel!(ideFactoryDraftSetupChanged:));
        let level = ui::row(mtm, space::S);
        let caption = ide_ui_common::util::label(mtm, t("Sandbox der Prüfbefehle"));
        ide_ui_common::util::set_title_element(&sandbox, &caption);
        level.addArrangedSubview(&caption);
        level.addArrangedSubview(&sandbox);
        let roles = ui::note(mtm, "", WIDTH);
        let trial = ui::note(mtm, "", WIDTH);
        let excerpt = ui::code(mtm, "", WIDTH);
        let try_run = ui::button(mtm, t("Probelauf"), me, sel!(ideFactoryDraftTrial:), 0);
        let confirm = ui::button(
            mtm,
            t("Einrichtung bestätigen"),
            me,
            sel!(ideFactoryDraftConfirmSetup:),
            0,
        );
        ui::prominent(&confirm, true);
        let buttons = ui::row(mtm, space::M);
        buttons.addArrangedSubview(&try_run);
        buttons.addArrangedSubview(&confirm);
        for view in [
            &*commands as &NSView,
            &copies,
            &dependencies,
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
            sandbox,
            roles,
            trial,
            excerpt,
            try_run,
            confirm,
            shape: RefCell::new(None),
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
        ui::clear(&self.commands);
        let caption = ide_ui_common::util::label(mtm, t("Prüfbefehl"));
        self.commands.addArrangedSubview(&caption);
        let lines: Vec<(&str, &str)> = if setup.commands().is_empty() {
            vec![("", "")]
        } else {
            setup.commands().iter().map(|c| (c.name(), c.run())).collect()
        };
        for (name, run) in lines {
            let field = crate::actions::line_field(mtm, run, t("Prüfbefehl, etwa make test"));
            field.setFont(Some(&ide_ui_common::style::mono(ide_ui_common::style::CODE)));
            if !name.is_empty() {
                field.setToolTip(Some(&ns(name)));
            }
            ide_ui_common::util::set_title_element(&field, &caption);
            // SAFETY: The field holds its delegate weakly; the tab outlives its own views.
            unsafe { field.setDelegate(Some(ProtocolObject::from_ref(tab))) };
            self.commands.addArrangedSubview(&field);
            ide_ui_common::util::activate([field.widthAnchor().constraintEqualToConstant(WIDTH)]);
        }
        ui::clear(&self.copies);
        if !setup.copy().is_empty() {
            self.copies
                .addArrangedSubview(&ide_ui_common::util::label(mtm, t("Mitkopieren")));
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
            check.setState(state(choice.chosen()));
            self.copies.addArrangedSubview(&check);
        }
        *self.shape.borrow_mut() = shape;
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
        let roles = chain.map_or_else(
            || t("Kein Builder ist bereit.").to_string(),
            |c| tf("Agenten: {}", &[c]),
        );
        self.roles.setStringValue(&ns(&roles));
        let trial = setup.trial();
        self.trial.setStringValue(&ns(&setup.trial_line()));
        self.trial
            .setTextColor(Some(&message_color(!matches!(trial, Trial::Failed { .. }))));
        let excerpt = match trial {
            Trial::Failed { excerpt, .. } => excerpt.trim(),
            _ => "",
        };
        let tail: Vec<&str> = excerpt.lines().rev().take(12).collect();
        let tail: Vec<&str> = tail.into_iter().rev().collect();
        self.excerpt.setStringValue(&ns(&tail.join("\n")));
        self.excerpt.setHidden(excerpt.is_empty());
        self.try_run.setEnabled(setup.can_try());
        self.try_run.setTitle(&ns(if *trial == Trial::Running {
            t("Probelauf läuft …")
        } else {
            t("Probelauf")
        }));
        self.confirm.setEnabled(setup.can_confirm());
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
