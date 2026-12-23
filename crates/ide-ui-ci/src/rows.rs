//! The rows of the CI list as AppKit shows them: runs with their number and age, GitLab's stages, jobs with how long
//! they took, steps, and merge requests or issues.

pub(crate) mod rules;

use ide_ci::{Item, State};
use ide_ui_common::style::{BODY, small_system, space};
use ide_ui_common::ui_size::{self, Aspect};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAccessibility, NSColor, NSFont, NSImageSymbolConfiguration, NSImageView, NSLayoutAttribute,
    NSLayoutConstraintOrientation, NSLineBreakMode, NSStackView, NSTableCellView, NSUserInterfaceItemIdentification,
    NSUserInterfaceLayoutOrientation, NSView,
};
use splat_i18n::{t, tf};

use super::model;
use super::model::{Key, PanelState, Tab};
use ide_ui_common::util::{activate, label, ns, symbol};

/// The identifier of a cell's second line.
pub(super) const DETAIL: &str = "ideCiDetail";
/// The identifier of the value at a cell's end.
pub(super) const VALUE: &str = "ideCiValue";

const RUN_HEIGHT: f64 = 36.0;
pub(crate) const JOB_HEIGHT: f64 = 24.0;
const STEP_HEIGHT: f64 = 22.0;
const SYMBOL_POINTS: f64 = 12.0;
/// The room between a row's text and the value at its end.
const VALUE_GAP: f64 = 6.0;

/// The height of the row of `key` at the interface size.
pub(crate) fn height(key: Option<&Key>) -> f64 {
    ui_size::scaled(match key {
        Some(Key::Run(_) | Key::Item(_)) => RUN_HEIGHT,
        Some(Key::Step(..)) => STEP_HEIGHT,
        _ => JOB_HEIGHT,
    })
}

/// What the row of `key` shows.
pub(crate) fn texts(state: &PanelState, key: &Key) -> Option<Texts> {
    Some(match *key {
        Key::Run(id) => {
            let run = rules::run(state, id)?;
            let detail = [run.event.clone(), run.updated.or(run.created).map(model::ago)]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
            let title = format!("{} #{}", run.name, run.number);
            Texts::of(run.state, title, Some(detail), None)
        }
        Key::Stage(run, index) => {
            let (name, stage) = state.stage(run, index)?;
            Texts::of(stage, name.to_string(), None, None)
        }
        Key::Job(run, id) => {
            let job = rules::job(state, run, id)?;
            let took = job.seconds(ide_ci::now()).map(model::took);
            Texts::of(job.state, job.name.clone(), None, took)
        }
        Key::Item(number) => item_texts(
            rules::item(state, number)?,
            state.tab == Tab::Changes,
            model::runs_workflows(state),
        ),
        Key::Step(run, job, number) => {
            let steps = &rules::job(state, run, job)?.steps;
            let step = steps.iter().find(|s| s.number == number)?;
            Texts::of(step.state, format!("{}  {}", step.number, step.name), None, None)
        }
    })
}

/// The colour of `state`, which its symbol and word say too.
pub(crate) fn color(state: State) -> Retained<NSColor> {
    match state {
        State::Success => NSColor::systemGreenColor(),
        State::Failed => NSColor::systemRedColor(),
        State::Running => NSColor::systemOrangeColor(),
        State::Queued | State::Manual => NSColor::systemBlueColor(),
        State::Cancelled | State::Skipped | State::Neutral => NSColor::secondaryLabelColor(),
    }
}

/// What a row shows: its symbol, the word it stands for and its colour, the title, maybe a second line, and maybe a
/// value at the end.
pub(crate) struct Texts {
    pub(crate) symbol: &'static str,
    pub(crate) word: &'static str,
    pub(crate) color: Retained<NSColor>,
    pub(crate) title: String,
    pub(crate) detail: Option<String>,
    pub(crate) value: Option<String>,
}

impl Texts {
    fn of(state: State, title: String, detail: Option<String>, value: Option<String>) -> Texts {
        Texts {
            symbol: model::symbol(state),
            word: model::word(state),
            color: crate::rows::color(state),
            title,
            detail,
            value,
        }
    }

    /// What VoiceOver reads and the tooltip says.
    pub(crate) fn spoken(&self) -> String {
        let mut spoken = tf("{}: {}", &[&self.title, self.word]);
        if let Some(value) = &self.value {
            spoken = tf("{}, {}", &[&spoken, value]);
        }
        if let Some(detail) = &self.detail {
            spoken = tf("{}, {}", &[&spoken, detail]);
        }
        spoken
    }
}

/// A merge request's or issue's row: its number and title, then who opened it, its branch and when it last changed.
fn item_texts(item: &Item, change: bool, pulls: bool) -> Texts {
    let sign = if change && !pulls { "!" } else { "#" };
    let title = format!("{sign}{} {}", item.number, item.title);
    let mut detail: Vec<String> = Vec::new();
    if item.draft {
        detail.push(t("Entwurf").to_string());
    }
    detail.extend(item.author.clone());
    detail.extend(item.branch.clone());
    detail.extend(item.updated.map(model::ago));
    let symbol = if change {
        "arrow.triangle.pull"
    } else {
        "smallcircle.filled.circle"
    };
    let color = if item.draft {
        NSColor::secondaryLabelColor()
    } else {
        NSColor::systemGreenColor()
    };
    Texts {
        symbol,
        word: t("offen"),
        color,
        title,
        detail: Some(detail.join(" · ")),
        value: None,
    }
}

pub(crate) fn styled_cell(mtm: MainThreadMarker, texts: &Texts) -> Retained<NSView> {
    let cell = NSTableCellView::new(mtm);
    let icon = NSImageView::new(mtm);
    if let Some(image) = symbol(texts.symbol, texts.word) {
        icon.setImage(Some(&image));
    }
    ui_size::keep(&*icon, Aspect::Symbol, |icon| {
        icon.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithPointSize_weight(
            ui_size::scaled(SYMBOL_POINTS),
            ide_ui_common::constant!(objc2_app_kit::NSFontWeightMedium),
        )));
    });
    icon.setContentTintColor(Some(&texts.color));
    icon.setContentCompressionResistancePriority_forOrientation(1000.0, NSLayoutConstraintOrientation::Horizontal);
    let name = label(mtm, &texts.title);
    ui_size::set_system_font(&name, BODY);
    name.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    name.setContentCompressionResistancePriority_forOrientation(250.0, NSLayoutConstraintOrientation::Horizontal);
    let lines = NSStackView::new(mtm);
    lines.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    lines.setAlignment(NSLayoutAttribute::Leading);
    ui_size::follow_spacing(&lines, space::HAIR);
    lines.addArrangedSubview(&name);
    if let Some(detail) = &texts.detail {
        let second = label(mtm, detail);
        ui_size::set_font(&second, &small_system());
        second.setTextColor(Some(&NSColor::secondaryLabelColor()));
        second.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        second.setContentCompressionResistancePriority_forOrientation(250.0, NSLayoutConstraintOrientation::Horizontal);
        second.setIdentifier(Some(&ns(DETAIL)));
        lines.addArrangedSubview(&second);
    }
    let row = NSStackView::new(mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    ui_size::follow_spacing(&row, space::S);
    row.addArrangedSubview(&icon);
    row.addArrangedSubview(&lines);
    cell.addSubview(&row);
    row.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate([
        row.leadingAnchor().constraintEqualToAnchor(&cell.leadingAnchor()),
        row.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
    ]);
    if let Some(value) = &texts.value {
        let end = label(mtm, value);
        ui_size::set_font(
            &end,
            &NSFont::monospacedDigitSystemFontOfSize_weight(
                NSFont::smallSystemFontSize(),
                ide_ui_common::constant!(objc2_app_kit::NSFontWeightRegular),
            ),
        );
        end.setTextColor(Some(&NSColor::secondaryLabelColor()));
        end.setContentCompressionResistancePriority_forOrientation(1000.0, NSLayoutConstraintOrientation::Horizontal);
        end.setIdentifier(Some(&ns(VALUE)));
        cell.addSubview(&end);
        end.setTranslatesAutoresizingMaskIntoConstraints(false);
        activate([
            end.trailingAnchor()
                .constraintEqualToAnchor_constant(&cell.trailingAnchor(), -6.0),
            end.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
            row.trailingAnchor()
                .constraintLessThanOrEqualToAnchor_constant(&end.leadingAnchor(), -ui_size::scaled(VALUE_GAP)),
        ]);
    } else {
        row.trailingAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&cell.trailingAnchor(), -6.0)
            .setActive(true);
    }
    let spoken = ns(&texts.spoken());
    cell.setAccessibilityLabel(Some(&spoken));
    cell.setToolTip(Some(&spoken));
    // SAFETY: The label is a subview of the cell, which keeps it.
    unsafe { cell.setTextField(Some(&name)) };
    cell.into_super()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(number: u64, draft: bool, author: Option<&str>, branch: Option<&str>) -> Item {
        Item {
            number,
            title: "Fix the build".into(),
            author: author.map(Into::into),
            url: String::new(),
            updated: None,
            draft,
            branch: branch.map(Into::into),
        }
    }

    #[test]
    fn a_gitlab_merge_request_reads_with_a_bang_and_a_pull_request_or_issue_with_a_hash() {
        let it = item(12, false, None, None);
        assert_eq!(item_texts(&it, true, false).title, "!12 Fix the build");
        assert_eq!(item_texts(&it, true, true).title, "#12 Fix the build");
        assert_eq!(item_texts(&it, false, false).title, "#12 Fix the build");
        assert_eq!(item_texts(&it, true, false).symbol, "arrow.triangle.pull");
        assert_eq!(item_texts(&it, false, true).symbol, "smallcircle.filled.circle");
    }

    #[test]
    fn an_items_second_line_names_draft_author_and_branch_in_that_order() {
        let draft = item_texts(&item(3, true, Some("ana"), Some("fix/ci")), true, false);
        assert_eq!(draft.detail.as_deref(), Some("Entwurf · ana · fix/ci"));
        let bare = item_texts(&item(3, false, None, Some("main")), false, false);
        assert_eq!(bare.detail.as_deref(), Some("main"));
        assert_eq!(
            item_texts(&item(3, false, None, None), false, false).detail.as_deref(),
            Some("")
        );
        assert_eq!(bare.value, None);
    }

    #[test]
    fn voiceover_reads_title_and_state_then_the_value_then_the_detail() {
        let all = Texts::of(State::Failed, "build".into(), Some("push".into()), Some("2 s".into()));
        assert_eq!(all.spoken(), "build: fehlgeschlagen, 2 s, push");
        let bare = Texts::of(State::Success, "lint".into(), None, None);
        assert_eq!(bare.spoken(), "lint: erfolgreich");
        let detail = Texts::of(State::Queued, "test".into(), Some("tag".into()), None);
        assert_eq!(detail.spoken(), "test: wartet, tag");
    }

    #[test]
    fn runs_and_items_stand_taller_than_jobs_and_jobs_taller_than_steps() {
        let run = height(Some(&Key::Run(1)));
        assert_eq!(run, height(Some(&Key::Item(1))));
        assert_eq!(height(Some(&Key::Job(1, 2))), height(Some(&Key::Stage(1, 0))));
        assert_eq!(height(None), height(Some(&Key::Job(1, 2))));
        assert!(run > height(Some(&Key::Job(1, 2))));
        assert!(height(Some(&Key::Job(1, 2))) > height(Some(&Key::Step(1, 2, 3))));
    }
}
