//! The central workspace at another server in the `central` scenario (docs/phase-44.md, E639): with a second server that
//! exists only here, the views follow a move, name the server that has it and say why they show nothing.

use ide_central::wire::{Call, CentralSettings, Plans, ProjectChoice, Talk, VisibleProjects};
use ide_peering::wire::{CentralHere, CentralLeaves, CentralMark, CentralPlace, CentralWent, Contact as Seen, Known};
use ide_ui_central::probe as page;
use ide_ui_settings::model::links::Place;
use ide_ui_settings::model::whereabouts::Contact;
use ide_ui_settings::probe::{CENTRAL_TAB, SERVER_TAB, select_page, selected_page};
use ide_wire::Content;
use objc2::MainThreadMarker;
use splat_i18n::{t, tf};

use super::super::check;
use super::super::helpers::wait_until;
use super::settings::shown;
use super::{NIGHTLY, Projects, Window, count, is_central_shown, picture, says, stand_in, texts, view};
use crate::window::app;

const LINUX: &str = "linux-1";
const KEY: &str = "dev@linux-1";
/// A project that only the other server has.
const THERE: &str = "only-on-linux";

fn place(is_mac: bool, central: CentralPlace) -> Place {
    let (own, other) = if is_mac { ("mac", LINUX) } else { (LINUX, "mac") };
    let known = Known {
        server: other.into(),
        name: other.into(),
        mac: !is_mac,
        allowed: Vec::new(),
        contact: Seen::Connected,
        seen: None,
        state: None,
    };
    Place {
        key: (!is_mac).then(|| KEY.to_owned()),
        name: if is_mac { t("Dieser Mac") } else { LINUX }.to_owned(),
        told: Ok(ide_peering::wire::Servers {
            server: own.into(),
            name: own.into(),
            mac: is_mac,
            known: vec![known],
            ..Default::default()
        }),
        central: Some(central),
    }
}

fn has(id: &str) -> CentralPlace {
    CentralPlace {
        can: true,
        here: Some(CentralHere {
            mark: CentralMark {
                id: id.into(),
                number: 1,
            },
            on: true,
            used: true,
            ..CentralHere::default()
        }),
        ..CentralPlace::default()
    }
}

fn leaves() -> CentralPlace {
    CentralPlace {
        leaves: Some(CentralLeaves {
            id: "move".into(),
            to: LINUX.into(),
            runs: true,
            ..CentralLeaves::default()
        }),
        ..has("a")
    }
}

fn went() -> CentralPlace {
    CentralPlace {
        can: true,
        went: Some(CentralWent {
            id: "move".into(),
            to: LINUX.into(),
            at: 1,
            told: true,
        }),
        ..CentralPlace::default()
    }
}

/// Has this Mac's server say `mac` and the other one, with which the app stands as `contact` says, `linux`.
fn stand(mac: CentralPlace, linux: Option<(CentralPlace, Contact)>) {
    let mut servers = vec![(place(true, mac), Contact::Joined)];
    servers.extend(linux.map(|(linux, contact)| (place(false, linux), contact)));
    crate::probe::stand_in_central_servers(&app(), Some(servers));
}

/// What the other server answers.
fn answers(call: &Call) -> Option<Content> {
    let content = match call {
        Call::Overview {} => Content::of(&stand_in::filled("elsewhere", "1")),
        Call::Talk { .. } => Content::of(&Talk {
            revision: 1,
            whole: true,
            ..Talk::default()
        }),
        Call::Plans {} => Content::of(&Plans::default()),
        Call::CentralSettings {} => Content::of(&CentralSettings {
            central: "stand-in".into(),
            on: true,
            visible: VisibleProjects::All { except: Vec::new() },
            choices: vec![ProjectChoice {
                workspace: "elsewhere".into(),
                name: THERE.into(),
                path: "~/only-on-linux".into(),
                visible: true,
                barred: false,
            }],
            quiet: None,
        }),
        _ => return None,
    };
    content.ok()
}

fn settings_say(words: &str) -> bool {
    shown().is_some_and(|view| page::words(&view).contains(words))
}

/// Whether the tab in front of the central workspace says `words`.
fn tab_says(of: &Projects, words: &str) -> bool {
    let central = crate::probe::central_window(&of.a).and_then(|central| central.window());
    let content = central.and_then(|window| window.contentView());
    content.is_some_and(|view| page::words(&view).contains(words))
}

fn picture_of(of: &Projects, name: &str) {
    if let Some(central) = crate::probe::central_window(&of.a) {
        picture(&central, name);
    }
}

/// Whether both windows still have the row and show the central workspace, which nothing took for switched off.
fn stays(of: &Projects, c: &Window) -> bool {
    let windows = [&of.a, c];
    let has_all = windows
        .iter()
        .all(|window| count(window).is_some() && is_central_shown(window));
    let offers = |window: &&&Window| view(window).is_some_and(|view| page::button(&view, t("Einrichten …")).is_some());
    has_all && !windows.iter().any(|window| offers(&window))
}

pub(super) fn run(of: Projects, c: Window) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    ide_ui_settings::show_central(app().settings(), mtm);
    select_page(CENTRAL_TAB);
    stand(leaves(), Some((CentralPlace::default(), Contact::Joined)));
    let title = t("Die Zentrale zieht um");
    let probe = of.clone();
    wait_until(
        move || says(&probe.a, title) && settings_say(title),
        move |said| {
            check(
                "while it moves the views say so and keep the row",
                said && stays(&of, &c),
                format!("{:?}", texts(&of.a)),
            );
            picture_of(&of, "central-moved-under-way");
            super::settings::picture("central-moved-settings-under-way");
            arrived(of, c);
        },
    );
}

fn arrived(of: Projects, c: Window) {
    crate::probe::stand_in_server(&app(), Some(std::rc::Rc::new(answers)));
    stand(went(), Some((has("a"), Contact::Joined)));
    let note = tf(
        "Die Zentrale arbeitet auf {}. Was du hier einstellst, gilt dort.",
        &[LINUX],
    );
    let probe = of.clone();
    wait_until(
        move || {
            let is_read = says(&probe.a, stand_in::QUESTION) && !tab_says(&probe, LINUX);
            is_read && settings_say(THERE) && settings_say(&note)
        },
        move |came| {
            check(
                "after the move the views show what the other server has, and the settings name it",
                came && stays(&of, &c) && !says(&of.a, NIGHTLY) && texts(&of.a) == texts(&c),
                format!("{:?}", texts(&of.a)),
            );
            picture_of(&of, "central-moved");
            super::settings::picture("central-moved-settings");
            out_of_reach(&of, &c);
            twice(of, c);
        },
    );
}

/// What the views say while the other server is away, and where the app has no connection to it.
fn out_of_reach(of: &Projects, c: &Window) {
    let lost = (has("a"), Contact::Lost(None));
    let cases = [
        (
            Some(lost),
            tf("{} ist nicht erreichbar", &[LINUX]),
            "central-moved-away",
        ),
        (
            None,
            tf("Die Zentrale arbeitet auf {}", &[LINUX]),
            "central-moved-elsewhere",
        ),
    ];
    for (linux, title, name) in cases {
        stand(went(), linux);
        let said = [texts(&of.a), texts(c)];
        check(
            "a server out of reach is named, and nothing is offered in its place",
            said.iter().all(|said| *said == [title.clone()]) && stays(of, c),
            format!("{said:?}"),
        );
        picture_of(of, name);
    }
}

fn twice(of: Projects, c: Window) {
    stand(has("a"), Some((has("b"), Contact::Joined)));
    let said = texts(&of.a);
    check(
        "two of them show neither",
        said == [t("Zwei Zentralen")] && stays(&of, &c),
        format!("{said:?}"),
    );
    picture_of(&of, "central-moved-twice");
    let pressed = view(&of.a).is_some_and(|view| page::press_button(&view, t("Server-Einstellungen …")));
    wait_until(
        || selected_page() == Some(SERVER_TAB),
        move |leads| {
            check("the views lead to the settings of the servers", pressed && leads, "");
            back(of, c);
        },
    );
}

fn back(of: Projects, c: Window) {
    crate::probe::stand_in_server(&app(), None);
    crate::probe::stand_in_central_servers(&app(), None);
    let probe = of.a.clone();
    wait_until(
        move || says(&probe, NIGHTLY),
        move |shows| {
            check(
                "back at this Mac's server the views show what that one has",
                shows && stays(&of, &c),
                format!("{:?}", texts(&of.a)),
            );
            super::settings::run(of, c);
        },
    );
}
