//! The third screen: one session's facts. It stays read-only until the app can reach the Mac the session runs on.

use ide_companion::{Kind, Session, Workspace};
use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSIndexPath, NSInteger, NSObjectProtocol};
use objc2_ui_kit::{
    NSIndexPathUIKitAdditions, UIColor, UIListContentConfiguration, UIResponder, UIScrollViewDelegate, UITableView,
    UITableViewCell, UITableViewController, UITableViewDataSource, UITableViewDelegate, UITableViewStyle,
    UIViewController,
};
use splat_i18n::t;

use crate::look::{cell, guarded, ns, status_colour, status_text};

/// A row: its label, its value and the value's colour, where it has one.
type Row = (&'static str, String, Option<Retained<UIColor>>);

pub(crate) struct Ivars {
    rows: Vec<Row>,
}

define_class!(
    // SAFETY: UITableViewController has no subclassing requirements and `DetailController` does not implement Drop.
    #[unsafe(super(UITableViewController, UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionDetail"]
    #[ivars = Ivars]
    pub(crate) struct DetailController;

    unsafe impl NSObjectProtocol for DetailController {}

    unsafe impl UIScrollViewDelegate for DetailController {}

    unsafe impl UITableViewDataSource for DetailController {
        #[unsafe(method(tableView:numberOfRowsInSection:))]
        fn row_count(&self, _table: &UITableView, _section: NSInteger) -> NSInteger {
            guarded(0, || NSInteger::try_from(self.ivars().rows.len()).unwrap_or(0))
        }

        #[unsafe(method_id(tableView:cellForRowAtIndexPath:))]
        fn cell_at(&self, table: &UITableView, path: &NSIndexPath) -> Retained<UITableViewCell> {
            let mtm = self.mtm();
            guarded(UITableViewCell::new(mtm), || self.row(table, path, mtm))
        }
    }

    unsafe impl UITableViewDelegate for DetailController {
        #[unsafe(method(tableView:shouldHighlightRowAtIndexPath:))]
        fn highlights(&self, _table: &UITableView, _path: &NSIndexPath) -> bool {
            false
        }
    }
);

fn rows(workspace: &Workspace, session: &Session) -> Vec<Row> {
    let (kind, step) = match session.kind {
        Kind::Terminal => (t("Terminal"), t("Befehl")),
        Kind::Agent => (t("Agent"), t("Schritt")),
        Kind::Order => (t("Auftrag"), t("Schritt")),
    };
    let mut rows = vec![
        (
            t("Status"),
            status_text(session.status).to_owned(),
            Some(status_colour(session.status)),
        ),
        (t("Art"), kind.to_owned(), None),
        (step, session.detail.clone(), None),
    ];
    if let Some(agent) = &session.agent {
        rows.push((t("Agent"), capitalised(agent), None));
    }
    rows.push((t("Ordner"), workspace.path.clone(), None));
    if let Some(server) = &workspace.remote {
        rows.push((t("Server"), server.clone(), None));
    }
    rows
}

fn capitalised(id: &str) -> String {
    let mut chars = id.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

impl DetailController {
    pub(crate) fn new(mtm: MainThreadMarker, workspace: &Workspace, session: &Session) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            rows: rows(workspace, session),
        });
        // SAFETY: `initWithStyle:` is UITableViewController's designated initializer and the ivars are set.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithStyle: UITableViewStyle::InsetGrouped] };
        this.setTitle(Some(&ns(&session.title)));
        this
    }

    fn row(&self, table: &UITableView, path: &NSIndexPath, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
        let content = UIListContentConfiguration::valueCellConfiguration(mtm);
        if let Some((label, value, colour)) = usize::try_from(path.row()).ok().and_then(|n| self.ivars().rows.get(n)) {
            content.setText(Some(&ns(label)));
            content.setSecondaryText(Some(&ns(value)));
            if let Some(colour) = colour {
                content.secondaryTextProperties().setColor(colour);
            }
        }
        cell(table, &content, false, mtm)
    }
}
