use ide_central::model::Written;
use ide_central::wire::{
    Call, CardAsk, CardState, CentralOverview, Entries, EntryPlace, Said, SettingsPage, Talk, TalkEntry, Way,
};
use ide_companion::outbox::{Entry, Note};
use ide_companion::{Action, Command, Demo, Source};
use splat_i18n::t;

use super::cards::{self, Act, CardView};
use super::kept::{self, Held, KEPT};
use super::pages::Area;
use super::place::{Leads, leads};
use super::rows::{self, Change, Going, Row, Section, Seen, To};
use super::{Answer, Heard, Hub, Standing, demo};

const NOW: f64 = 1_000_000_000.0;

fn entry(id: u64, text: &str) -> TalkEntry {
    TalkEntry {
        id,
        at: 1,
        revision: id,
        said: Said::User {
            text: text.into(),
            project: None,
            spoken: false,
            files: Vec::new(),
        },
    }
}

fn talk(revision: u64, whole: bool, ids: impl IntoIterator<Item = u64>) -> Talk {
    Talk {
        revision,
        whole,
        entries: ids.into_iter().map(|id| entry(id, &format!("{revision}"))).collect(),
        ..Talk::default()
    }
}

fn on(talk: Talk) -> Answer {
    let overview = CentralOverview {
        on: true,
        ..CentralOverview::default()
    };
    Answer::On {
        overview: Some(Box::new(overview)),
        talk,
    }
}

fn heard(prefix: &str, answer: Answer) -> Heard {
    Heard {
        prefix: prefix.into(),
        name: prefix.to_uppercase(),
        answer,
    }
}

fn hub_of(talk: Talk) -> Hub {
    let mut hub = Hub::default();
    hub.take(vec![heard("a", on(talk))], true, None, NOW);
    hub
}

fn ids(hub: &Hub) -> Vec<u64> {
    let held = hub.held().expect("a hub");
    held.entries.iter().map(|entry| entry.id).collect()
}

fn silent() -> Answer {
    Answer::Silent("Away.".into())
}

#[test]
fn what_is_new_joins_what_is_held() {
    let mut hub = hub_of(talk(3, true, 1..=3));
    hub.take(vec![heard("a", on(talk(5, false, [2, 4])))], false, Some(3), NOW);
    assert_eq!(ids(&hub), [1, 2, 3, 4]);
    let held = hub.held().unwrap();
    assert_eq!(held.entry(2), Some(&entry(2, "5")));
    assert_eq!(held.revision, 5);
}

#[test]
fn a_look_from_before_a_change_does_not_take_it_back() {
    let mut hub = hub_of(talk(3, true, 1..=3));
    hub.changed("a", talk(5, false, [4]));
    hub.take(vec![heard("a", on(talk(4, false, [3])))], false, Some(3), NOW);
    assert_eq!(ids(&hub), [1, 2, 3, 4]);
    assert_eq!(hub.held().unwrap().revision, 5);
    hub.changed("b", talk(9, true, []));
    assert_eq!(ids(&hub), [1, 2, 3, 4], "another server's");
}

#[test]
fn a_whole_answer_keeps_only_the_earlier_ones_it_follows_on() {
    let mut first = talk(9, true, 5..=9);
    first.earlier = true;
    let mut hub = hub_of(first);
    let found = Entries {
        entries: (3..=4).map(|id| entry(id, "old")).collect(),
        earlier: true,
    };
    hub.earlier("a", 7, found.clone());
    assert_eq!(ids(&hub), [5, 6, 7, 8, 9], "asked from another place");
    hub.earlier("a", 5, found);
    assert_eq!(ids(&hub), [3, 4, 5, 6, 7, 8, 9]);

    let whole = |revision, ids| Talk {
        earlier: true,
        ..talk(revision, true, ids)
    };
    hub.changed("a", whole(20, 8..=12));
    assert_eq!(ids(&hub), [3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
    hub.changed("a", whole(40, 30..=31));
    assert_eq!(ids(&hub), [30, 31], "those between are missing");
    hub.changed("a", talk(41, true, []));
    assert!(ids(&hub).is_empty(), "the user forgot all of it");
}

#[test]
fn a_silent_mac_leaves_what_was_there_and_says_no_number() {
    let mut hub = demo::hub(NOW, false);
    assert!(hub.is_current());
    assert_eq!(hub.waiting(), Some(5));
    let prefix = hub.held().unwrap().prefix.clone();
    hub.take(vec![heard(&prefix, silent())], false, Some(7), NOW + 9.0);
    assert!(!hub.is_current());
    assert_eq!(hub.waiting(), None);
    assert_eq!(hub.silent(), Some("Away."));
    assert_eq!(hub.held().unwrap().read.to_bits(), NOW.to_bits());
    assert_eq!(hub.standing(), &Standing::Ready);
}

#[test]
fn servers_that_cannot_be_asked_leave_the_hub_as_it_was() {
    let mut hub = hub_of(talk(1, true, [1]));
    hub.silence("Locked.".into());
    assert!(!hub.is_current());
    assert_eq!((ids(&hub), hub.silent()), (vec![1], Some("Locked.")));
    let mut none = Hub::default();
    none.silence("Locked.".into());
    assert_eq!(none.standing(), &Standing::Silent("Locked.".into()));
}

#[test]
fn a_hub_goes_with_the_server_or_once_it_is_off() {
    for gone in [Answer::Off, Answer::Lacks, Answer::Unset] {
        let mut hub = hub_of(talk(1, true, [1]));
        hub.take(vec![heard("a", gone.clone())], false, Some(1), NOW);
        assert!(hub.held().is_none(), "{gone:?}");
        assert_ne!(hub.standing(), &Standing::Ready);
    }
    let mut hub = hub_of(talk(1, true, [1]));
    hub.take(Vec::new(), true, Some(1), NOW);
    assert!(hub.held().is_none());
    assert_eq!(hub.standing(), &Standing::Unpaired);
}

#[test]
fn without_a_hub_the_settings_name_the_nearest_reason() {
    let mut hub = Hub::default();
    assert_eq!(hub.standing(), &Standing::Unknown);
    hub.take(
        vec![heard("a", Answer::Lacks), heard("b", silent()), heard("c", Answer::Off)],
        true,
        None,
        NOW,
    );
    assert_eq!(hub.standing(), &Standing::Off);
    let all = [
        Standing::Unknown,
        Standing::Unpaired,
        Standing::Lacks,
        Standing::Off,
        Standing::Unset,
        Standing::Ready,
    ];
    for standing in all {
        let (value, line) = standing.words();
        assert!(!value.is_empty() && !line.is_empty(), "{standing:?}");
    }
}

#[test]
fn of_several_the_chosen_one_shows() {
    let both = || vec![heard("a", on(talk(1, true, [1]))), heard("b", on(talk(1, true, [2])))];
    let mut hub = Hub::default();
    hub.take(both(), true, None, NOW);
    assert_eq!(hub.held().unwrap().prefix, "a");
    assert_eq!(hub.servers().len(), 2);
    hub.choose("b");
    hub.take(both(), true, None, NOW);
    assert_eq!(ids(&hub), [2]);
    hub.take(vec![heard("a", silent()), heard("b", silent())], true, Some(1), NOW);
    assert_eq!(hub.servers().len(), 2, "a silent one may be back");
}

#[test]
fn an_answer_from_before_a_change_of_server_is_dropped() {
    let mut hub = hub_of(talk(3, true, 1..=3));
    let turn = hub.turn();
    hub.choose("b");
    let late = vec![heard("a", on(talk(3, false, []))), heard("b", on(talk(1, true, [7])))];
    hub.hear(turn, late, true, Some(3), NOW);
    assert!(hub.held().is_none());
    let both = || vec![heard("a", on(talk(3, true, 1..=3))), heard("b", on(talk(1, true, [7])))];
    hub.hear(hub.turn(), both(), true, None, NOW);
    assert!(hub.shows("b"), "the wish outlived the late answer");
    assert_eq!(ids(&hub), [7]);
}

#[test]
fn a_server_is_taken_over_only_with_a_whole_conversation() {
    let mut hub = Hub::default();
    hub.take(vec![heard("a", on(talk(3, false, [3])))], true, None, NOW);
    assert!(hub.held().is_none());
    hub.take(vec![heard("a", on(talk(3, true, 1..=3)))], true, None, NOW);
    assert_eq!(ids(&hub), [1, 2, 3]);
}

#[test]
fn a_wish_stays_until_its_server_answered() {
    let first = || heard("a", on(talk(1, true, [1])));
    let waiting = || {
        let mut hub = hub_of(talk(1, true, [1]));
        hub.choose("b");
        hub.take(vec![first(), heard("b", silent())], true, None, NOW);
        assert!(hub.shows("a"), "something shows meanwhile");
        hub
    };
    let back = || vec![first(), heard("b", on(talk(1, true, [2])))];

    let mut hub = waiting();
    hub.take(vec![first()], false, Some(1), NOW);
    hub.take(back(), true, Some(1), NOW);
    assert!(hub.shows("b"));
    hub.take(back(), true, Some(1), NOW);
    assert!(hub.shows("b"), "a wish counts once");

    let mut hub = waiting();
    hub.take(vec![first(), heard("b", Answer::Off)], true, Some(1), NOW);
    hub.take(back(), true, Some(1), NOW);
    assert!(hub.shows("a"), "it answered that it has none");

    let mut hub = waiting();
    hub.stay();
    hub.take(back(), true, Some(1), NOW);
    assert!(hub.shows("a"), "the user writes to the one shown");
}

#[test]
fn a_forgotten_server_goes_at_once_whatever_the_others_say() {
    let mut hub = Hub::default();
    let both = || vec![heard("a", on(talk(1, true, [1]))), heard("b", on(talk(1, true, [2])))];
    hub.take(both(), true, None, NOW);
    hub.forget("b");
    assert!(hub.shows("a"));
    assert_eq!(hub.servers().len(), 1);
    let turn = hub.turn();
    hub.forget("a");
    assert!(hub.held().is_none() && hub.servers().is_empty());
    assert_eq!(hub.standing(), &Standing::Unknown);
    hub.hear(turn, both(), true, Some(1), NOW);
    assert!(hub.held().is_none(), "asked while it was still paired");
}

#[test]
fn a_card_knows_its_server_after_another_took_its_place() {
    let on_card = |prefix: &str| {
        let mut hub = Hub::default();
        let mut talk = talk(1, true, []);
        let demo = demo::hub(NOW, false);
        talk.entries.push(demo.held().unwrap().entry(6).unwrap().clone());
        hub.take(vec![heard(prefix, on(talk))], true, None, NOW);
        hub
    };
    let card_of = |hub: &Hub| {
        let sections = shown(hub, &[], false, 9);
        let mut cards = sections.into_iter().flat_map(|section| section.rows);
        cards.find_map(|row| match row {
            Row::Card(card) => Some(card),
            _ => None,
        })
    };
    let hub = on_card("a");
    let open = card_of(&hub).unwrap();
    assert!(hub.shows(&open.server));
    let other = on_card("b");
    assert!(!other.shows(&open.server));
    assert_ne!(card_of(&other), Some(open), "its buttons are drawn anew");
}

#[test]
fn the_device_keeps_the_end_of_the_conversation() {
    assert!(kept::path().is_some_and(|path| path.ends_with("Library/Application Support/hub.json")));
    let folder = std::env::temp_dir().join(format!("hub-kept-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("hub.json");
    assert_eq!(kept::read(&path).unwrap(), None);

    let mut hub = hub_of(talk(99, true, 1..=99));
    let held = hub.held().unwrap().to_keep();
    assert_eq!(held.entries.len(), KEPT);
    assert!(held.earlier);
    std::fs::write(&path, serde_json::to_vec(&held).unwrap()).unwrap();
    let read = kept::read(&path).unwrap();
    assert_eq!(read.as_ref(), Some(&held));

    hub = Hub::from_kept(read);
    assert!(!hub.is_current(), "until its server answers");
    assert_eq!(hub.standing(), &Standing::Ready);
    hub.take(vec![heard("a", on(talk(100, false, [2, 100])))], true, Some(99), NOW);
    assert_eq!(ids(&hub).first(), Some(&60), "one from before leaves no gap");
    assert!(hub.is_current());

    std::fs::write(&path, b"{").unwrap();
    assert_eq!(kept::read(&path).unwrap(), None);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn an_entry_leads_to_its_card_its_thread_or_its_project() {
    let at = |place: EntryPlace| leads(&place, demo::PREFIX, &Demo);
    let card = EntryPlace {
        card: Some(4),
        ..EntryPlace::default()
    };
    assert_eq!(at(card), Some(Leads::Card(4)));
    let workspace = Demo.workspaces().remove(0);
    let session = (Demo.sessions(&workspace.id).into_iter())
        .find(|session| session.thread.is_some())
        .unwrap();
    let thread = EntryPlace {
        thread: session.thread.clone(),
        ..EntryPlace::default()
    };
    assert_eq!(
        at(thread.clone()),
        Some(Leads::Session(Box::new(workspace.clone()), session))
    );
    assert_eq!(leads(&thread, "other", &Demo), None, "of another server");
    let project = EntryPlace {
        project: workspace.name.clone(),
        thread: Some("closed since".into()),
        ..EntryPlace::default()
    };
    assert_eq!(at(project), Some(Leads::Workspace(workspace)));
    assert_eq!(at(EntryPlace::default()), None);
}

fn card(hub: &Hub, id: u64) -> (ide_central::wire::Card, CardView) {
    let Said::Card(card) = &hub.held().unwrap().entry(id).unwrap().said else {
        panic!("no card");
    };
    (card.clone(), CardView::of(demo::PREFIX, id, card))
}

#[test]
fn a_card_shows_all_it_sends_and_is_decided_as_it_shows() {
    let hub = demo::hub(NOW, false);
    let (card, view) = card(&hub, 6);
    let CardAsk::Work { text, .. } = &card.ask else {
        panic!("no work");
    };
    assert_eq!(&view.text, text);
    assert_eq!(view.act, Act::Decide(t("Agent starten")));
    assert_eq!(view.marks.len(), 1);
    let answer = Call::AnswerCard {
        card: 6,
        revision: 1,
        go: true,
        spoken: false,
    };
    assert_eq!(view.decide(true), answer);
    assert!(matches!(view.reword("Less"), Some(Call::ChangeCard { card: 6, revision: 1, text, .. }) if text == "Less"));
}

#[test]
fn a_card_for_several_projects_asks_which_first() {
    let mut hub = demo::hub(NOW, false);
    let (_, view) = card(&hub, 7);
    let Act::Choose(fits) = &view.act else {
        panic!("{:?}", view.act);
    };
    assert!(!view.can_change());
    let names: Vec<String> = fits.iter().map(cards::named).collect();
    assert_ne!(names[0], names[1], "two projects of one name");
    let chosen = view.for_project(&fits[1].workspace).unwrap();
    let answered = demo::answer(hub.held().unwrap(), &chosen, 1);
    hub.changed(demo::PREFIX, answered);
    let (_, view) = card(&hub, 7);
    assert_eq!(view.act, Act::Decide(t("Agent starten")));
    assert_eq!(view.revision, 2);
    assert!(view.facts[0].ends_with(&names[1]));
}

#[test]
fn nothing_the_app_does_not_know_can_be_confirmed() {
    let hub = demo::hub(NOW, false);
    let (known, _) = card(&hub, 6);
    let act = |change: &dyn Fn(&mut ide_central::wire::Card)| {
        let mut card = known.clone();
        change(&mut card);
        CardView::of(demo::PREFIX, 6, &card).act
    };
    assert_eq!(act(&|card| card.ask = CardAsk::Unknown), Act::Elsewhere);
    assert_eq!(act(&|card| card.state = CardState::Unknown), Act::Elsewhere);
    assert_eq!(act(&|card| card.state = CardState::Taken), Act::Decided);
    let unknown_way = act(&|card| {
        if let CardAsk::Work { way, .. } = &mut card.ask {
            *way = Way::Unknown;
        }
    });
    assert_eq!(unknown_way, Act::Elsewhere);
}

fn written(_: u64) -> Written {
    Written {
        days: 0,
        time: "03:12".into(),
        date: "1.1.".into(),
        day: String::new(),
    }
}

fn shown(hub: &Hub, outbox: &[Entry], sending: bool, most: usize) -> Vec<Section> {
    rows::sections(
        hub,
        &Seen {
            outbox,
            sending: &|_| sending,
            most,
            now: 2_000_000,
            written: &written,
            named: &str::to_owned,
        },
    )
}

fn say(text: &str, sent: f64) -> Entry {
    let action = Action::Say {
        server: "a-server".into(),
        text: text.into(),
    };
    let command = Command {
        id: text.into(),
        sent,
        action,
        spoken: false,
    };
    Entry::new(command, Vec::new())
}

#[test]
fn what_waits_stands_above_the_conversation() {
    let sections = shown(&demo::hub(NOW, false), &[], false, rows::PAGE);
    let titles: Vec<_> = sections.iter().map(|section| section.title).collect();
    let all = ["Wartet auf dich", "Läuft", "Als Nächstes", "Gespräch"].map(|title| Some(t(title)));
    assert_eq!(titles, all);
    assert_eq!(sections[0].rows.len(), 5);
    assert_eq!(rows::find(&sections, 6), Some((3, 6)));
    assert_eq!(rows::find(&sections, 99), None);
    let away = shown(&demo::hub(NOW, true), &[], false, rows::PAGE);
    assert!(matches!(&away[0].rows[..], [Row::Stale(line)] if line.contains("03:12")));
    assert_eq!(away.len(), 5);
    assert!(shown(&Hub::default(), &[], false, rows::PAGE).is_empty());
}

fn leads_to(sections: &[Section]) -> Vec<(String, To)> {
    let rows = sections.iter().flat_map(|section| &section.rows);
    rows.filter_map(|row| match row {
        Row::Lead { title, to, .. } => Some((title.clone(), to.clone())),
        _ => None,
    })
    .collect()
}

#[test]
fn what_is_of_the_central_workspace_opens_its_page() {
    let leads = leads_to(&shown(&demo::hub(NOW, false), &[], false, rows::PAGE));
    let to = |title: &str| leads.iter().find(|(known, _)| known == title).unwrap().1.clone();
    let mail = To::Area(Area::Drafts, Some("mail".into()));
    assert_eq!(
        leads.iter().filter(|(_, to)| *to == mail).count(),
        2,
        "it waits and stands in the conversation"
    );
    assert_eq!(to("Morning overview"), To::Area(Area::Plans, Some("morning".into())));
    assert_eq!(to(t("Vorschlag für eine Notiz")), To::Area(Area::Memory, None));
    assert!(matches!(to("Gmail"), To::Told(_)), "a service is signed in on the Mac");
    assert!(matches!(to("New pricing page"), To::Place(place) if place.thread.is_some()));
}

#[test]
fn what_it_may_not_read_leads_to_where_that_is_changed() {
    let to = |page| {
        let mut talk = talk(1, true, []);
        let text = "Closed.".to_owned();
        talk.entries.push(TalkEntry {
            said: Said::Barred { text, page },
            ..entry(1, "")
        });
        leads_to(&shown(&hub_of(talk), &[], false, 9)).pop().map(|(_, to)| to)
    };
    assert_eq!(to(SettingsPage::Central), Some(To::Area(Area::Settings, None)));
    assert!(matches!(to(SettingsPage::Connectors), Some(To::Told(_))));
    assert!(matches!(to(SettingsPage::MacSources), Some(To::Told(_))));
}

#[test]
fn many_that_run_show_the_first_and_a_way_to_all() {
    let hub = hub_with(|overview| {
        let one = overview.running[0].clone();
        overview.running = (0..9)
            .map(|id| ide_central::wire::RunningEntry {
                id: id.to_string(),
                ..one.clone()
            })
            .collect();
        overview.projects = 3;
    });
    let rows = &shown(&hub, &[], false, 9)[1].rows;
    assert_eq!(rows.len(), 6);
    assert_eq!(rows.last(), Some(&Row::All(Area::Tasks)));
    let blind = hub_with(|overview| {
        *overview = CentralOverview {
            on: true,
            ..CentralOverview::default()
        };
    });
    assert_eq!(
        leads_to(&shown(&blind, &[], false, 9))
            .first()
            .map(|(_, to)| to.clone()),
        Some(To::Area(Area::Settings, None))
    );
}

/// The sample hub with what `change` makes of its overview.
fn hub_with(change: impl FnOnce(&mut CentralOverview)) -> Hub {
    let sample = demo::hub(NOW, false);
    let mut overview = sample.held().unwrap().overview.clone();
    change(&mut overview);
    let mut hub = Hub::default();
    let answer = Answer::On {
        overview: Some(Box::new(overview)),
        talk: talk(1, true, [1]),
    };
    hub.take(vec![heard("a", answer)], true, None, NOW);
    hub
}

#[test]
fn the_way_to_all_threads_stands_while_none_works() {
    let hub = hub_with(|overview| {
        overview.running.clear();
        overview.next.clear();
    });
    let sections = shown(&hub, &[], false, 9);
    assert_eq!(sections[1].rows, [Row::NothingRuns, Row::All(Area::Tasks)]);
    assert_eq!(sections[2].rows, [Row::All(Area::Plans)]);
}

#[test]
fn a_file_stands_under_what_was_said_with_it() {
    let file = ide_central::wire::DraftAttachment {
        id: "f".into(),
        name: "a.pdf".into(),
        size: 9,
    };
    let mut talk = talk(1, true, []);
    talk.entries.push(TalkEntry {
        said: Said::User {
            text: String::new(),
            project: None,
            spoken: false,
            files: vec![file],
        },
        ..entry(1, "")
    });
    let sections = shown(&hub_of(talk), &[], false, 9);
    let rows = &sections.last().expect("the conversation").rows;
    assert!(matches!(&rows[1], Row::File { id: 1, file, .. } if file == "f"));
}

#[test]
fn earlier_entries_are_offered_and_an_empty_conversation_says_so() {
    let hub = hub_of(talk(9, true, 1..=9));
    let rows = &shown(&hub, &[], false, 4)[1].rows;
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0], Row::Earlier);
    assert!(!shown(&hub, &[], false, 9)[1].rows.contains(&Row::Earlier));
    let empty = shown(&hub_of(talk(1, true, [])), &[], false, 9);
    assert_eq!(empty[0].rows[0], Row::NothingWaits);
    assert!(
        matches!(
            &empty[0].rows[1..],
            [Row::Lead {
                to: To::Area(Area::Settings, None),
                ..
            }]
        ),
        "no project is chosen"
    );
    assert_eq!(empty[1].rows, [Row::Silence]);
}

#[test]
fn what_the_user_wrote_shows_until_the_mac_has_it() {
    let mut hub = hub_of(talk(1, true, []));
    let mut refused = say("No", 5_000.0);
    refused.note = Some(Note::Refused("Off.".into()));
    let outbox = [refused, say("Yes", 5_000.0)];
    let going = |hub: &Hub, sending| -> Vec<Going> {
        let rows = shown(hub, &outbox, sending, 9).remove(1).rows;
        let going = rows.into_iter().filter_map(|row| match row {
            Row::Going { going, .. } => Some(going),
            _ => None,
        });
        going.collect()
    };
    let no = Going::Refused("Off.".into());
    assert_eq!(going(&hub, false), [no.clone(), Going::Waits]);
    assert_eq!(going(&hub, true), [no.clone(), Going::Sending]);
    let mut arrived = talk(2, false, []);
    let mut earlier = entry(1, "Yes");
    earlier.at = 3;
    arrived.entries.push(earlier);
    hub.changed("a", arrived.clone());
    assert_eq!(going(&hub, true).len(), 2, "said before, in the same words");
    arrived.entries[0].at = 5;
    hub.changed("a", arrived);
    assert_eq!(going(&hub, true), [no]);
}

#[test]
fn a_list_changes_only_where_it_reads_differently() {
    let rows = |ids: std::ops::RangeInclusive<u64>| shown(&hub_of(talk(1, true, ids)), &[], false, 99);
    let old = rows(1..=3);
    assert_eq!(rows::change(&old, &old), Change::None);
    let mut new = rows(1..=5);
    new[1].rows[1] = Row::Works;
    let grown = Change::Rows {
        changed: vec![(1, 1)],
        new: vec![(1, 3), (1, 4)],
    };
    assert_eq!(rows::change(&old, &new), grown);
    assert_eq!(rows::change(&new, &old), Change::Whole);
    assert_eq!(rows::change(&[], &old), Change::Whole);
}

#[test]
fn what_stays_leaves_out_that_the_agent_works() {
    let works = Talk {
        works: true,
        ..talk(1, true, [1])
    };
    let held = Held::new(("a".into(), "A".into()), CentralOverview::default(), works, NOW);
    let read: Held = serde_json::from_slice(&serde_json::to_vec(&held).unwrap()).unwrap();
    assert!(held.works && !read.works);
}
