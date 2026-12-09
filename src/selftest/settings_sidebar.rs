//! The `settings-sidebar` scenario: every page of the settings window opens from its sidebar, which shows each page's
//! name whole, and fits the window's width beside it, the page's name in the title bar. `settings-sidebar-long` runs
//! it in Greek, the language with the longest names.

use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSScrollView, NSTableCellView};

use super::helpers::{self, wait_until};
use super::{check, finish, give_up, snapshot};

fn name() -> &'static str {
    if std::env::var("IDE_SELFTEST").is_ok_and(|scenario| scenario == "settings-sidebar-long") {
        "settings-sidebar-long"
    } else {
        "settings-sidebar"
    }
}

pub(crate) fn run() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    ide_ui_settings::show(crate::context::app().settings(), mtm);
    wait_until(|| ide_ui_settings::selftest::tabs().is_some(), |_| step(0, Vec::new()));
}

/// Opens the page at `index` from the sidebar and looks at it; `wrong` says what the pages before got wrong.
fn step(index: usize, wrong: Vec<String>) {
    let (Some(tabs), Some(window)) = (ide_ui_settings::selftest::tabs(), ide_ui_settings::selftest::window()) else {
        return give_up(name(), "the settings window opens");
    };
    let count = tabs.tabViewItems().count();
    if index < count {
        ide_ui_settings::selftest::select_page(isize::try_from(index).unwrap_or(0));
        return helpers::wait_drawn(&window, move || looked(index, wrong));
    }
    check(
        "every settings page opens from the sidebar, its name whole there and in the title bar, the page as wide as the room beside the sidebar",
        wrong.is_empty() && count >= 6,
        format!("{count} pages, wrong: {wrong:?}"),
    );
    finish(name());
}

fn looked(index: usize, mut wrong: Vec<String>) {
    let (Some(tabs), Some(window), Some(sidebar)) = (
        ide_ui_settings::selftest::tabs(),
        ide_ui_settings::selftest::window(),
        ide_ui_settings::selftest::sidebar(),
    ) else {
        return give_up(name(), "the settings window keeps its sidebar");
    };
    let Some(item) = tabs.tabViewItems().iter().nth(index) else {
        return give_up(name(), "the page is there");
    };
    let label = item.label().to_string();
    if tabs.selectedTabViewItemIndex() != isize::try_from(index).unwrap_or(-1) || window.title().to_string() != label {
        wrong.push(format!("{label}: not shown, title {}", window.title()));
    }
    let row = isize::try_from(index).unwrap_or(0);
    let cut = sidebar
        .viewAtColumn_row_makeIfNecessary(0, row, true)
        .and_then(|cell| cell.downcast::<NSTableCellView>().ok())
        // SAFETY: Reading the cell's label on the main thread, where the cell lives.
        .and_then(|cell| unsafe { cell.textField() })
        .is_none_or(|field| field.fittingSize().width > field.frame().size.width + 0.5);
    if cut {
        wrong.push(format!("{label}: cut in the sidebar"));
    }
    let scroll = item
        .viewController(window.mtm())
        .and_then(|page| page.view().downcast::<NSScrollView>().ok());
    let fits = scroll.is_some_and(|scroll| {
        let room = scroll.contentView().frame().size.width;
        scroll
            .documentView()
            .and_then(|document| document.subviews().firstObject())
            .is_some_and(|page| page.fittingSize().width <= room + 0.5)
    });
    if !fits {
        wrong.push(format!("{label}: wider than the room beside the sidebar"));
    }
    snapshot(&window, &format!("{}-{index}", name()));
    step(index + 1, wrong);
}
