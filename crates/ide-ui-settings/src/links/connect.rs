//! The sheet that connects two servers: which ones, and for each direction in which projects the asking one sees how the
//! other stands.

use std::cell::{Cell, OnceCell, RefCell};

use ide_core::explain::Explained;
use ide_peering::wire::{Right, ServerGrant, Servers};
use ide_ui_common::style::{self, space};
use ide_ui_common::util::{flipped, guarded, ns, pin_edges, set_action, set_label};
use ide_ui_common::{build, scale};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSButton, NSControlSize, NSFont, NSPopUpButton, NSProgressIndicator, NSScrollView, NSStackView, NSTextField,
    NSView, NSWindow,
};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::t;

use super::LinksSection;
use crate::form;
use crate::form::sheet::{self as frame, INSET, WIDTH};
use crate::model::links::{self, Introduction, Place, right_words};
use crate::model::named::no_project;

/// How high the projects of a direction may stand before they scroll.
const TALLEST: f64 = 120.0;

pub(crate) struct Ivars {
    section: Weak<LinksSection>,
    places: Vec<Place>,
    fields: OnceCell<Fields>,
    /// The two chosen, by their places among those that are ready.
    chosen: Cell<(usize, usize)>,
    /// What each of the chosen servers lets the other see.
    ways: RefCell<Vec<Way>>,
    asks: Cell<bool>,
}

struct Fields {
    window: Retained<NSWindow>,
    content: Retained<NSStackView>,
    one: Retained<NSPopUpButton>,
    other: Retained<NSPopUpButton>,
    /// Holds the two directions.
    ways: Retained<NSStackView>,
    problem: Retained<NSTextField>,
    spinner: Retained<NSProgressIndicator>,
    go: Retained<NSButton>,
}

/// The direction to a server.
struct Way {
    sees: Retained<NSButton>,
    /// A checkbox for each project, by its id.
    projects: Vec<(String, Retained<NSButton>)>,
}

impl Way {
    fn is_on(&self) -> bool {
        self.sees.state() != 0
    }

    fn grants(&self) -> Vec<ServerGrant> {
        let chosen = self
            .projects
            .iter()
            .filter(|(_, choice)| self.is_on() && choice.state() != 0);
        let grants = chosen.map(|(project, _)| ServerGrant {
            project: project.clone(),
            rights: vec![Right::State],
        });
        grants.collect()
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `ConnectSheet` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEServerLinksSheet"]
    #[ivars = Ivars]
    pub(crate) struct ConnectSheet;

    unsafe impl NSObjectProtocol for ConnectSheet {}

    impl ConnectSheet {
        #[unsafe(method(ideLinksSheetServer:))]
        fn server_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let place = form::chosen(sender).unwrap_or(0);
                let first = self.partners(place).first().copied().unwrap_or(place);
                self.choose((place, first));
            });
        }

        #[unsafe(method(ideLinksSheetPartner:))]
        fn partner_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let (one, other) = self.ivars().chosen.get();
                let chosen = form::chosen(sender).and_then(|place| self.partners(one).get(place).copied());
                self.choose((one, chosen.unwrap_or(other)));
            });
        }

        #[unsafe(method(ideLinksSheetSees:))]
        fn sees_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.show(None));
        }

        #[unsafe(method(ideLinksSheetGo:))]
        fn go_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                // Ending the sheet lets go of it.
                let me = self.retain();
                me.go();
            });
        }

        #[unsafe(method(ideLinksSheetCancel:))]
        fn cancel_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let me = self.retain();
                me.end(me.ivars().asks.get());
            });
        }
    }
);

impl ConnectSheet {
    /// None where no two of `places` can be connected.
    pub(super) fn new(section: &LinksSection, places: Vec<Place>) -> Option<Retained<ConnectSheet>> {
        let chosen = links::first_partners(&links::ready(&places))?;
        let this = Self::alloc(section.mtm()).set_ivars(Ivars {
            section: Weak::from(section),
            places,
            fields: OnceCell::new(),
            chosen: Cell::new(chosen),
            ways: RefCell::default(),
            asks: Cell::new(false),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let sheet: Retained<ConnectSheet> = unsafe { msg_send![super(this), init] };
        let _ = sheet.ivars().fields.set(Fields::new(&sheet));
        sheet.choose(chosen);
        Some(sheet)
    }

    pub(super) fn begin(&self, parent: &NSWindow) {
        if let Some(fields) = self.ivars().fields.get() {
            parent.beginSheet_completionHandler(&fields.window, None);
        }
    }

    fn end(&self, connected: bool) {
        if let Some(fields) = self.ivars().fields.get() {
            frame::end(&fields.window);
        }
        if let Some(section) = self.ivars().section.load() {
            section.sheet_ended(connected);
        }
    }

    fn partners(&self, one: usize) -> Vec<usize> {
        links::partners(&links::ready(&self.ivars().places), one)
    }

    /// Offers the servers that fit the first of `chosen` and what either may see of the other.
    fn choose(&self, chosen: (usize, usize)) {
        let ivars = self.ivars();
        let Some(fields) = ivars.fields.get() else { return };
        ivars.chosen.set(chosen);
        let ready = links::ready(&ivars.places);
        let partners = self.partners(chosen.0);
        fields.other.removeAllItems();
        if let Some(menu) = fields.other.menu() {
            for (place, _) in partners.iter().filter_map(|place| ready.get(*place)) {
                // Straight into the menu, as the button drops a title it has already and two servers may share a name.
                let item = objc2_app_kit::NSMenuItem::new(self.mtm());
                item.setTitle(&ns(&place.name));
                menu.addItem(&item);
            }
        }
        let picked = partners.iter().position(|place| *place == chosen.1);
        form::choose(&fields.other, picked.unwrap_or(0));
        for view in &fields.ways.arrangedSubviews() {
            view.removeFromSuperview();
        }
        let mut ways = Vec::new();
        if let (Some(one), Some(other)) = (ready.get(chosen.0), ready.get(chosen.1)) {
            for (asker, asked) in [(one, other), (other, one)] {
                let (view, way) = self.way(asker, asked);
                fields.ways.addArrangedSubview(&view);
                ways.push(way);
            }
        }
        *ivars.ways.borrow_mut() = ways;
        self.show(None);
    }

    /// The choices for what `asker` sees of `asked`.
    fn way(&self, asker: &(&Place, &Servers), asked: &(&Place, &Servers)) -> (Retained<NSView>, Way) {
        let mtm = self.mtm();
        let way = format!("{} → {}", asker.0.name, asked.0.name);
        let title = build::wrapping(mtm, &way);
        title.setFont(Some(&NSFont::boldSystemFontOfSize(style::BODY)));
        let (name, explanation) = right_words(&Right::State);
        let sees = build::checkbox(mtm, name);
        sees.setState(isize::from(links::preselected(asker.1, asked.1)));
        set_action(&sees, self, sel!(ideLinksSheetSees:));
        set_label(&sees, Some(&format!("{name}, {way}")));
        let explanation = form::note_field(mtm, explanation, WIDTH);
        let projects: Vec<_> = (asked.1.projects.iter())
            .map(|project| {
                let choice = build::checkbox(mtm, &project.name);
                set_action(&choice, self, sel!(ideLinksSheetSees:));
                (project.project.clone(), choice)
            })
            .collect();
        let list: Retained<NSView> = if projects.is_empty() {
            let none = no_project(&asked.0.named());
            form::note_field(mtm, &none, WIDTH).into_super().into_super()
        } else {
            let choices: Vec<&NSView> = projects.iter().map(|(_, choice)| &***choice as &NSView).collect();
            scrolling(mtm, &choices, TALLEST)
        };
        let view = build::column(mtm, space::S, &[&title, &sees, &explanation, &list]);
        (view.into_super(), Way { sees, projects })
    }

    /// Shows the sheet as it is now, with what is wrong.
    fn show(&self, problem: Option<&str>) {
        let ivars = self.ivars();
        let Some(fields) = ivars.fields.get() else { return };
        let asks = ivars.asks.get();
        fields.one.setEnabled(!asks);
        fields.other.setEnabled(!asks);
        fields.go.setEnabled(!asks);
        for way in ivars.ways.borrow().iter() {
            way.sees.setEnabled(!asks);
            for (_, choice) in &way.projects {
                choice.setEnabled(!asks && way.is_on());
            }
        }
        build::spin(&fields.spinner, asks);
        fields.problem.setStringValue(&ns(problem.unwrap_or_default()));
        fields.problem.setHidden(problem.is_none());
        frame::fit(&fields.window, &fields.content);
        if let Some(why) = problem {
            ide_ui_common::panel::announce(self.mtm(), why);
        }
    }

    fn go(&self) {
        let ivars = self.ivars();
        if ivars.asks.get() {
            return;
        }
        let ready = links::ready(&ivars.places);
        let (one, other) = ivars.chosen.get();
        let (Some((one, _)), Some((other, _))) = (ready.get(one), ready.get(other)) else {
            return;
        };
        let introduction = {
            let ways = ivars.ways.borrow();
            let [to_other, to_one] = ways.as_slice() else { return };
            if ways
                .iter()
                .any(|way| way.is_on() && way.grants().is_empty() && !way.projects.is_empty())
            {
                drop(ways);
                return self.show(Some(t(
                    "Wähle für „Stand sehen“ mindestens ein Projekt aus oder schalte es für diese Richtung aus.",
                )));
            }
            Introduction {
                places: [one.key.clone(), other.key.clone()],
                allowed: [to_one.grants(), to_other.grants()],
            }
        };
        ivars.asks.set(true);
        self.show(None);
        let me = Weak::from(self);
        let then = move |connected: Result<(), Explained>| {
            // Without the sheet the user gave up; what was connected all the same shows on the page.
            let Some(me) = me.load() else { return };
            me.ivars().asks.set(false);
            match connected {
                Ok(()) => me.end(true),
                Err(Explained(why)) => me.show(Some(&why)),
            }
        };
        if let Some(section) = ivars.section.load() {
            section.with_host(|host| host.introduce_servers(introduction, Box::new(then)));
        }
    }
}

/// The checkboxes `choices` one under another, which scroll where they would be higher than `tallest`.
pub(super) fn scrolling(mtm: MainThreadMarker, choices: &[&NSView], tallest: f64) -> Retained<NSView> {
    let column = build::column(mtm, space::XS, choices);
    column.setEdgeInsets(build::insets(0.0, space::SECTION, 0.0, 0.0));
    let height = column.fittingSize().height;
    if height <= tallest {
        return column.into_super();
    }
    let document = flipped(mtm);
    document.setTranslatesAutoresizingMaskIntoConstraints(false);
    document.addSubview(&column);
    pin_edges(&column, &document);
    let scroll = NSScrollView::new(mtm);
    scroll.setHasVerticalScroller(true);
    scroll.setDrawsBackground(false);
    scroll.setDocumentView(Some(&document));
    build::fixed_width(&scroll, WIDTH);
    scroll.heightAnchor().constraintEqualToConstant(tallest).setActive(true);
    let clip = scroll.contentView();
    ide_ui_common::util::activate([
        document.topAnchor().constraintEqualToAnchor(&clip.topAnchor()),
        document.leadingAnchor().constraintEqualToAnchor(&clip.leadingAnchor()),
        document.widthAnchor().constraintEqualToAnchor(&clip.widthAnchor()),
    ]);
    scroll.into_super()
}

impl Fields {
    fn new(sheet: &ConnectSheet) -> Fields {
        let mtm = sheet.mtm();
        let ivars = sheet.ivars();
        let words = t("Server verbinden");
        let heading = build::wrapping(mtm, words);
        heading.setFont(Some(&NSFont::boldSystemFontOfSize(style::PAGE_HEADING)));
        let note = form::note_field(
            mtm,
            t(
                "Beide Server erreichen einander danach selbst über Tailscale. Du kannst alles später ändern oder trennen.",
            ),
            WIDTH,
        );
        let names = links::ready(&ivars.places)
            .into_iter()
            .map(|(place, _)| place.name.clone());
        let one = form::popup(mtm, (sheet, sel!(ideLinksSheetServer:)), names, ivars.chosen.get().0);
        set_label(&one, Some(t("Server")));
        let none: [&str; 0] = [];
        let other = form::popup(mtm, (sheet, sel!(ideLinksSheetPartner:)), none, 0);
        set_label(&other, Some(t("Verbinden mit")));
        let grid = frame::grid(mtm);
        frame::add_line(&grid, t("Server"), &one);
        frame::add_line(&grid, t("Verbinden mit"), &other);
        let ways = build::column(mtm, space::SECTION, &[]);
        let problem = form::problem(mtm);
        problem.setPreferredMaxLayoutWidth(WIDTH);
        let spinner = build::spinner(mtm, NSControlSize::Small);
        let cancel = build::button(mtm, t("Abbrechen"), sheet, sel!(ideLinksSheetCancel:));
        cancel.setKeyEquivalent(&ns("\u{1b}"));
        let go = build::button(mtm, t("Verbinden"), sheet, sel!(ideLinksSheetGo:));
        go.setKeyEquivalent(&ns("\r"));
        let buttons = build::row(mtm, space::M, &[&build::spacer(mtm), &spinner, &cancel, &go]);
        build::fixed_width(&buttons, WIDTH);
        let content = build::column(
            mtm,
            space::SECTION,
            &[&heading, &note, &grid, &ways, &problem, &buttons],
        );
        scale::set_room_after(&content, space::S, &heading);
        content.setEdgeInsets(build::even_insets(INSET));
        build::fixed_width(&content, WIDTH + 2.0 * INSET);
        let window = frame::window(mtm);
        window.setTitle(&ns(words));
        window.setContentView(Some(&content));
        scale::follow(&content);
        Fields {
            window,
            content,
            one,
            other,
            ways,
            problem,
            spinner,
            go,
        }
    }
}
