//! The move of the hub to the other server through its sheet: what the user reads before anything stops, a connection that
//! breaks half way, the way back, the way on, and the old copy that goes.

use ide_ui_settings::probe::{servers_with_central, window as settings_window};
use objc2::rc::Retained;
use objc2::sel;
use objc2_app_kit::{NSAlertSecondButtonReturn, NSButton, NSControl, NSView};
use objc2_foundation::NSInsetRect;
use splat_i18n::{t, tf};

use super::{
    LINUX, Project, SCENARIO, act, answer_alert_saying, check, choice, controls, drawn_snapshot, give_up, mac,
    no_alert, on_sheet, page, part, pictures, sheet, texts, texts_of, wait_until,
};

/// The space left below the box in a picture.
const BELOW: f64 = 20.0;

/// The button in `view` that is titled `title` and can be seen and clicked.
fn button(view: Option<Retained<NSView>>, title: &str) -> Option<Retained<NSButton>> {
    let mut found = Vec::new();
    controls(&*view?, &mut found);
    let titled = |control: Retained<NSControl>| {
        let button = control.downcast::<NSButton>().ok()?;
        (button.title().to_string() == title && !button.isHidden() && button.isEnabled()).then_some(button)
    };
    found.into_iter().find_map(titled)
}

fn press(view: Option<Retained<NSView>>, title: &'static str) -> bool {
    let button = button(view, title);
    match &button {
        Some(button) => act(button),
        None => give_up(SCENARIO, title),
    }
    button.is_some()
}

fn sheet_says(words: &str) -> bool {
    texts_of(on_sheet()).iter().any(|text| text.contains(words))
}

fn picture(name: &str) {
    if let Some(sheet) = sheet() {
        drawn_snapshot(&sheet, name);
    }
}

fn broken() -> &'static str {
    t("Der Umzug ist unterbrochen. Setze ihn fort oder kehre auf diesen Mac zurück. Bis dahin arbeitet keine Zentrale.")
}

/// Scrolls until the last button of the box shows, with the space below it.
fn reveal_box() {
    let mut found = Vec::new();
    if let Some(page) = page() {
        controls(&page, &mut found);
    }
    let last = (found.into_iter()).rfind(|control| control.action() == Some(sel!(ideLinksCentral:)));
    if let Some(last) = last {
        last.scrollRectToVisible(NSInsetRect(last.bounds(), -BELOW, -BELOW));
    }
}

/// Whether the text of the page that is `words` starts where the title of a row does.
fn is_leading(words: &str) -> bool {
    let mut found = Vec::new();
    if let Some(page) = page() {
        page.layoutSubtreeIfNeeded();
        controls(&page, &mut found);
    }
    let starts = |words: &str| {
        let field = (found.iter()).find(|field| field.stringValue().to_string() == words)?;
        Some(field.convertRect_toView(field.bounds(), None).origin.x)
    };
    let (line, title) = (starts(words), starts(t("Stand sehen")));
    line.zip(title).is_some_and(|(line, title)| (line - title).abs() < 1.0)
}

pub(super) fn offered(project: Project) {
    check(
        "the page says at the leading edge where the hub works",
        is_leading(t("Die Zentrale arbeitet auf diesem Mac.")),
        format!("{:?}", texts()),
    );
    pictures("connected-servers-hub", &reveal_box);
    if !press(page(), t("Zentrale umziehen …")) {
        return;
    }
    check(
        "the sheet says that its content lies open on Linux",
        sheet_says(&tf(
            "Auf {} liegt der Inhalt der Zentrale offen: Wer auf diesen Rechner zugreift, kann ihn lesen, auch andere Programme und Agenten dort. Empfohlen ist ein Mac, außer {} ist ein Rechner nur für dich.",
            &[LINUX, LINUX],
        )),
        format!("{:?}", texts_of(on_sheet())),
    );
    picture("connected-servers-move-target");
    if !press(on_sheet(), t("Weiter")) {
        return;
    }
    check(
        "it says what will be missing before anything stops",
        sheet_says(t(
            "Kalender, Erinnerungen, Kontakte und Nachrichten deines Macs. Auf Linux gibt es sie nicht.",
        )) && servers_with_central() == [mac()],
        format!("{:?} {:?}", texts_of(on_sheet()), servers_with_central()),
    );
    picture("connected-servers-move-losses");
    if !press(on_sheet(), t("Zurück")) {
        return;
    }
    check("it goes back a step", sheet_says(t("Zentrale umziehen")), "");
    if !(press(on_sheet(), t("Weiter")) && press(on_sheet(), t("Weiter"))) {
        return;
    }
    check(
        "no project is visible there unless the user chooses it",
        choice("backend", false) == Some(false),
        format!("{:?}", texts_of(on_sheet())),
    );
    choice("backend", true);
    picture("connected-servers-move-projects");
    if press(on_sheet(), t("Umziehen")) {
        runs(project);
    }
}

fn runs(project: Project) {
    check(
        "none works while it is on its way",
        servers_with_central().is_empty() && button(on_sheet(), t("Abbrechen")).is_some(),
        format!("{:?}", servers_with_central()),
    );
    wait_until(
        || sheet_says("50 %"),
        move |half| {
            check(
                "the sheet shows how far it is",
                half,
                format!("{:?}", texts_of(on_sheet())),
            );
            picture("connected-servers-move-progress");
            wait_until(|| sheet_says(broken()), move |broke| goes_back(broke, project));
        },
    );
}

fn goes_back(broke: bool, project: Project) {
    check(
        "a connection that breaks leaves none that works, and both ways out",
        broke && servers_with_central().is_empty() && button(on_sheet(), t("Fortsetzen")).is_some(),
        format!("{:?}", texts_of(on_sheet())),
    );
    picture("connected-servers-move-broken");
    if !press(on_sheet(), t("Zurückkehren")) {
        return;
    }
    wait_until(
        || sheet().is_none() && button(page(), t("Zentrale umziehen …")).is_some(),
        move |back| {
            check(
                "going back leaves the one on the Mac working",
                back && servers_with_central() == [mac()],
                format!("{:?}", servers_with_central()),
            );
            again(project);
        },
    );
}

fn again(project: Project) {
    let is_begun = press(page(), t("Zentrale umziehen …"))
        && press(on_sheet(), t("Weiter"))
        && press(on_sheet(), t("Weiter"))
        && press(on_sheet(), t("Umziehen"));
    if !is_begun {
        return;
    }
    wait_until(
        || sheet_says(broken()),
        move |_| {
            if !press(on_sheet(), t("Fortsetzen")) {
                return;
            }
            let done = tf("Die Zentrale arbeitet jetzt auf {}.", &[LINUX]);
            wait_until(move || sheet_says(&done), move |done| moved(done, project));
        },
    );
}

fn moved(done: bool, project: Project) {
    check(
        "after going on exactly the other one works",
        done && servers_with_central() == [LINUX],
        format!("{:?} {:?}", texts_of(on_sheet()), servers_with_central()),
    );
    picture("connected-servers-move-done");
    if !press(on_sheet(), t("Fertig")) {
        return;
    }
    let title = t("Alte Kopie auf diesem Mac löschen …");
    wait_until(
        move || sheet().is_none() && button(page(), title).is_some(),
        move |shown| {
            check(
                "the page offers to delete the old copy",
                shown,
                format!("{:?}", texts()),
            );
            check(
                "the state starts at the leading edge too",
                is_leading(&tf("Die Zentrale arbeitet auf {}.", &[LINUX])),
                "",
            );
            pictures("connected-servers-hub-moved", &reveal_box);
            let Some(delete) = button(page(), title) else {
                return give_up(SCENARIO, "a button that deletes the old copy");
            };
            let answered = answer_alert_saying(t("Alte Kopie löschen?").to_owned(), NSAlertSecondButtonReturn);
            act(&delete);
            wait_until(
                move || no_alert() && button(page(), title).is_none(),
                move |gone| {
                    check("the old copy goes after a question", gone && answered.get(), "");
                    check("the settings stay open", settings_window().is_some(), "");
                    part(project);
                },
            );
        },
    );
}
