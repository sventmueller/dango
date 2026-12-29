//! The self-test's hooks of `draft.rs`.

use super::*;

use crate::probe::{DraftControl, DraftSeen, DraftTyped, SetupSeen};

impl DraftTab {
    pub(crate) fn seen(&self) -> DraftSeen {
        let ui = self.ui();
        let draft = self.ivars().draft.borrow().clone();
        let mut labels = Vec::new();
        collect_labels(&ui.side.column, &mut labels);
        let side = &ui.side;
        let messages = if side.messages.isHidden() {
            Vec::new()
        } else {
            side.messages
                .stringValue()
                .to_string()
                .lines()
                .map(str::to_string)
                .collect()
        };
        DraftSeen {
            id: self.id().to_string(),
            title: ui.title.stringValue().to_string(),
            description: ui.description.text(),
            criteria: self.criteria_texts(),
            files: ui
                .description
                .files(self)
                .iter()
                .map(crate::model::draft::DraftFile::name)
                .collect(),
            labels,
            messages,
            start: side.start.isEnabled(),
            can_plan: side.planned.isEnabled(),
            planned: side.planned.state() == objc2_app_kit::NSControlStateValueOn,
            single: side.single.state() == objc2_app_kit::NSControlStateValueOn,
            chain: side.chain.stringValue().to_string(),
            skip: side.skip.isEnabled(),
            setup: self.setup_seen(),
            services: side
                .services
                .is_shown()
                .then(|| side.services.summary.stringValue().to_string()),
        }
        .with_files(&draft)
    }

    /// Fills every field with `typed` and has the tab take them, as typing does.
    pub(crate) fn type_in(&self, typed: &DraftTyped) {
        let ui = self.ui();
        ui.title.setStringValue(&ns(&typed.title));
        ui.description.set_text(&typed.description);
        for line in ui.criteria.arrangedSubviews().iter() {
            ui.criteria.removeArrangedSubview(&line);
            line.removeFromSuperview();
        }
        for criterion in &typed.criteria {
            self.add_criterion(criterion);
        }
        ui.side.scope.setStringValue(&ns(&typed.scope));
        ui.side.budget.setStringValue(&ns(&typed.budget));
        if let Some(command) = &typed.setup_command {
            self.type_setup_command(command);
        }
        self.changed();
    }

    /// Types `command` into the first check command field a character at a time, each into the field being edited
    /// then, as the keyboard does.
    fn type_setup_command(&self, command: &str) {
        let (Some(field), Some(window)) = (self.setup_fields().into_iter().next(), self.window()) else {
            return;
        };
        window.makeFirstResponder(Some(&field));
        // NSNotFound as the replacement range inserts at the selection.
        let nowhere = objc2_foundation::NSRange::new(objc2_foundation::NSNotFound.cast_unsigned(), 0);
        for c in command.chars() {
            let Some(editor) = window
                .firstResponder()
                .and_then(|r| r.downcast::<objc2_app_kit::NSTextView>().ok())
            else {
                return;
            };
            let typed = ns(&c.to_string());
            // SAFETY: A string is what the field editor takes, as from the keyboard.
            unsafe { objc2_app_kit::NSTextInputClient::insertText_replacementRange(&*editor, &typed, nowhere) };
        }
    }

    fn setup_fields(&self) -> Vec<Retained<NSTextField>> {
        self.ui().setup.fields()
    }

    fn setup_seen(&self) -> Option<SetupSeen> {
        let setup = &self.ui().setup;
        if setup.column.isHidden() {
            return None;
        }
        let mut labels = Vec::new();
        collect_labels(&setup.column, &mut labels);
        let line = host()
            .factory(self.root())
            .setup()
            .map(|s| s.trial_line())
            .unwrap_or_default();
        Some(SetupSeen {
            commands: self
                .setup_fields()
                .iter()
                .map(|f| f.stringValue().to_string())
                .collect(),
            services: if setup.services.isHidden() {
                String::new()
            } else {
                setup.services.stringValue().to_string()
            },
            trial: labels.into_iter().find(|l| *l == line).unwrap_or_default(),
            can_try: setup.try_run.isEnabled(),
            can_confirm: setup.confirm.isEnabled(),
        })
    }

    /// Clicks `control`, or picks its item; whether the tab has it enabled.
    pub(crate) fn press(&self, control: DraftControl) -> bool {
        let side = &self.ui().side;
        let button = match control {
            DraftControl::Risk(index) => {
                let Ok(at) = isize::try_from(index) else { return false };
                if at >= side.risk.numberOfItems() {
                    return false;
                }
                side.risk.selectItemAtIndex(at);
                self.changed();
                return true;
            }
            DraftControl::Planned => side.planned.clone(),
            DraftControl::Direct => side.direct.clone(),
            DraftControl::Single => side.single.clone(),
            DraftControl::Skip => side.skip.clone(),
            DraftControl::Start => side.start.clone(),
            DraftControl::Discard => side.discard.clone(),
            DraftControl::Services => side.services.choose.clone(),
            DraftControl::Trial => self.ui().setup.try_run.clone(),
            DraftControl::ConfirmSetup => self.ui().setup.confirm.clone(),
        };
        if !button.isEnabled() {
            return false;
        }
        // SAFETY: A nil sender is what AppKit passes for a click made in code.
        unsafe { button.performClick(None) };
        true
    }

    /// Opens the sheet with `offer`, as its button does once the server answered.
    pub(crate) fn answer_offer(&self, offer: crate::services::Offer) {
        self.opens_services();
        self.offer_came(Ok(offer));
    }

    /// The sheet that chooses the services, while it is open.
    pub(crate) fn services_window(&self) -> Option<Retained<objc2_app_kit::NSWindow>> {
        use objc2::Message;
        self.services_sheet().map(|sheet| sheet.window().retain())
    }

    /// Ticks the actions `names` in the sheet and takes the choice; whether it could.
    pub(crate) fn choose_actions(&self, names: &[&str]) -> bool {
        let Some(sheet) = self.services_sheet() else {
            return false;
        };
        names.iter().all(|name| sheet.tick(name)) && sheet.press_done()
    }

    /// Takes every file out of the description, as removing their chips does.
    pub(crate) fn forget_files(&self) {
        self.ui().description.forget_files();
        self.changed();
    }

    /// Hands `pasteboard` to the description, as dropping or pasting does; whether it took anything.
    pub(crate) fn drop_pasteboard(&self, pasteboard: &objc2_app_kit::NSPasteboard) -> bool {
        self.ui().description.take_pasteboard(pasteboard)
    }
}

impl DraftSeen {
    fn with_files(mut self, draft: &Draft) -> DraftSeen {
        if self.files.is_empty() {
            self.files = draft.files().iter().map(crate::model::draft::DraftFile::name).collect();
        }
        self
    }
}

fn collect_labels(view: &NSView, labels: &mut Vec<String>) {
    if view.isHidden() {
        return;
    }
    if let Some(field) = view.downcast_ref::<NSTextField>() {
        if !field.isEditable() {
            labels.push(field.stringValue().to_string());
        }
        return;
    }
    if let Some(button) = view.downcast_ref::<objc2_app_kit::NSButton>() {
        labels.push(button.title().to_string());
        return;
    }
    for child in view.subviews().iter() {
        collect_labels(&child, labels);
    }
}
