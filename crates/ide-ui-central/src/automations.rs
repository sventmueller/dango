//! What stands beside the conversation: the automations and their runs, below what of them the user wants to see.

#[cfg(feature = "selftest")]
mod selftest_probe;

use std::cell::OnceCell;

use ide_central::model::runs::{Filter, Period};
use ide_ui_common::style::{self, space};
use ide_ui_common::util::{activate, auto_layout, guarded, ns, set_label};
use ide_ui_common::workspace_host::WorkspaceId;
use ide_ui_common::{build, ui_size};
use ide_ui_settings::form;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSControlSize, NSLayoutConstraintOrientation, NSPopUpButton, NSStackViewDistribution, NSTextField, NSView,
};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::t;

use crate::overview::OverviewView;

/// The room at both sides of the controls, that of the list's boxes.
const MARGIN: f64 = 12.0;

pub struct Ivars {
    list: Retained<OverviewView>,
    menus: OnceCell<(Retained<NSPopUpButton>, Retained<NSPopUpButton>)>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `AutomationsView` does not implement Drop; objc2 drops its
    // ivars.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECentralAutomations"]
    #[ivars = Ivars]
    pub struct AutomationsView;

    unsafe impl NSObjectProtocol for AutomationsView {}

    impl AutomationsView {
        #[unsafe(method(ideAutomationsChoice:))]
        fn choice_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.take_choice());
        }
    }
);

impl AutomationsView {
    /// The view for the inspector of the window `workspace`.
    pub fn new(mtm: MainThreadMarker, workspace: WorkspaceId) -> Retained<AutomationsView> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            list: OverviewView::runs(mtm, workspace),
            menus: OnceCell::new(),
        });
        // SAFETY: NSView's plain initializer, called once on the newly allocated view.
        let this: Retained<AutomationsView> = unsafe { msg_send![super(this), init] };
        this.build(mtm);
        this
    }

    fn build(&self, mtm: MainThreadMarker) {
        let list = &self.ivars().list;
        let (filter, period) = list.chosen();
        let filter = self.menu(
            Filter::ALL.map(Filter::title),
            Filter::ALL.iter().position(|one| *one == filter),
            t("Was die Liste zeigt"),
        );
        let period = self.menu(
            Period::ALL.map(Period::title),
            Period::ALL.iter().position(|one| *one == period),
            t("Zeitraum"),
        );
        let title = heading(mtm);
        let menus = build::row(mtm, space::S, &[&filter, &period]);
        menus.setDistribution(NSStackViewDistribution::FillEqually);
        for view in [&**title as &NSView, &menus, list] {
            self.addSubview(view);
        }
        auto_layout(&[&title, &menus, list]);
        let guide = self.safeAreaLayoutGuide();
        for view in [&**title as &NSView, &menus] {
            activate([
                (view.leadingAnchor()).constraintEqualToAnchor_constant(&self.leadingAnchor(), MARGIN),
                (view.trailingAnchor()).constraintEqualToAnchor_constant(&self.trailingAnchor(), -MARGIN),
            ]);
        }
        activate([
            (title.topAnchor()).constraintEqualToAnchor_constant(&guide.topAnchor(), space::M),
            (menus.topAnchor()).constraintEqualToAnchor_constant(&title.bottomAnchor(), space::S),
            list.topAnchor().constraintEqualToAnchor(&menus.bottomAnchor()),
            list.leadingAnchor().constraintEqualToAnchor(&self.leadingAnchor()),
            list.trailingAnchor().constraintEqualToAnchor(&self.trailingAnchor()),
            list.bottomAnchor().constraintEqualToAnchor(&self.bottomAnchor()),
        ]);
        let _ = self.ivars().menus.set((filter, period));
    }

    /// A menu that gives way in the narrowest inspector, where its title is cut.
    fn menu(&self, titles: [&'static str; 4], chosen: Option<usize>, label: &str) -> Retained<NSPopUpButton> {
        let target = (self as &AnyObject, sel!(ideAutomationsChoice:));
        let menu = form::popup(self.mtm(), target, titles, chosen.unwrap_or_default());
        ui_size::follow_control_size(&menu, NSControlSize::Small);
        ui_size::set_font(&menu, &style::small_system());
        menu.setContentCompressionResistancePriority_forOrientation(100.0, NSLayoutConstraintOrientation::Horizontal);
        set_label(&menu, Some(label));
        menu.setToolTip(Some(&ns(label)));
        menu
    }

    fn take_choice(&self) {
        let Some((filter, period)) = self.ivars().menus.get() else {
            return;
        };
        let at = |menu: &NSPopUpButton| usize::try_from(menu.indexOfSelectedItem()).unwrap_or_default();
        let chosen = Filter::ALL.get(at(filter)).copied().unwrap_or_default();
        period.setEnabled(chosen.is_timed());
        let since = Period::ALL.get(at(period)).copied().unwrap_or_default();
        self.ivars().list.choose_runs((chosen, since));
    }
}

fn heading(mtm: MainThreadMarker) -> Retained<NSTextField> {
    let heading = ide_ui_common::util::label(mtm, t("Automationen"));
    ui_size::set_font(&heading, &objc2_app_kit::NSFont::boldSystemFontOfSize(style::HEADING));
    heading.setTextColor(Some(&ide_ui_common::paint::text()));
    heading
}
