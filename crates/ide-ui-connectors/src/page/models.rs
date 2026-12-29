//! The section of the models the server asks by itself, below the services.

use ide_connectors::wire::{Call, ServerModel};
use ide_ui_common::alert;
use ide_ui_common::build::{self, place_of};
use ide_ui_common::style::{space, symbol};
use ide_ui_common::util::{hide_from_voiceover, symbol_at, symbol_button};
use ide_ui_common::{paint, util};
use ide_ui_settings::form::{self, Row};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSButton, NSImageView, NSView};
use splat_i18n::{t, tf};

use super::list::problem;
use super::model_sheet::ModelSheet;
use super::{ConnectorsPage, Shown};
use crate::host::Answer;
use crate::models::{Check, Weight, detail};

/// The least side of a button that is a symbol alone.
const TARGET: f64 = 28.0;

impl Shown {
    pub(super) fn forget_models(&mut self) {
        (self.models, self.models_problem) = (None, None);
        self.checks.clear();
    }
}

fn check_symbol(mtm: MainThreadMarker, check: &Check) -> Retained<NSImageView> {
    let (name, words, weight) = check.words();
    let image = NSImageView::new(mtm);
    image.setImage(symbol_at(name, &words, symbol::LARGE).as_deref());
    let colour = match weight {
        Weight::Good => paint::green(),
        Weight::Warning => paint::orange(),
        Weight::Error => paint::red(),
        Weight::Neutral => paint::icon_muted(),
    };
    image.setContentTintColor(Some(&colour));
    hide_from_voiceover(&image);
    image
}

impl ConnectorsPage {
    pub(super) fn models(&self, shown: &Shown, views: &mut Vec<Retained<NSView>>) {
        let mtm = self.mtm();
        let heading = form::heading(mtm, t("Modelle für Automationen"));
        self.ivars().models_heading.replace(Some(heading.clone()));
        views.push(heading);
        views.push(form::note(
            mtm,
            t("Damit arbeitet der Server auch ohne offene App. Der Inhalt geht an den Anbieter, den du wählst; Schlüssel bleiben auf dem Server."),
        ));
        views.extend(shown.models_problem.as_deref().map(|why| problem(mtm, why)));
        match &shown.models {
            Some(models) if models.is_empty() => views.push(form::note(mtm, t("Noch kein Modell eingerichtet."))),
            Some(models) => {
                let rows = models.iter().enumerate();
                let rows: Vec<Row> = rows
                    .map(|(place, model)| {
                        let check = shown.checks.get(&model.id).cloned().unwrap_or_default();
                        self.model_row(place, model, &check)
                    })
                    .collect();
                views.push(form::grid(mtm, &rows));
            }
            None if shown.models_problem.is_none() => views.push(form::note(mtm, t("Lädt …"))),
            None => {}
        }
        let add = build::button(mtm, t("Modell hinzufügen …"), self, sel!(ideConnectorsModelAdd:));
        add.setEnabled(shown.models.is_some());
        let line = build::row(mtm, space::M, &[&build::spacer(mtm), &add]);
        build::fixed_width(&line, form::WIDTH);
        views.push(line.into_super());
    }

    fn model_row(&self, place: usize, model: &ServerModel, check: &Check) -> Row {
        let mtm = self.mtm();
        let ask = self.button(t("Modell prüfen"), &model.name, sel!(ideConnectorsModelCheck:), place);
        ask.setEnabled(*check != Check::Asking);
        let icon = |name: &str, words: &str, action: Sel| -> Retained<NSButton> {
            let button = symbol_button(mtm, name, words, symbol::SMALL, Some(self), action);
            button.setTag(isize::try_from(place).unwrap_or(-1));
            util::fixed_size(&button, TARGET, TARGET);
            button
        };
        let edit = icon(
            "pencil",
            &tf("„{}“ bearbeiten", &[&model.name]),
            sel!(ideConnectorsModelEdit:),
        );
        let remove = icon(
            "trash",
            &tf("„{}“ entfernen", &[&model.name]),
            sel!(ideConnectorsModelRemove:),
        );
        Row::group(mtm, &model.name, &form::line(mtm, &[&ask, &edit, &remove]), &ask)
            .detail(mtm, &detail(model, check))
            .before(&check_symbol(mtm, check))
    }

    /// Scrolls to the models where the page is to show them, again until nothing above them is still to come.
    pub(super) fn reach_models(&self) {
        let is_there =
            self.with(|shown| shown.list.is_some() && (shown.models.is_some() || shown.models_problem.is_some()));
        if !self.ivars().seeks_models.get() || !is_there {
            return;
        }
        if self.with(|shown| shown.has_searched) {
            self.ivars().seeks_models.set(false);
        }
        let heading = self.ivars().models_heading.borrow();
        let (Some(heading), Some(body)) = (heading.as_deref(), self.ivars().body.get()) else {
            return;
        };
        let Some(scroll) = body.enclosingScrollView() else {
            return;
        };
        body.layoutSubtreeIfNeeded();
        let mut part = heading.convertRect_toView(heading.bounds(), Some(body));
        let below = body.bounds().size.height - part.origin.y;
        part.size.height = below.min(scroll.contentSize().height);
        body.scrollRectToVisible(part);
    }

    /// The model whose row `sender` is in.
    pub(super) fn model(&self, sender: Option<&AnyObject>) -> Option<ServerModel> {
        let place = place_of(sender)?;
        self.with(|shown| shown.models.as_ref()?.get(place).cloned())
    }

    pub(super) fn read_models(&self) {
        self.ask(Call::Models {}, |me, answer| match answer {
            Ok(Answer::Models(models)) => me.show_models(models.models),
            Ok(_) => {}
            Err(why) => {
                let is_new = me.with(|shown| shown.models_problem.as_ref() != Some(&why.0));
                me.ivars().shown.borrow_mut().models_problem = Some(why.0);
                if is_new {
                    me.draw();
                }
            }
        });
    }

    pub(super) fn show_models(&self, models: Vec<ServerModel>) {
        let mut shown = self.ivars().shown.borrow_mut();
        let is_new = shown.models_problem.take().is_some() || shown.models.as_ref() != Some(&models);
        shown.models = Some(models);
        drop(shown);
        if is_new {
            self.draw();
        }
    }

    fn set_check(&self, id: &str, check: Check) {
        self.ivars().shown.borrow_mut().checks.insert(id.to_owned(), check);
        self.draw();
    }

    pub(super) fn check_model(&self, id: String) {
        let asked = self.with(|shown| shown.models.as_ref()?.iter().find(|model| model.id == id).cloned());
        self.set_check(&id, Check::Asking);
        self.ask(Call::CheckModel { id: id.clone() }, move |me, answer| {
            // What was found of a model that changed meanwhile says nothing of the one that shows.
            if me.with(|shown| shown.models.as_ref()?.iter().find(|model| model.id == id).cloned()) != asked {
                return;
            }
            let check = match answer {
                Ok(Answer::Models(models)) => models.found.map_or(Check::Unasked, Check::Found),
                Ok(_) => Check::Unasked,
                Err(why) => Check::Failed(why.0),
            };
            me.set_check(&id, check);
        });
    }

    pub(super) fn ask_to_remove_model(&self, model: ServerModel) {
        let Some(window) = self.window() else { return };
        let me = Weak::from(self);
        alert::confirm_delete(
            &window,
            &tf("„{}“ entfernen?", &[&model.name]),
            t("Automationen mit diesem Modell laufen danach nicht mehr. Sein Schlüssel wird auf dem Server gelöscht."),
            t("Modell entfernen"),
            move || {
                let Some(me) = me.load() else { return };
                me.ask(Call::RemoveModel { id: model.id }, |me, answer| match answer {
                    Ok(Answer::Models(models)) => me.show_models(models.models),
                    Ok(_) => {}
                    Err(why) => me.said_no(&why.0),
                });
            },
        );
    }

    /// Opens the sheet that sets `model` up, or a new one.
    pub(super) fn open_model(&self, model: Option<ServerModel>) {
        let Some(window) = self.window().filter(|window| window.attachedSheet().is_none()) else {
            return;
        };
        let server = self.with(|shown| shown.server.clone());
        let sheet = ModelSheet::new(self, server, model);
        sheet.begin(&window);
        *self.ivars().model_sheet.borrow_mut() = Some(sheet);
    }

    /// The sheet is through; `kept` is the id of the model it kept and the models the server has then.
    pub(super) fn model_sheet_ended(&self, kept: Option<(String, Vec<ServerModel>)>) {
        self.ivars().model_sheet.borrow_mut().take();
        if let Some((id, models)) = kept {
            self.ivars().shown.borrow_mut().checks.remove(&id);
            self.show_models(models);
        }
    }
}
