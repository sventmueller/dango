//! What the project dialog shows of orders from issues (E600): which issues the workflow file takes in and whether a
//! maintainer's label counts as their release.

use ide_core::explain::Explained;
use ide_factory::workflow::edit::{self, EditValue};
use splat_i18n::{t, tf};
use toml_edit::Item;

use super::{Origin, ProjectFile, ProjectValue};

/// Whether a label releases an issue, in the order of the menu's choices.
pub(super) fn choices() -> [&'static str; 2] {
    [t("Nein"), t("Ja")]
}

impl ProjectFile {
    /// Whether a maintainer's label counts as a release, and where that comes from; it applies once the user confirmed
    /// the intake.
    pub fn label_releases(&self) -> (bool, Origin) {
        let own = self.own(
            &ProjectValue::LabelReleases.key(),
            |w| w.intake().map(|intake| intake.label_releases),
            Item::as_bool,
        );
        (own.unwrap_or(false), self.origin(ProjectValue::LabelReleases))
    }

    pub fn set_label_releases(&mut self, on: bool) -> Result<(), Explained> {
        let result = edit::set(&self.text, &ProjectValue::LabelReleases.key(), EditValue::Switch(on));
        self.edit(result)
    }

    /// Which issues become orders by themselves, which the dialog does not edit.
    pub fn intake_words(&self) -> String {
        match self.read().ok().as_ref().and_then(|w| w.intake()) {
            Some(intake) => tf(
                "Freigegebene Issues mit dem Label „{}“ von {} werden automatisch zu Aufträgen.",
                &[&intake.label, &intake.authors.join(", ")],
            ),
            None => {
                t("Kein Issue wird automatisch zum Auftrag; Label und Autoren dafür stehen in der Workflow-Datei unter [intake].")
                    .into()
            }
        }
    }
}
