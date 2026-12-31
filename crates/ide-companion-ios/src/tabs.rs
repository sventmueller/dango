//! The window's root: the central workspace and the workspaces side by side in a tab bar (docs/phase-43.md, E650).
//! While no paired Mac has a central workspace, the workspaces stand alone without a bar.

use std::cell::OnceCell;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_foundation::{NSArray, NSNotificationCenter, NSObjectProtocol};
use objc2_ui_kit::{UIImage, UINavigationController, UIResponder, UITabBarController, UITabBarItem, UIViewController};
use splat_i18n::t;

use crate::appearance::{guarded, ns};
use crate::hub::{self, HubController};
use crate::hub_model::Standing;
use crate::hub_model::pages::Area;
use crate::signals::{BECAME_ACTIVE, HUB_CHANGED, REFRESH_MACS};
use crate::workspaces::WorkspacesController;
use crate::{hub_link, later};

/// What `-open` names the hub by; after a slash come one of its pages, `entry/<id>` for an entry
/// of its conversation, or `end` for the end of it.
const HUB: &str = "hub";

/// Until a page that just opened has its rows laid out.
const LAID_OUT: Duration = Duration::from_millis(500);

struct Parts {
    list: Retained<WorkspacesController>,
    workspaces: Retained<UINavigationController>,
    page: Retained<HubController>,
    hub: Retained<UINavigationController>,
}

#[derive(Default)]
pub(crate) struct Ivars {
    parts: OnceCell<Parts>,
}

define_class!(
    // SAFETY: UITabBarController has no subclassing requirements and `TabsController` does not implement Drop.
    #[unsafe(super(UITabBarController, UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionTabs"]
    #[ivars = Ivars]
    pub(crate) struct TabsController;

    unsafe impl NSObjectProtocol for TabsController {}

    impl TabsController {
        #[unsafe(method(hubChanged:))]
        fn hub_changed(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.follow());
        }

        /// The badge tells what waits also while the workspaces show.
        #[unsafe(method(lookAgain:))]
        fn look_again(&self, _sender: Option<&AnyObject>) {
            guarded((), || hub_link::refresh_all(self.mtm()));
        }
    }
);

impl TabsController {
    /// The root, starting on the central workspace where an earlier run knew one.
    pub(crate) fn new(mtm: MainThreadMarker, demo: bool) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars::default());
        // SAFETY: `init` calls UITabBarController's designated initializer and the ivars are set.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let list = WorkspacesController::new(mtm, demo);
        let page = HubController::new(mtm, list.opens());
        let tab = |root: &UIViewController, (title, symbol): (&str, &str)| {
            let navigation =
                UINavigationController::initWithRootViewController(UINavigationController::alloc(mtm), root);
            navigation.navigationBar().setPrefersLargeTitles(true);
            let image = UIImage::systemImageNamed(&ns(symbol));
            let item = UITabBarItem::initWithTitle_image_selectedImage(
                UITabBarItem::alloc(mtm),
                Some(&ns(title)),
                image.as_deref(),
                None,
            );
            // SAFETY: the item belongs to this controller alone.
            unsafe { navigation.setTabBarItem(Some(&item)) };
            navigation
        };
        let parts = Parts {
            workspaces: tab(&list, (t("Arbeitsbereiche"), "folder")),
            hub: tab(&page, hub::tab()),
            list,
            page,
        };
        this.show(&[&parts.workspaces]);
        let _ = this.ivars().parts.set(parts);
        for (name, selector) in [
            (HUB_CHANGED, sel!(hubChanged:)),
            (REFRESH_MACS, sel!(lookAgain:)),
            (BECAME_ACTIVE, sel!(lookAgain:)),
        ] {
            // SAFETY: the controller answers both selectors; the center holds observers weakly since iOS 9.
            unsafe {
                NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                    &this,
                    selector,
                    Some(&ns(name)),
                    None,
                );
            }
        }
        hub_link::open(mtm);
        this.follow();
        this.select_hub();
        this
    }

    fn show(&self, tabs: &[&UINavigationController]) {
        let tabs: Vec<&UIViewController> = tabs.iter().map(|tab| &***tab).collect();
        self.setViewControllers(Some(&NSArray::from_slice(&tabs)));
        self.setTabBarHidden(tabs.len() < 2);
    }

    fn has_hub(&self) -> bool {
        self.viewControllers().is_some_and(|tabs| tabs.len() > 1)
    }

    /// Has the bar offer the hub while there is one, and says how much waits there. A hub that comes or goes does not
    /// take the user away from what they look at.
    fn follow(&self) {
        let Some(parts) = self.ivars().parts.get() else { return };
        let state = hub_link::with_hub(self.mtm(), |hub| {
            let there = hub.held().is_some() || *hub.standing() == Standing::Ready;
            (there, hub.waiting())
        });
        let Some((there, waiting)) = state else { return };
        let has = self.has_hub();
        if there && !has {
            self.show(&[&parts.hub, &parts.workspaces]);
            self.setSelectedIndex(1);
        } else if !there && has && parts.hub.viewControllers().len() < 2 {
            self.show(&[&parts.workspaces]);
        }
        if let Some(item) = parts.hub.tabBarItem() {
            item.setBadgeValue(waiting.map(|waiting| ns(&waiting.to_string())).as_deref());
        }
    }

    fn select_hub(&self) {
        if self.has_hub() {
            self.setSelectedIndex(0);
        }
    }

    /// The list of workspaces, in front.
    pub(crate) fn workspaces(&self) -> Option<&WorkspacesController> {
        let parts = self.ivars().parts.get()?;
        self.setSelectedIndex(usize::from(self.has_hub()));
        Some(&parts.list)
    }

    /// Shows what a widget's link or `-open` names.
    pub(crate) fn open(&self, path: &str) {
        let (first, rest) = path
            .split_once('/')
            .map_or((path, None), |(first, rest)| (first, Some(rest)));
        if first == HUB && self.has_hub() {
            self.select_hub();
            if let (Some(rest), Some(parts)) = (rest, self.ivars().parts.get()) {
                let (page, rest) = (parts.page.clone(), rest.to_owned());
                later::after(self.mtm(), LAID_OUT, move |_| match Area::named(&rest) {
                    Some((area, id)) => page.show_area(area, id, false),
                    None => match rest.strip_prefix("entry/").and_then(|id| id.parse().ok()) {
                        Some(id) => page.seek(id),
                        None => page.show_end(),
                    },
                });
            }
        } else if let Some(list) = self.workspaces() {
            if let Some(navigation) = list.navigationController() {
                navigation.popToRootViewControllerAnimated(false);
            }
            list.open(path);
        }
    }
}
