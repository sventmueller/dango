//! The search of the whole conversation, and the field for a search in the bar of a page.

use std::cell::{OnceCell, RefCell};
use std::time::Duration;

use ide_central::model::memory::Found;
use ide_central::wire::{Call, Entries};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::NSObjectProtocol;
use objc2_ui_kit::{UIColor, UIPasteboard, UISearchController, UISearchResultsUpdating};
use splat_i18n::t;

use super::page::{Ask, At, Body, Nothing, Page, entry, small_title};
use super::written;
use crate::appearance::{guarded, ns};
use crate::hub_model::pages::Area;
use crate::later;
use crate::list::{ListController, Row, Section};
use crate::screen;

/// How long the user stops typing before the server searches.
const TYPED: Duration = Duration::from_millis(400);

pub(super) struct Ivars {
    sought: RefCell<String>,
    changed: Box<dyn Fn(&str)>,
    bar: OnceCell<Retained<UISearchController>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Seeker` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionSeeker"]
    #[ivars = Ivars]
    pub(super) struct Seeker;

    unsafe impl NSObjectProtocol for Seeker {}

    unsafe impl UISearchResultsUpdating for Seeker {
        #[unsafe(method(updateSearchResultsForSearchController:))]
        fn update(&self, controller: &UISearchController) {
            guarded((), || {
                let text = controller
                    .searchBar()
                    .text()
                    .map(|text| text.to_string())
                    .unwrap_or_default();
                let text = text.trim().to_owned();
                if *self.ivars().sought.borrow() != text {
                    self.ivars().sought.replace(text.clone());
                    (self.ivars().changed)(&text);
                }
            });
        }
    }
);

impl Seeker {
    /// Tells `changed` what the user looks for with every change of it.
    pub(super) fn new(mtm: MainThreadMarker, changed: impl Fn(&str) + 'static) -> Retained<Seeker> {
        let this = Seeker::alloc(mtm).set_ivars(Ivars {
            sought: RefCell::default(),
            changed: Box::new(changed),
            bar: OnceCell::new(),
        });
        // SAFETY: `init` is NSObject's designated initializer and the ivars are set.
        unsafe { msg_send![super(this), init] }
    }

    /// Puts the field into the bar of `list`, saying `hint` while it is empty.
    pub(super) fn show(&self, list: &ListController, hint: &str) {
        let bar = UISearchController::initWithSearchResultsController(UISearchController::alloc(self.mtm()), None);
        bar.setObscuresBackgroundDuringPresentation(false);
        bar.setSearchResultsUpdater(Some(ProtocolObject::from_ref(self)));
        bar.searchBar().setPlaceholder(Some(&ns(hint)));
        list.navigationItem().setSearchController(Some(&bar));
        list.navigationItem().setHidesSearchBarWhenScrolling(false);
        list.setDefinesPresentationContext(true);
        let _ = self.ivars().bar.set(bar);
    }

    pub(super) fn sought(&self) -> String {
        self.ivars().sought.borrow().clone()
    }

    fn begin(&self) {
        if let Some(bar) = self.ivars().bar.get() {
            bar.searchBar().becomeFirstResponder();
        }
    }
}

struct Talk {
    seeker: OnceCell<Retained<Seeker>>,
}

pub(super) fn page(mtm: MainThreadMarker, at: &At) -> Retained<ListController> {
    let body = Talk {
        seeker: OnceCell::new(),
    };
    let (page, list) = Page::open(mtm, Area::Search.title(), at, body);
    small_title(&list);
    let (weak, shown) = (page.weak(), Weak::from(&*list));
    let seeker = Seeker::new(mtm, move |sought| {
        let (page, list, sought) = (weak.load(), shown.clone(), sought.to_owned());
        later::after(mtm, TYPED, move |_| {
            let is_last = |page: &Page<Talk>| page.body.sought() == sought;
            if let (Some(_), Some(list)) = (page.filter(is_last), list.load()) {
                list.reload(false);
            }
        });
    });
    seeker.show(&list, Area::Search.title());
    let begin = Weak::from(&*seeker);
    // UIKit gives the field the keyboard only once its page stands.
    later::after(mtm, Duration::from_millis(600), move |_| {
        if let Some(seeker) = begin.load() {
            seeker.begin();
        }
    });
    let _ = page.body.seeker.set(seeker);
    list
}

impl Talk {
    fn sought(&self) -> String {
        self.seeker.get().map(|seeker| seeker.sought()).unwrap_or_default()
    }
}

impl Body for Talk {
    /// With what they were found by, as an answer to nothing and one without a hit read differently.
    type What = (String, Entries);
    const FOLLOWS: bool = false;

    fn asks(&self) -> Ask<(String, Entries)> {
        let text = self.sought();
        Box::new(move |asker| {
            if text.is_empty() {
                return Ok((text, Entries::default()));
            }
            let found = asker.read(&Call::SearchTalk { text: text.clone() })?;
            Ok((text, found))
        })
    }

    fn sections(&self, _page: &Page<Talk>, (sought, found): &(String, Entries), list: &ListController) -> Vec<Section> {
        let mtm = list.mtm();
        let rows = found.entries.iter().filter_map(|said| {
            let hit = Found::of(said, sought)?;
            let below = format!("{} · {}", hit.who, written(said.at).date);
            let text = hit.text.clone();
            let copy = screen::action(mtm, t("Kopieren"), Some("doc.on.doc"), move || {
                // SAFETY: the pasteboard is used on the main thread, where the menu runs its actions.
                unsafe { UIPasteboard::generalPasteboard().setString(Some(&ns(&text))) };
            });
            Some(Row {
                menu: vec![copy],
                ..Row::plain(entry(mtm, ("", &UIColor::labelColor()), &hit.text, &below))
            })
        });
        let rows: Vec<Row> = rows.collect();
        if rows.is_empty() {
            return Vec::new();
        }
        let more = t("Es gibt weitere Treffer. Suche genauer, um sie zu sehen.");
        vec![Section {
            footer: found.earlier.then(|| more.to_owned()),
            rows,
            ..Section::default()
        }]
    }

    fn nothing(&self) -> Nothing {
        if self.sought().is_empty() {
            let words = t("Gib oben ein, wonach du im ganzen Gespräch mit der Zentrale suchst.");
            ("magnifyingglass", Area::Search.title(), Some(words))
        } else {
            ("magnifyingglass", t("Im Verlauf steht nichts davon."), None)
        }
    }
}
