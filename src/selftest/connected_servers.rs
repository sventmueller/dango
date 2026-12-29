//! The `connected-servers` scenario (docs/phase-44.md, E634, E635, E650): the settings' page of the server connects two
//! servers through the sheet, shows the box of the pair with its two directions, changes a right in one of them, says
//! what cannot be allowed yet and which server is too old, moves the hub from one to the other with a break and a way
//! back in between (E639), and asks before it parts the two. Then the card of another
//! server stands in a thread, and the page of connectors shows what other servers may do for good. The servers exist
//! only in this process.

mod card;
mod grants;
mod moving;

use ide_ui_settings::probe::{
    SERVER_TAB, page_view, select_page, server_allows, stand_in_servers, window as settings_window,
};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSAccessibility, NSAlertSecondButtonReturn, NSAppearance, NSAppearanceCustomization,
    NSAppearanceNameAccessibilityHighContrastAqua, NSAppearanceNameDarkAqua, NSButton, NSControl, NSView, NSWindow,
};
use splat_i18n::{t, tf};

use super::helpers::{self, answer_alert_saying, no_alert, wait_until};
use super::settings_general::{act, controls};
use super::{check, drawn_snapshot, finish, give_up, snapshot};

type Project = Retained<crate::window::WindowController>;

const SCENARIO: &str = "connected-servers";
const LINUX: &str = "linux-1";

pub(crate) fn run() {
    let files = [("notes.txt", "Notes\n")];
    helpers::open_project(SCENARIO, "connected-servers-project", &files, |project| {
        let Some(mtm) = MainThreadMarker::new() else { return };
        ide_ui_settings::show(crate::window::app().settings(), mtm);
        select_page(SERVER_TAB);
        stand_in_servers(mac());
        wait_until(
            || says(t("Noch keine Server verbunden.")),
            move |shown| {
                check(
                    "the page says that no servers are connected",
                    shown,
                    format!("{:?}", texts()),
                );
                check(
                    "a server that is too old is named with what helps",
                    says(&tf(
                        "{} ist zu alt, um sich mit anderen Servern zu verbinden. Aktualisiere den Server.",
                        &["nas"],
                    )),
                    "",
                );
                pictures("connected-servers-none", &|| reveal(sel!(ideLinksConnect:), ""));
                connect(project);
            },
        );
    });
}

fn mac() -> &'static str {
    t("Dieser Mac")
}

fn page() -> Option<Retained<NSView>> {
    page_view(SERVER_TAB)
}

fn texts_of(view: Option<Retained<NSView>>) -> Vec<String> {
    let mut texts = Vec::new();
    if let Some(view) = view {
        helpers::texts_in(&view, &mut texts);
    }
    texts
}

fn texts() -> Vec<String> {
    texts_of(page())
}

fn says(words: &str) -> bool {
    texts().iter().any(|text| text.contains(words))
}

fn sheet() -> Option<Retained<NSWindow>> {
    settings_window()?.attachedSheet()
}

fn on_sheet() -> Option<Retained<NSView>> {
    sheet()?.contentView()
}

fn label_of(control: &NSControl) -> String {
    let label = control.accessibilityLabel().map(|label| label.to_string());
    label.unwrap_or_default()
}

/// The control in `view` that sends `action` and whose name for VoiceOver begins with `of`.
fn find(view: Option<Retained<NSView>>, action: Sel, of: &str) -> Option<Retained<NSControl>> {
    let mut found = Vec::new();
    controls(&*view?, &mut found);
    (found.into_iter()).find(|control| control.action() == Some(action) && label_of(control).starts_with(of))
}

fn reveal(action: Sel, of: &str) {
    if let Some(control) = find(page(), action, of) {
        control.scrollRectToVisible(control.bounds());
    }
}

/// The checkbox of the sheet called `of`, after it was clicked where `click` says so; whether it is on.
fn choice(of: &str, click: bool) -> Option<bool> {
    let control = find(on_sheet(), sel!(ideLinksSheetSees:), of).or_else(|| {
        let mut found = Vec::new();
        controls(&*on_sheet()?, &mut found);
        let titled = |control: &Retained<NSControl>| {
            let button = control.downcast_ref::<NSButton>();
            button.is_some_and(|button| button.title().to_string() == of)
        };
        found.into_iter().find(titled)
    })?;
    let button = control.downcast::<NSButton>().ok()?;
    if click {
        button.setState(isize::from(button.state() == 0));
        act(&button);
    }
    Some(button.state() != 0)
}

/// The switch of the page called `of`, after it was clicked where `click` says so; whether it is on and may be used.
fn switch(of: &str, click: bool) -> Option<(bool, bool)> {
    let control = find(page(), sel!(ideLinksSwitch:), of)?;
    let switch = control.downcast::<objc2_app_kit::NSSwitch>().ok()?;
    if click {
        switch.setState(isize::from(switch.state() == 0));
        act(&switch);
    }
    Some((switch.state() != 0, switch.isEnabled()))
}

/// The page as it is, dark, with more contrast and in the narrowest window, each scrolled by `reveal`.
fn pictures(name: &str, reveal: &dyn Fn()) {
    let Some(window) = settings_window() else { return };
    window.layoutIfNeeded();
    reveal();
    snapshot(&window, name);
    // SAFETY: The appearance names are constants AppKit defines for the life of the process.
    let looks = unsafe {
        [
            ("dark", NSAppearanceNameDarkAqua),
            ("contrast", NSAppearanceNameAccessibilityHighContrastAqua),
        ]
    };
    for (look, appearance) in looks {
        window.setAppearance(NSAppearance::appearanceNamed(appearance).as_deref());
        snapshot(&window, &format!("{name}-{look}"));
    }
    window.setAppearance(None);
    let wide = window.frame();
    window.setContentSize(window.contentMinSize());
    window.layoutIfNeeded();
    reveal();
    snapshot(&window, &format!("{name}-narrow"));
    window.setFrame_display(wide, true);
}

fn way(asker: &str, asked: &str) -> String {
    format!("{asker} → {asked}")
}

fn connect(project: Project) {
    let Some(button) = find(page(), sel!(ideLinksConnect:), "") else {
        return give_up(SCENARIO, "the page has a button that connects servers");
    };
    act(&button);
    let sees = t("Stand sehen");
    let label = |asker: &str, asked: &str| format!("{sees}, {}", way(asker, asked));
    check(
        "the Mac sees the Linux server from the start and not the other way round",
        choice(&label(mac(), LINUX), false) == Some(true) && choice(&label(LINUX, mac()), false) == Some(false),
        format!("{:?}", texts_of(on_sheet())),
    );
    check(
        "no project is chosen from the start",
        choice("backend", false) == Some(false),
        "",
    );
    if let Some(sheet) = sheet() {
        drawn_snapshot(&sheet, "connected-servers-sheet");
    }
    let go = || {
        if let Some(go) = find(on_sheet(), sel!(ideLinksSheetGo:), "") {
            act(&go);
        }
    };
    go();
    let words = t("Wähle für „Stand sehen“ mindestens ein Projekt aus oder schalte es für diese Richtung aus.");
    check(
        "the sheet asks for a project",
        texts_of(on_sheet()).iter().any(|text| text == words),
        "",
    );
    if let Some(sheet) = sheet() {
        drawn_snapshot(&sheet, "connected-servers-sheet-problem");
    }
    choice("backend", true);
    go();
    let title = tf("{} und {}", &[mac(), LINUX]);
    wait_until(
        move || sheet().is_none() && says(&title),
        move |connected| {
            check("the page shows the box of the two", connected, format!("{:?}", texts()));
            pair(project);
        },
    );
}

fn pair(project: Project) {
    check(
        "only what was chosen is allowed",
        server_allows(LINUX, mac()) == ["backend"] && server_allows(mac(), LINUX).is_empty(),
        format!("{:?} {:?}", server_allows(LINUX, mac()), server_allows(mac(), LINUX)),
    );
    check(
        "the box names both directions, the contact and what was seen",
        says(&way(mac(), LINUX)) && says(&way(LINUX, mac())) && says(t("Verbunden")) && says("backend: "),
        format!("{:?}", texts()),
    );
    for right in [t("Arbeit geben"), t("Aufträge von Automationen ohne Rückfrage")] {
        let of = format!("{right}, {}", way(LINUX, mac()));
        check(
            "a right that cannot be allowed yet is off and cannot be switched on",
            switch(&of, false) == Some((false, false)),
            of,
        );
    }
    let why = t(
        "Auf diesem Mac noch ausgeschaltet: Erst muss sich „Arbeit geben“ in Richtung Linux-Server zwei Wochen bewähren.",
    );
    check("the page says why", says(why), format!("{:?}", texts()));
    check(
        "this Mac has sentences of its own",
        says(&tf("Was {} auf diesem Mac darf", &[LINUX])) && says(&tf("Was dieser Mac auf {} darf", &[LINUX])),
        format!("{:?}", texts()),
    );
    for (right, asker, asked) in [
        (t("Konnektoren nutzen"), LINUX, mac()),
        (t("Arbeit geben"), mac(), LINUX),
    ] {
        let of = format!("{right}, {}", way(asker, asked));
        check(
            "a right that can be allowed is off until the user switches it on",
            switch(&of, false) == Some((false, true)),
            of,
        );
    }
    pictures("connected-servers-pair", &|| reveal(sel!(ideLinksPart:), ""));

    let back = format!("{}, {}", t("Stand sehen"), way(LINUX, mac()));
    switch(&back, true);
    check(
        "switching the right on asks for a project and allows nothing yet",
        says(t("Wähle mindestens ein Projekt aus.")) && server_allows(mac(), LINUX).is_empty(),
        format!("{:?}", texts()),
    );
    switch(&format!("blog, {back}"), true);
    let allowed = server_allows(mac(), LINUX);
    check(
        "the project the user chose is allowed",
        allowed == ["blog"],
        format!("{allowed:?}"),
    );
    check(
        "the other direction stays as it was",
        server_allows(LINUX, mac()) == ["backend"],
        "",
    );
    pictures("connected-servers-projects", &|| reveal(sel!(ideLinksPart:), ""));
    switch(&back, true);
    check(
        "switching the right off allows nothing",
        server_allows(mac(), LINUX).is_empty(),
        "",
    );
    moving::offered(project);
}

fn part(project: Project) {
    let answered = answer_alert_saying(tf("Diesen Mac und {} trennen?", &[LINUX]), NSAlertSecondButtonReturn);
    let Some(button) = find(page(), sel!(ideLinksPart:), "") else {
        return give_up(SCENARIO, "the box has a button that parts the two");
    };
    act(&button);
    wait_until(
        || says(t("Noch keine Server verbunden.")) && no_alert(),
        move |parted| {
            check(
                "parting asks first and takes the box away",
                parted && answered.get(),
                format!("{:?}", texts()),
            );
            card::shown(project);
        },
    );
}
