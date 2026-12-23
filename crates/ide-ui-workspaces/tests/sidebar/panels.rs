//! A workspace's panel in the list's place: its title, content and buttons, swapping them for another panel's, the
//! way back, and the list again without a panel.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

use ide_ui_workspaces::{Panel, PanelView};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message, sel};
use objc2_app_kit::{NSButton, NSScrollView, NSView};

use crate::fixture::{Fixture, Heard, button, click, find, shows, workspace};

pub(crate) fn run(mtm: MainThreadMarker) {
    let fixture = Fixture::new(mtm);
    fixture.show(&[workspace(2, "dango", "Repos/dango", Some("main"))], Some(2));
    let list = find::<NSScrollView>(&fixture.container).expect("the list scrolls");
    let back = button(&fixture.container, sel!(termSidebarBack:));
    assert!(fixture.sidebar.shown_panel().is_none(), "the list shows at first");
    assert!(shows(&list) && !shows(&back));

    fixture.sidebar.go_back();
    assert!(fixture.take().is_empty(), "without panels the way back tells nobody");

    let heard = fixture.heard.clone();
    fixture
        .sidebar
        .on_panel_toggle(move |id, panel| heard.borrow_mut().push(Heard::Toggled(id, panel)));
    let (git, git_button) = (NSView::new(mtm), NSButton::new(mtm));
    fixture
        .sidebar
        .set_panel(Some(panel(2, Panel::Git, "Git", &git, &git_button)));
    fixture.lay_out();
    assert_eq!(fixture.sidebar.shown_panel(), Some((2, Panel::Git, "Git".to_string())));
    assert!(!shows(&list) && shows(&back), "the panel takes the list's place");
    assert!(shows(&git) && shows(&git_button), "the panel shows with its buttons");
    assert!(
        git.window()
            .is_some_and(|window| std::ptr::eq(&*window, &*fixture.window)),
        "the panel's view is in the sidebar's window"
    );
    let page = parent(&git).expect("the panel has a place");
    assert!(
        (git.frame().size.width - page.frame().size.width).abs() < 0.5,
        "the panel fills its place"
    );

    fixture
        .sidebar
        .set_panel(Some(panel(2, Panel::Git, "Git · main", &git, &git_button)));
    assert_eq!(
        fixture.sidebar.shown_panel().map(|(_, _, title)| title),
        Some("Git · main".to_string()),
        "the same panel takes a new title"
    );
    assert!(
        parent(&git).is_some_and(|again| std::ptr::eq(&*again, &*page)),
        "and stays in its place"
    );
    assert!(parent(&git_button).is_some(), "its buttons stay");

    let (files, files_button) = (NSView::new(mtm), NSButton::new(mtm));
    fixture
        .sidebar
        .set_panel(Some(panel(2, Panel::Files, "Files", &files, &files_button)));
    assert_eq!(
        fixture.sidebar.shown_panel(),
        Some((2, Panel::Files, "Files".to_string()))
    );
    assert!(
        parent(&git).is_none() && parent(&git_button).is_none(),
        "the panel before goes"
    );
    assert!(shows(&files) && shows(&files_button), "the new panel shows");

    click(&back);
    fixture.sidebar.go_back();
    assert_eq!(
        fixture.take(),
        [Heard::Toggled(2, Panel::Files), Heard::Toggled(2, Panel::Files)],
        "the way back closes the panel that shows"
    );

    fixture.sidebar.set_panel(Some(PanelView {
        workspace: 2,
        panel: Panel::Git,
        title: "Git".into(),
        content: None,
        accessory: None,
    }));
    assert!(
        parent(&files).is_none() && parent(&files_button).is_none(),
        "a panel of another window shows nothing"
    );
    assert!(shows(&back), "but keeps the way back");

    fixture
        .sidebar
        .set_panel(Some(panel(2, Panel::Files, "Files", &files, &files_button)));
    fixture.sidebar.set_panel(None);
    assert!(
        fixture.sidebar.shown_panel().is_none(),
        "without a panel the list shows again"
    );
    assert!(shows(&list) && !shows(&back));
    assert!(
        parent(&files).is_none() && parent(&files_button).is_none(),
        "the panel is let go of"
    );
}

fn panel(workspace: u64, panel: Panel, title: &str, content: &NSView, accessory: &NSView) -> PanelView {
    PanelView {
        workspace,
        panel,
        title: title.into(),
        content: Some(content.retain()),
        accessory: Some(accessory.retain()),
    }
}

fn parent(view: &NSView) -> Option<Retained<NSView>> {
    // SAFETY: Asking a view for its superview on the main thread, where views live.
    unsafe { view.superview() }
}
