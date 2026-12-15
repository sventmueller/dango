//! The Tests panel's list of each file's coverage (E350), under the tests: the file below the folder and the share of
//! its lines a test ran; a double click opens the file. It shows only while there is a report and the user shows it.

use std::cell::RefCell;

use ide_ui_common::util::{guarded, label, set_double_action, set_table_source};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSColor, NSControlTextEditingDelegate, NSStackView, NSStackViewGravity, NSTableColumn, NSTableView,
    NSTableViewDataSource, NSTableViewDelegate, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::{t, tf};

use super::shown::FileRow;

/// The list's height, below which it scrolls.
const HEIGHT: f64 = 160.0;

pub(crate) struct ListIvars {
    /// The panel the list belongs to.
    panel: u64,
    rows: RefCell<Vec<FileRow>>,
    table: RefCell<Option<Retained<NSTableView>>>,
    section: RefCell<Option<Retained<NSStackView>>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `CoverageList` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDETestsCoverageList"]
    #[ivars = ListIvars]
    pub(crate) struct CoverageList;

    unsafe impl NSObjectProtocol for CoverageList {}

    unsafe impl NSControlTextEditingDelegate for CoverageList {}

    unsafe impl NSTableViewDataSource for CoverageList {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn row_count(&self, _table: &NSTableView) -> isize {
            guarded(0, || isize::try_from(self.ivars().rows.borrow().len()).unwrap_or(0))
        }
    }

    unsafe impl NSTableViewDelegate for CoverageList {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for(&self, _table: &NSTableView, _column: Option<&NSTableColumn>, row: isize) -> Option<Retained<NSView>> {
            guarded(None, || {
                let rows = self.ivars().rows.borrow();
                let row = rows.get(usize::try_from(row).ok()?)?;
                Some(row_view(self.mtm(), row))
            })
        }
    }

    impl CoverageList {
        #[unsafe(method(ideTestsOpenCovered:))]
        fn open(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open_clicked());
        }
    }
);

impl CoverageList {
    pub(crate) fn new(mtm: MainThreadMarker, panel: u64) -> Retained<CoverageList> {
        let this = Self::alloc(mtm).set_ivars(ListIvars {
            panel,
            rows: RefCell::new(Vec::new()),
            table: RefCell::new(None),
            section: RefCell::new(None),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    /// The section for the panel's page: a heading and the list, hidden until there is a report.
    pub(crate) fn build(&self) -> Retained<NSStackView> {
        let mtm = self.mtm();
        let table = NSTableView::initWithFrame(NSTableView::alloc(mtm), ide_ui_common::panel::LIST_FRAME);
        let scroll = ide_ui_common::panel::source_list_table(mtm, &table, "coverage", t("Abdeckung je Datei"));
        set_table_source(&table, self);
        set_double_action(&table, self, sel!(ideTestsOpenCovered:));
        let height = scroll.heightAnchor().constraintEqualToConstant(HEIGHT);
        ide_ui_common::ui_size::follow_length(&height, HEIGHT);
        height.setActive(true);
        let section = NSStackView::new(mtm);
        section.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        section.setAlignment(objc2_app_kit::NSLayoutAttribute::Leading);
        let heading = ide_ui_common::panel::padded(mtm, &ide_ui_common::panel::heading(mtm, t("Abdeckung je Datei")));
        section.addView_inGravity(&heading, NSStackViewGravity::Top);
        section.addView_inGravity(&scroll, NSStackViewGravity::Top);
        scroll
            .widthAnchor()
            .constraintEqualToAnchor(&section.widthAnchor())
            .setActive(true);
        section.setHidden(true);
        *self.ivars().table.borrow_mut() = Some(table);
        *self.ivars().section.borrow_mut() = Some(section.clone());
        section
    }

    /// Shows `rows`, or hides the section without any.
    pub(crate) fn show(&self, rows: Vec<FileRow>) {
        let empty = rows.is_empty();
        *self.ivars().rows.borrow_mut() = rows;
        if let Some(table) = self.ivars().table.borrow().as_ref() {
            table.reloadData();
        }
        if let Some(section) = self.ivars().section.borrow().as_ref() {
            section.setHidden(empty);
        }
    }

    fn open_clicked(&self) {
        let Some(table) = self.ivars().table.borrow().clone() else {
            return;
        };
        let row = table.clickedRow();
        let row = if row < 0 { table.selectedRow() } else { row };
        let Some(path) = usize::try_from(row)
            .ok()
            .and_then(|row| self.ivars().rows.borrow().get(row).map(|r| r.path.clone()))
        else {
            return;
        };
        crate::with_panel(self.ivars().panel, |panel| {
            if let Some(window) = ide_ui_common::registry::WorkspacePart::workspace(panel) {
                ide_ui_editor::reveal_position(&window, &path, 1, 1);
            }
        });
    }
}

/// A file's row: its path, then its share in secondary text; VoiceOver reads both.
fn row_view(mtm: MainThreadMarker, row: &FileRow) -> Retained<NSView> {
    let share = percent(row.percent);
    let spoken = tf("{}, {} der Zeilen von Tests ausgeführt", &[&row.label, &share]);
    let tint = NSColor::secondaryLabelColor();
    let symbol = ("doc", t("Abdeckung je Datei"), &*tint);
    let (view, _) = ide_ui_common::panel::icon_row(mtm, symbol, &row.label, 0, &spoken);
    let figure = label(mtm, &share);
    figure.setTextColor(Some(&NSColor::secondaryLabelColor()));
    ide_ui_common::ui_size::set_font(
        &figure,
        &objc2_app_kit::NSFont::monospacedDigitSystemFontOfSize_weight(
            ide_ui_common::style::SMALL,
            ide_ui_common::constant!(objc2_app_kit::NSFontWeightRegular),
        ),
    );
    view.addView_inGravity(&figure, NSStackViewGravity::Trailing);
    view.into_super()
}

/// `value`, a share from 0 to 100, as the list writes it: whole percent, rounded down so 100 % means every line.
pub(crate) fn percent(value: f64) -> String {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a share from 0 to 100"
    )]
    let whole = value.clamp(0.0, 100.0).floor() as u32;
    tf("{} %", &[&whole.to_string()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_is_whole_percent_and_only_every_line_makes_100() {
        assert_eq!(percent(100.0), tf("{} %", &["100"]));
        assert_eq!(percent(99.99), tf("{} %", &["99"]));
        assert_eq!(percent(0.0), tf("{} %", &["0"]));
        assert_eq!(percent(f64::NAN), tf("{} %", &["0"]));
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
