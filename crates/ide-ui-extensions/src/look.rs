//! The settings of the look: the system's colours or a theme, one or a pair, file icons and transparency. Each change
//! shows in every window at once; the app stores it and keeps the windows in step with other Macs.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use ide_extensions::Kind;
use ide_theme::{Area, MOST_TRANSPARENT, Transparency};
use ide_ui_common::appearance::Wish;
use ide_ui_common::paint;
use ide_ui_common::theme::{self, Look};
use ide_ui_common::util::{Observation, fixed_size, guarded, label, ns, set_action, set_label};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSButton, NSControlSize, NSEvent, NSEventType, NSLayoutAttribute, NSMenu, NSMenuDelegate,
    NSMenuItem, NSPopUpButton, NSSlider, NSStackView, NSSwitch, NSTextAlignment, NSTextField,
    NSUserInterfaceLayoutOrientation, NSView, NSWorkspace,
};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::{t, tf};

use crate::host::{Known, Row, Section, host};
use crate::model::{self, Limit, Shown};
use crate::preview::Preview;
use crate::state::{self, State};

const SLIDER: f64 = 170.0;
const FIELD: f64 = 44.0;
const PREVIEW: (f64, f64) = (496.0, 132.0);
const LEFT_ARROW: u16 = 123;
const RIGHT_ARROW: u16 = 124;
const DOWN_ARROW: u16 = 125;
const UP_ARROW: u16 = 126;

define_class!(
    // SAFETY: NSSlider has no requirements a subclass of it breaks here, and `PercentSlider` does not implement Drop.
    /// A slider whose arrow keys and VoiceOver steps move it by one, where AppKit's own jump by a tenth.
    #[unsafe(super(NSSlider))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEPercentSlider"]
    struct PercentSlider;

    unsafe impl NSObjectProtocol for PercentSlider {}

    impl PercentSlider {
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            guarded((), || match event.keyCode() {
                LEFT_ARROW | DOWN_ARROW => self.step(-1.0),
                RIGHT_ARROW | UP_ARROW => self.step(1.0),
                // SAFETY: The overridden method with its own argument.
                _ => unsafe { msg_send![super(self), keyDown: event] },
            });
        }

        #[unsafe(method(accessibilityPerformIncrement))]
        fn increment(&self) -> bool {
            guarded(false, || {
                self.step(1.0);
                true
            })
        }

        #[unsafe(method(accessibilityPerformDecrement))]
        fn decrement(&self) -> bool {
            guarded(false, || {
                self.step(-1.0);
                true
            })
        }
    }
);

impl PercentSlider {
    fn new(mtm: MainThreadMarker) -> Retained<PercentSlider> {
        let this = PercentSlider::alloc(mtm).set_ivars(());
        // SAFETY: NSView's initializer, which NSSlider inherits, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    fn step(&self, by: f64) {
        self.setDoubleValue(self.doubleValue().round() + by);
        // SAFETY: The slider's own action and target, which `set_action` checked against each other.
        unsafe { self.sendAction_to(self.action(), self.target().as_deref()) };
    }
}

struct Controls {
    kind: Retained<NSPopUpButton>,
    appearance: Retained<NSPopUpButton>,
    single: Retained<NSPopUpButton>,
    single_line: Retained<NSView>,
    follow: Retained<NSSwitch>,
    light: Retained<NSPopUpButton>,
    dark: Retained<NSPopUpButton>,
    raise: Retained<NSSwitch>,
    icons: Retained<NSPopUpButton>,
    /// What is chosen but not installed on this Mac.
    missing_theme: Retained<NSTextField>,
    missing_icons: Retained<NSTextField>,
    amounts: [Amount; 2],
    preview: Retained<Preview>,
}

/// How transparent an area is: a slider, its value to type, and what limits it.
struct Amount {
    area: Area,
    slider: Retained<PercentSlider>,
    percent: Retained<NSTextField>,
    line: Retained<NSView>,
    limit: Retained<NSTextField>,
}

impl Amount {
    fn title(&self) -> &'static str {
        title_of(self.area)
    }

    fn chosen(&self) -> u8 {
        model::percent(self.slider.doubleValue())
    }
}

fn title_of(area: Area) -> &'static str {
    match area {
        Area::Frame => t("Seitenleisten und Leisten"),
        Area::Content => t("Code, Chat und Terminal"),
    }
}

pub struct Ivars {
    state: Rc<State>,
    controls: OnceCell<Controls>,
    /// How the app shows or hides the row of a control.
    show: OnceCell<fn(&NSView, bool)>,
    /// Whether the slider moved without the change being stored yet.
    dragging: Cell<bool>,
    /// The themes and sets of file icons the menus offer; none before they were first filled.
    offered: RefCell<Option<Offered>>,
    watch: OnceCell<Observation>,
}

type Offered = (Vec<Known>, Vec<String>);

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `LookSettings` does not implement Drop.
    /// The controls of the look, which answer their own actions; the settings window keeps it while it is open.
    #[unsafe(super(objc2::runtime::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDELookSettings"]
    #[ivars = Ivars]
    pub struct LookSettings;

    unsafe impl NSObjectProtocol for LookSettings {}

    unsafe impl NSMenuDelegate for LookSettings {
        #[unsafe(method(menu:willHighlightItem:))]
        fn will_highlight(&self, _menu: &NSMenu, item: Option<&NSMenuItem>) {
            guarded((), || self.preview_item(item));
        }

        #[unsafe(method(menuDidClose:))]
        fn did_close(&self, _menu: &NSMenu) {
            guarded((), || self.preview_item(None));
        }
    }

    impl LookSettings {
        #[unsafe(method(ideLookChanged:))]
        fn look_changed(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.store());
        }

        #[unsafe(method(ideLookThemed:))]
        fn look_themed(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.turn_themes());
        }

        #[unsafe(method(ideLookSlid:))]
        fn look_slid(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.slid());
        }

        #[unsafe(method(ideLookTyped:))]
        fn look_typed(&self, sender: Option<&AnyObject>) {
            guarded((), || self.typed(sender));
        }

        #[unsafe(method(ideLoadThemes:))]
        fn load_themes(&self, _sender: Option<&AnyObject>) {
            guarded((), || crate::page::offer(&self.ivars().state, Kind::Themes));
        }

        #[unsafe(method(ideLoadIcons:))]
        fn load_icons(&self, _sender: Option<&AnyObject>) {
            guarded((), || crate::page::offer(&self.ivars().state, Kind::IconThemes));
        }
    }
);

impl LookSettings {
    /// The controls and the sections they stand in, which the app lays out; `show` shows or hides the row of one.
    pub fn new(
        state: &Rc<State>,
        mtm: MainThreadMarker,
        show: fn(&NSView, bool),
    ) -> (Retained<LookSettings>, Vec<Section>) {
        let this = LookSettings::alloc(mtm).set_ivars(Ivars {
            state: Rc::clone(state),
            controls: OnceCell::new(),
            show: OnceCell::new(),
            dragging: Cell::new(false),
            offered: RefCell::default(),
            watch: OnceCell::new(),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let this: Retained<LookSettings> = unsafe { msg_send![super(this), init] };
        let (controls, sections) = this.build(mtm);
        let _ = this.ivars().show.set(show);
        let _ = this.ivars().controls.set(controls);
        let look = Weak::from_retained(&this);
        let watch = state::on_change(mtm, move || {
            if let Some(look) = look.load() {
                look.offer_installed();
            }
        });
        let _ = this.ivars().watch.set(watch);
        (this, sections)
    }

    fn build(&self, mtm: MainThreadMarker) -> (Controls, Vec<Section>) {
        let changed = sel!(ideLookChanged:);
        let menu = |titles: &[&str], action: Sel| {
            let menu = NSPopUpButton::new(mtm);
            for title in titles {
                menu.addItemWithTitle(&ns(title));
            }
            set_action(&menu, self, action);
            menu
        };
        let kind = menu(&[t("Nativ"), t("Theme")], sel!(ideLookThemed:));
        let appearance = menu(&[t("Automatisch"), t("Hell"), t("Dunkel")], changed);
        let themes = || {
            let themes = menu(&[], changed);
            if let Some(menu) = themes.menu() {
                menu.setDelegate(Some(ProtocolObject::from_ref(self)));
            }
            themes
        };
        let (single, light, dark, icons) = (themes(), themes(), themes(), menu(&[], changed));
        let more = |action: Sel| {
            // SAFETY: The target is set below, checked against the action.
            let button =
                unsafe { NSButton::buttonWithTitle_target_action(&ns(t("Weitere laden …")), None, None, mtm) };
            set_action(&button, self, action);
            button
        };
        let (more_themes, more_icons) = (more(sel!(ideLoadThemes:)), more(sel!(ideLoadIcons:)));
        let single_line = line(mtm, &[&single]);
        let (follow, raise) = (self.switch(mtm), self.switch(mtm));
        let amounts = Area::ALL.map(|area| self.amount(mtm, area));
        let (missing_theme, missing_icons) = (small(mtm), small(mtm));
        let preview = Preview::new(mtm);
        fixed_size(&preview, PREVIEW.0, PREVIEW.1);
        let icons_line = line(mtm, &[&icons, &more_icons]);
        let row = |title: &'static str, control: &NSView, baseline: &NSView| Row {
            title,
            detail: None,
            control: objc2::Message::retain(control),
            baseline: objc2::Message::retain(baseline),
        };
        let raised = Row {
            detail: Some(t(
                "Hebt blassen Text und Symbole so weit an, bis sie sich gut lesen lassen.",
            )),
            ..row(t("Schwache Farben des Themes anheben"), &raise, &raise)
        };
        let sections = vec![
            Section {
                title: t("Farben"),
                rows: vec![
                    row(t("Aussehen:"), &kind, &kind),
                    row(t("Erscheinungsbild:"), &appearance, &appearance),
                    row(t("Theme:"), &single_line, &single),
                    row(t("Helles Theme:"), &light, &light),
                    row(t("Dunkles Theme:"), &dark, &dark),
                    row("", &missing_theme, &missing_theme),
                    row(t("Mit macOS zwischen Hell und Dunkel wechseln"), &follow, &follow),
                    raised,
                    row("", &preview, &preview),
                    row(t("Themes aus der Galerie"), &more_themes, &more_themes),
                ],
            },
            Section {
                title: t("Dateisymbole"),
                rows: vec![
                    row(t("Symbole:"), &icons_line, &icons),
                    row("", &missing_icons, &missing_icons),
                ],
            },
            Section {
                title: t("Transparenz"),
                rows: amounts
                    .iter()
                    .flat_map(|amount| {
                        [
                            row(amount.title(), &amount.line, &amount.percent),
                            row("", &amount.limit, &amount.limit),
                        ]
                    })
                    .collect(),
            },
        ];
        let controls = Controls {
            kind,
            appearance,
            single,
            single_line,
            follow,
            light,
            dark,
            raise,
            icons,
            missing_theme,
            missing_icons,
            amounts,
            preview,
        };
        (controls, sections)
    }

    fn switch(&self, mtm: MainThreadMarker) -> Retained<NSSwitch> {
        let switch = NSSwitch::new(mtm);
        switch.setControlSize(NSControlSize::Small);
        set_action(&switch, self, sel!(ideLookChanged:));
        switch
    }

    fn amount(&self, mtm: MainThreadMarker, area: Area) -> Amount {
        let slider = PercentSlider::new(mtm);
        slider.setMinValue(0.0);
        slider.setMaxValue(f64::from(MOST_TRANSPARENT));
        slider.setContinuous(true);
        set_action(&slider, self, sel!(ideLookSlid:));
        set_label(&slider, Some(title_of(area)));
        slider.widthAnchor().constraintEqualToConstant(SLIDER).setActive(true);
        let percent = NSTextField::textFieldWithString(&ns(""), mtm);
        set_label(&percent, Some(title_of(area)));
        percent.setAlignment(NSTextAlignment::Right);
        percent.widthAnchor().constraintEqualToConstant(FIELD).setActive(true);
        set_action(&percent, self, sel!(ideLookTyped:));
        let line = line(mtm, &[&slider, &percent, &label(mtm, "%")]);
        Amount {
            area,
            slider,
            percent,
            line,
            limit: small(mtm),
        }
    }

    fn controls(&self) -> Option<&Controls> {
        self.ivars().controls.get()
    }

    fn installed(&self) -> Offered {
        let state = &self.ivars().state;
        (state.known(), state.icon_sets())
    }

    /// Has the menus offer what was installed or removed while they show; a download's progress, which is told the same
    /// way, must not touch what the user types.
    fn offer_installed(&self) {
        let is_other = self
            .ivars()
            .offered
            .borrow()
            .as_ref()
            .is_some_and(|offered| *offered != self.installed());
        if is_other {
            self.reload();
        }
    }

    /// Shows what is stored now, which another Mac, the other window or an installation may have changed; the app calls
    /// it once its rows are laid out and after each change.
    pub fn reload(&self) {
        let Some(controls) = self.controls() else { return };
        if self.ivars().dragging.get() {
            return;
        }
        let wish = host().wish();
        let (known, mut icons) = self.installed();
        *self.ivars().offered.borrow_mut() = Some((known.clone(), icons.clone()));
        select(&controls.kind, usize::from(wish.choice.themed));
        select(
            &controls.appearance,
            match wish.dark {
                None => 0,
                Some(false) => 1,
                Some(true) => 2,
            },
        );
        if wish.choice.themed {
            let names = model::offered(&known, None, &wish.choice.theme);
            fill(&controls.single, &names, &wish.choice.theme);
        } else {
            let mut names = model::offered(&known, None, "");
            names.insert(0, t("Nativ").to_owned());
            fill(&controls.single, &names, t("Nativ"));
        }
        fill(
            &controls.light,
            &model::offered(&known, Some(false), &wish.choice.light),
            &wish.choice.light,
        );
        fill(
            &controls.dark,
            &model::offered(&known, Some(true), &wish.choice.dark),
            &wish.choice.dark,
        );
        let lost =
            Some(wish.choice.icons.as_str()).filter(|set| !set.is_empty() && !icons.iter().any(|one| one == set));
        self.show_missing(
            &controls.missing_icons,
            lost,
            t("Bis dahin gelten die eigenen Symbole."),
        );
        let lost = model::missing(&wish.choice, &known);
        self.show_missing(&controls.missing_theme, lost, t("Bis dahin gilt „Nativ“."));
        if !wish.choice.icons.is_empty() && !icons.contains(&wish.choice.icons) {
            icons.insert(0, wish.choice.icons.clone());
        }
        icons.insert(0, t("Standard").to_owned());
        let icon_set = if wish.choice.icons.is_empty() {
            t("Standard")
        } else {
            &wish.choice.icons
        };
        fill(&controls.icons, &icons, icon_set);
        turn(&controls.follow, wish.choice.follow_system);
        turn(&controls.raise, wish.choice.raise);
        self.show_amounts(wish.transparency);
        self.show_rows(&wish, &known);
        controls.preview.show(None);
    }

    /// Says in `note` that `name` is not installed here and what shows `instead`; the note is hidden without a name.
    fn show_missing(&self, note: &NSTextField, name: Option<&str>, instead: &str) {
        let Some(show) = self.ivars().show.get() else { return };
        if let Some(name) = name {
            let words = tf("„{}“ ist auf diesem Mac nicht installiert.", &[name]);
            note.setStringValue(&ns(&format!("{words} {instead}")));
        }
        show(note, name.is_some());
    }

    fn show_rows(&self, wish: &Wish, known: &[Known]) {
        let (Some(controls), Some(show)) = (self.controls(), self.ivars().show.get()) else {
            return;
        };
        let shown = Shown::of(&wish.choice, known);
        show(&controls.appearance, shown.appearance());
        show(&controls.single_line, shown.single());
        show(&controls.light, shown.pair());
        show(&controls.dark, shown.pair());
        show(&controls.follow, shown.themed());
        show(&controls.raise, shown.themed());
    }

    /// Shows the percentages, and below them what keeps the windows from following; a reason both share stands once.
    fn show_amounts(&self, transparency: Transparency) {
        let (Some(controls), Some(show)) = (self.controls(), self.ivars().show.get()) else {
            return;
        };
        let workspace = NSWorkspace::sharedWorkspace();
        let limits = Area::ALL.map(|area| {
            model::limit(
                transparency.of(area),
                workspace.accessibilityDisplayShouldReduceTransparency(),
                workspace.accessibilityDisplayShouldIncreaseContrast(),
                theme::current().map_or(MOST_TRANSPARENT, |look| look.theme().most_transparent(area)),
            )
        });
        let shown = model::said_once(limits);
        for (amount, limit) in controls.amounts.iter().zip(shown) {
            let percent = transparency.of(amount.area);
            amount.slider.setDoubleValue(f64::from(percent));
            amount.percent.setStringValue(&ns(&percent.to_string()));
            amount.limit.setStringValue(&ns(&limit.map(words).unwrap_or_default()));
            show(&amount.limit, limit.is_some());
        }
    }

    /// The choice as the controls show it.
    fn chosen(&self) -> Option<Wish> {
        let controls = self.controls()?;
        let mut wish = host().wish();
        wish.dark = match controls.appearance.indexOfSelectedItem() {
            1 => Some(false),
            2 => Some(true),
            _ => None,
        };
        let choice = &mut wish.choice;
        if choice.themed {
            choice.theme = title(&controls.single);
        }
        choice.light = title(&controls.light);
        choice.dark = title(&controls.dark);
        choice.icons = if controls.icons.indexOfSelectedItem() <= 0 {
            String::new()
        } else {
            title(&controls.icons)
        };
        choice.follow_system = controls.follow.state() != 0;
        choice.raise = controls.raise.state() != 0;
        // Without a theme in use the menu's first entry says so.
        if !choice.themed && controls.single.indexOfSelectedItem() > 0 {
            *choice = model::picked(choice.clone(), title(&controls.single));
        }
        for amount in &controls.amounts {
            wish.transparency.set(amount.area, amount.chosen());
        }
        Some(wish)
    }

    fn store(&self) {
        if let Some(mut wish) = self.chosen() {
            if wish.choice.follow_system {
                wish.choice = model::paired(wish.choice, &self.ivars().state.known());
            }
            self.store_wish(&wish);
        }
    }

    fn store_wish(&self, wish: &Wish) {
        self.ivars().dragging.set(false);
        host().store(wish);
        self.reload();
    }

    fn turn_themes(&self) {
        let (Some(controls), Some(mut wish)) = (self.controls(), self.chosen()) else {
            return;
        };
        let on = controls.kind.indexOfSelectedItem() == 1;
        let known = self.ivars().state.known();
        if on && known.is_empty() {
            self.reload();
            crate::page::offer(&self.ivars().state, Kind::Themes);
            return;
        }
        let dark = ide_ui_common::appearance::is_dark(self.mtm());
        wish.choice = model::themed(wish.choice, on, &known, dark);
        self.store_wish(&wish);
    }

    /// Follows the slider while it moves and stores where it comes to rest: a write per step would keep the disk and the
    /// sync busy.
    fn slid(&self) {
        let Some(wish) = self.chosen() else { return };
        let event = NSApplication::sharedApplication(self.mtm()).currentEvent();
        let moving = event.is_some_and(|event| {
            matches!(
                event.r#type(),
                NSEventType::LeftMouseDown | NSEventType::LeftMouseDragged
            )
        });
        if moving {
            self.ivars().dragging.set(true);
            host().show(&wish);
            self.show_amounts(wish.transparency);
        } else {
            self.store_wish(&wish);
        }
    }

    fn typed(&self, sender: Option<&AnyObject>) {
        let field = sender.and_then(|sender| sender.downcast_ref::<NSTextField>());
        let amount = self
            .controls()
            .zip(field)
            .and_then(|(controls, field)| controls.amounts.iter().find(|amount| *amount.percent == *field));
        let Some(amount) = amount else { return };
        if let Some(percent) = model::typed_percent(&amount.percent.stringValue().to_string()) {
            amount.slider.setDoubleValue(f64::from(percent));
            self.store();
        } else {
            self.reload();
        }
    }

    /// Shows the theme of the menu's highlighted `item` before it is chosen.
    fn preview_item(&self, item: Option<&NSMenuItem>) {
        let Some(controls) = self.controls() else { return };
        let raise = controls.raise.state() != 0;
        let look = item
            .and_then(|item| self.ivars().state.theme(&item.title().to_string()))
            .map(|theme| Look::new(theme, raise));
        controls.preview.show(look);
    }
}

fn words(limit: Limit) -> String {
    match limit {
        Limit::Reduced => {
            t("In den Bedienungshilfen von macOS ist „Transparenz reduzieren“ an, deshalb bleibt alles deckend.")
                .to_owned()
        }
        Limit::Contrast => {
            t("In den Bedienungshilfen von macOS ist „Kontrast erhöhen“ an, deshalb bleibt alles deckend.").to_owned()
        }
        Limit::Theme(most) => tf(
            "Bei diesem Theme wirken höchstens {} %, sonst wäre der Text schlecht lesbar.",
            &[&most.to_string()],
        ),
    }
}

fn select(menu: &NSPopUpButton, index: usize) {
    menu.selectItemAtIndex(isize::try_from(index).unwrap_or(-1));
}

fn fill(menu: &NSPopUpButton, names: &[String], chosen: &str) {
    if menu
        .itemTitles()
        .iter()
        .map(|title| title.to_string())
        .ne(names.iter().cloned())
    {
        menu.removeAllItems();
        for name in names {
            menu.addItemWithTitle(&ns(name));
        }
    }
    menu.selectItemWithTitle(&ns(chosen));
}

fn title(menu: &NSPopUpButton) -> String {
    menu.titleOfSelectedItem()
        .map(|title| title.to_string())
        .unwrap_or_default()
}

fn turn(switch: &NSSwitch, on: bool) {
    switch.setState(isize::from(on));
}

fn small(mtm: MainThreadMarker) -> Retained<NSTextField> {
    let note = NSTextField::wrappingLabelWithString(&ns(""), mtm);
    note.setFont(Some(&ide_ui_common::style::small_system()));
    note.setTextColor(Some(&paint::text_muted()));
    note.setPreferredMaxLayoutWidth(PREVIEW.0);
    note
}

fn line(mtm: MainThreadMarker, views: &[&NSView]) -> Retained<NSView> {
    let line = NSStackView::new(mtm);
    line.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    line.setAlignment(NSLayoutAttribute::CenterY);
    line.setSpacing(ide_ui_common::style::space::S);
    for view in views {
        line.addArrangedSubview(view);
    }
    line.into_super()
}
