//! The `settings-sidebar` scenario: every page of the settings window opens from its sidebar, which shows each page's
//! name whole, and fits the window's width beside it, the page's name in the title bar. `settings-sidebar-long` runs
//! it in Greek, the language with the longest names.

use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSScrollView, NSTableCellView, NSTableView, NSView, NSWindow, NSWindowButton};
use objc2_foundation::NSRect;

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
    if index == 0
        && let Err(why) = lined_up(&window, &sidebar)
    {
        wrong.push(why);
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

/// Whether the sidebar's symbols stand in one column under the window's close button and its first row starts right
/// under the title bar, not beneath it, where macOS blurs and fades it.
fn lined_up(window: &NSWindow, sidebar: &NSTableView) -> Result<(), String> {
    let in_window = |view: &NSView| view.convertRect_toView(view.bounds(), None);
    let close = window
        .standardWindowButton(NSWindowButton::CloseButton)
        .map(|button| in_window(&button))
        .ok_or("no close button")?;
    let icon = sidebar
        .viewAtColumn_row_makeIfNecessary(0, 0, true)
        .and_then(|cell| cell.downcast::<NSTableCellView>().ok())
        // SAFETY: Reading the cell's image view on the main thread, where the cell lives.
        .and_then(|cell| unsafe { cell.imageView() })
        .map(|icon| in_window(&icon))
        .ok_or("no symbol in the first sidebar row")?;
    let row: NSRect = sidebar.convertRect_toView(sidebar.rectOfRow(0), None);
    let centre = |rect: NSRect| rect.origin.x + rect.size.width / 2.0;
    let off = centre(icon) - centre(close);
    let bar = window.contentLayoutRect();
    let gap = bar.origin.y + bar.size.height - (row.origin.y + row.size.height);
    let height = sidebar.rowHeight();
    if off.abs() > 1.0 || !(0.0..=12.0).contains(&gap) || (height - 28.0).abs() > 0.5 {
        return Err(format!(
            "sidebar: symbols {off:.1} pt beside the close button, first row {gap:.1} pt below the title bar, rows {height:.1} pt"
        ));
    }
    Ok(())
}
