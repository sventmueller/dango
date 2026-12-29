use std::cell::{Cell, RefCell};

use serde_json::{Value, json};

use super::*;

mod hub;

/// A loudspeaker that plays until a test says it is done, and writes down what it was told.
#[derive(Default)]
struct Loud {
    playing: Cell<bool>,
    played: Cell<u64>,
    scheduled: Cell<u64>,
    told: RefCell<Vec<&'static str>>,
}

impl Loud {
    fn told(&self) -> Vec<&'static str> {
        self.told.take()
    }
}

impl Speaker for Loud {
    fn playing(&self) -> bool {
        self.playing.get()
    }

    fn played(&self) -> u64 {
        self.played.get()
    }

    fn play(&self, samples: &[i16]) -> Option<u64> {
        self.playing.set(true);
        self.told.borrow_mut().push("play");
        Some(self.scheduled.replace(self.scheduled.get() + samples.len() as u64))
    }

    fn flush(&self) {
        self.playing.set(false);
        self.told.borrow_mut().push("flush");
    }

    fn duck(&self) {
        self.told.borrow_mut().push("duck");
    }

    fn hold(&self) {
        self.told.borrow_mut().push("hold");
    }

    fn release(&self) {
        self.told.borrow_mut().push("release");
    }
}

/// A conversation, its loudspeaker and the time.
struct Scene {
    conversation: Conversation,
    loud: Loud,
    now: Instant,
}

impl Scene {
    /// A conversation the server just configured.
    fn begun() -> Scene {
        Scene::begun_in(Room::App)
    }

    fn begun_in(room: Room) -> Scene {
        let now = Instant::now();
        let mut scene = Scene {
            conversation: Conversation::new(now, room),
            loud: Loud::default(),
            now,
        };
        assert_eq!(scene.short(), ["later Quiet"]);
        assert_eq!(scene.hears(Event::Created), ["session.update"]);
        assert_eq!(scene.hears(Event::Updated), ["open", "Listening"]);
        scene
    }

    /// The steps since the last look in short: a message by its type, everything else by its name.
    fn short(&mut self) -> Vec<String> {
        let steps = self.conversation.take_steps();
        steps.iter().map(short).collect()
    }

    fn hears(&mut self, event: Event) -> Vec<String> {
        self.conversation.event(event, "de", &self.loud, self.now);
        self.short()
    }

    fn due(&mut self, timer: Timer) -> Vec<String> {
        self.conversation.due(timer, &self.loud, self.now);
        self.short()
    }

    fn answers(&mut self, call: &str, outcome: Outcome) -> Vec<String> {
        self.conversation.answered(call, outcome, &self.loud);
        self.short()
    }

    /// The user says `text`, transcribed as item `item`; what follows on the transcript.
    fn says(&mut self, item: &str, text: &str) -> Vec<String> {
        self.sounds(item);
        self.hears(transcript(item, text))
    }

    /// A sound begins, ends and becomes item `item`.
    fn sounds(&mut self, item: &str) {
        self.hears(Event::SpeechStarted);
        self.hears(Event::SpeechStopped);
        self.hears(Event::Committed(item.to_owned()));
    }

    /// The model speaks answer `item`, which plays on.
    fn speaks(&mut self, item: &str) -> Vec<String> {
        self.hears(Event::ResponseStarted("r".into()));
        self.hears(Event::Audio {
            item: item.to_owned(),
            samples: vec![0; 24_000],
        })
    }

    /// The model asks whether to do something, the user hears it out.
    fn asks(&mut self) {
        self.says("question", "Mach das");
        self.speaks("answer");
        self.hears(done(Vec::new()));
        self.loud.playing.set(false);
        self.conversation.drained(&self.loud, self.now);
        self.loud.told();
        self.short();
    }
}

fn short(step: &Step) -> String {
    match step {
        Step::Send(message) => {
            let message: Value = serde_json::from_str(message).unwrap();
            message["type"].as_str().unwrap().to_owned()
        }
        Step::OpenMicrophone => "open".to_owned(),
        Step::Show(phase) => format!("{phase:?}"),
        Step::Run(call) => format!("run {}", call.id),
        Step::Decide(decision) => format!("decide {decision:?}"),
        Step::Look(after) => format!("look {after}"),
        Step::Watch(id) => format!("watch {id}"),
        Step::Later(_, timer) => match timer {
            Timer::Transcript(item) => format!("later Transcript {item}"),
            timer => format!("later {timer:?}"),
        },
        Step::End(phase, reason) => format!("end {phase:?} {reason}"),
    }
}

fn transcript(item: &str, text: &str) -> Event {
    Event::Transcribed {
        item: item.to_owned(),
        text: Some(text.to_owned()),
    }
}

fn done(calls: Vec<Call>) -> Event {
    Event::ResponseDone {
        calls,
        usage: Usage::default(),
        cancelled: false,
        whole: true,
    }
}

fn call(id: &str, name: &str) -> Call {
    Call {
        id: id.to_owned(),
        name: name.to_owned(),
        arguments: json!({"session": "m-1", "text": "go on"}),
    }
}

fn error(answer: bool, code: &str) -> Event {
    Event::Error {
        answer,
        code: code.to_owned(),
        message: "no".to_owned(),
    }
}

const CREATE: &str = "response.create";
const OUTPUT: &str = "conversation.item.create";

#[test]
fn words_are_answered_and_a_noise_is_taken_out() {
    let mut scene = Scene::begun();
    assert_eq!(scene.hears(Event::SpeechStarted), ["Listening"]);
    assert_eq!(scene.hears(Event::SpeechStopped), ["Thinking"]);
    assert_eq!(scene.hears(Event::Committed("a".into())), ["later Transcript a"]);
    assert_eq!(scene.hears(transcript("a", "Was ist neu?")), ["Thinking", CREATE]);
    let mut scene = Scene::begun();
    assert_eq!(scene.says("a", "Äh."), ["conversation.item.delete", "Listening"]);
}

#[test]
fn an_answer_plays_quietly_under_a_noise_and_goes_on_after_it() {
    let mut scene = Scene::begun();
    scene.says("a", "Was ist neu?");
    assert_eq!(scene.speaks("answer"), ["Speaking"]);
    scene.loud.told();
    let begun = scene.hears(Event::SpeechStarted);
    assert_eq!(begun, ["later Hold(2)", "later LetGo(2)"]);
    assert_eq!(scene.loud.told(), ["duck"]);
    scene.due(Timer::Hold(2));
    assert_eq!(scene.loud.told(), ["hold"]);
    scene.due(Timer::LetGo(2));
    assert_eq!(scene.loud.told(), ["release", "duck"], "a radio does not end");
    scene.hears(Event::SpeechStopped);
    scene.hears(Event::Committed("b".into()));
    assert_eq!(scene.hears(transcript("b", "Hm.")), ["conversation.item.delete"]);
    assert_eq!(scene.loud.told(), ["release"]);
    scene.due(Timer::Hold(2));
    assert!(scene.loud.told().is_empty(), "the sound is over");
}

#[test]
fn words_cut_the_answer_where_it_was_heard_and_drop_what_still_comes_of_it() {
    let mut scene = Scene::begun();
    scene.says("a", "Was ist neu?");
    scene.speaks("answer");
    scene.loud.played.set(12_000);
    scene.sounds("b");
    let steps = {
        let event = transcript("b", "Stopp!");
        scene.conversation.event(event, "de", &scene.loud, scene.now);
        scene.conversation.take_steps()
    };
    let Step::Send(cut) = &steps[0] else {
        panic!("{steps:?}")
    };
    let cut: Value = serde_json::from_str(cut).unwrap();
    assert_eq!((&cut["item_id"], &cut["audio_end_ms"]), (&json!("answer"), &json!(500)));
    let steps: Vec<String> = steps.iter().map(short).collect();
    assert_eq!(steps, ["conversation.item.truncate", "Thinking", "response.cancel"]);
    assert!(!scene.loud.playing());
    scene.loud.told();
    assert!(scene.speaks("answer").is_empty(), "it is no longer played");
    assert!(scene.loud.told().is_empty());
    assert_eq!(scene.hears(done(vec![])), [CREATE], "the user gets the next answer");
}

#[test]
fn a_transcript_that_does_not_come_holds_nothing_up() {
    let mut scene = Scene::begun();
    scene.sounds("a");
    assert_eq!(scene.due(Timer::Transcript("a".into())), ["Listening"]);
    assert!(scene.due(Timer::Transcript("a".into())).len() <= 1);
    assert_eq!(
        scene.hears(transcript("a", "Was ist neu?")),
        ["Thinking", CREATE],
        "late words count still"
    );
}

#[test]
fn a_call_that_reads_is_spoken_about_and_one_that_acts_gets_a_tone() {
    let mut scene = Scene::begun();
    scene.says("a", "Was ist neu?");
    let calls = vec![call("c1", "overview"), call("c2", "list_workspaces")];
    assert_eq!(scene.hears(done(calls)), ["Thinking", "run c1", "run c2"]);
    assert_eq!(scene.answers("c1", Outcome::result(json!({}))), [OUTPUT]);
    assert_eq!(scene.answers("c2", Outcome::result(json!({}))), [OUTPUT, CREATE]);
    assert_eq!(scene.hears(done(vec![call("c3", "stop")])), ["Thinking", "run c3"]);
    let outcome = super::super::tools::sent(Ok::<_, String>("cmd".into()));
    assert_eq!(scene.answers("c3", outcome), [OUTPUT, "watch cmd"]);
    assert_eq!(scene.loud.told(), ["play"]);
}

#[test]
fn a_silent_call_is_neither_spoken_about_nor_confirmed() {
    let mut scene = Scene::begun();
    scene.says("a", "Was ist neu?");
    scene.hears(done(vec![call("c1", "stay_silent")]));
    let quiet = Outcome {
        quiet: true,
        ..Outcome::result(json!({}))
    };
    assert_eq!(scene.answers("c1", quiet), [OUTPUT, "Listening"]);
    assert!(scene.loud.told().is_empty());
}

#[test]
fn what_acts_in_the_users_name_runs_only_after_their_yes() {
    let mut scene = Scene::begun();
    scene.says("a", "Mach weiter");
    let refused = scene.hears(done(vec![call("c1", "send_prompt")]));
    assert_eq!(refused, ["Thinking", OUTPUT, CREATE], "the model did not ask");

    let mut scene = Scene::begun();
    scene.asks();
    scene.says("b", "Ja");
    assert_eq!(
        scene.hears(done(vec![call("c1", "send_prompt")])),
        ["Thinking", "run c1"]
    );

    let mut scene = Scene::begun();
    scene.asks();
    scene.says("b", "Nein");
    let refused = scene.hears(done(vec![call("c1", "send_prompt")]));
    assert_eq!(refused, ["Thinking", OUTPUT, CREATE]);
}

#[test]
fn a_yes_waits_for_what_the_user_said_since_and_may_be_taken_back() {
    let approved = || {
        let mut scene = Scene::begun();
        scene.asks();
        scene.says("b", "Ja");
        scene.sounds("c");
        let waits = scene.hears(done(vec![call("c1", "send_prompt")]));
        assert_eq!(waits, ["Thinking", "later Awaiting"]);
        scene
    };
    let mut scene = approved();
    let noise = scene.hears(transcript("c", "Hm."));
    assert!(noise.contains(&"run c1".to_owned()), "{noise:?}");

    let mut scene = approved();
    let words = scene.hears(transcript("c", "Nein, warte"));
    assert!(!words.contains(&"run c1".to_owned()), "{words:?}");
    assert!(words.ends_with(&[OUTPUT.to_owned(), CREATE.to_owned()]), "{words:?}");

    let mut scene = approved();
    let late = scene.due(Timer::Awaiting);
    assert_eq!(late.first().map(String::as_str), Some(OUTPUT), "{late:?}");
    assert!(!late.contains(&"run c1".to_owned()));
}

#[test]
fn calls_of_an_answer_the_user_cut_off_are_not_carried_out() {
    let mut scene = Scene::begun();
    scene.says("a", "Was ist neu?");
    scene.hears(Event::ResponseStarted("r".into()));
    scene.says("b", "Stopp!");
    let calls = scene.hears(done(vec![call("c1", "stop")]));
    assert!(!calls.contains(&"run c1".to_owned()), "{calls:?}");
    assert!(calls.contains(&CREATE.to_owned()), "{calls:?}");
}

#[test]
fn a_mac_that_refuses_or_sleeps_is_reported_once_nothing_else_runs() {
    let mut scene = Scene::begun();
    scene.conversation.mac_silent();
    assert_eq!(scene.short(), [OUTPUT, CREATE]);
    scene.conversation.mac_refused("Nein.");
    assert_eq!(scene.short(), [OUTPUT], "an answer is being written");
    assert_eq!(scene.hears(done(vec![])), [CREATE]);
}

#[test]
fn an_answer_of_the_mac_that_cannot_be_read_is_reported_too() {
    let mut scene = Scene::begun();
    scene.conversation.mac_unheard();
    assert_eq!(scene.short(), [OUTPUT, CREATE]);
}

#[test]
fn an_answer_waits_a_while_for_a_sound_to_end() {
    let mut scene = Scene::begun();
    scene.hears(Event::SpeechStarted);
    scene.conversation.mac_silent();
    assert_eq!(scene.short(), [OUTPUT, "later Answer"]);
    assert_eq!(scene.due(Timer::Answer), [CREATE]);
    assert!(scene.due(Timer::Answer).is_empty(), "it was answered");
}

#[test]
fn a_quiet_conversation_ends_and_a_playing_one_does_not() {
    let mut scene = Scene::begun();
    scene.now += SILENCE - Duration::from_secs(1);
    assert_eq!(scene.due(Timer::Quiet), ["later Quiet"]);
    scene.now += Duration::from_secs(1);
    scene.loud.playing.set(true);
    assert_eq!(scene.due(Timer::Quiet), ["later Quiet"]);
    scene.loud.playing.set(false);
    assert_eq!(scene.due(Timer::Quiet), ["end Ended "]);
    assert!(scene.hears(Event::SpeechStarted).is_empty(), "it is over");
    scene.conversation.lost("late");
    scene.conversation.mac_silent();
    assert!(scene.answers("c1", Outcome::refused("late")).is_empty());
    assert!(scene.short().is_empty(), "only the first end counts");
}

#[test]
fn an_error_ends_only_a_conversation_that_cannot_go_on() {
    let mut scene = Scene::begun();
    assert_eq!(scene.hears(error(false, "odd")), ["Listening"]);
    scene.says("a", "Was ist neu?");
    assert!(scene.hears(error(false, "odd")).is_empty(), "the answer is on its way");
    assert_eq!(scene.hears(error(true, "odd")), ["Listening"], "it does not come");
    assert_eq!(scene.hears(error(false, "invalid_api_key")), ["end Failed no"]);

    let mut fresh = Scene {
        conversation: Conversation::new(Instant::now(), Room::App),
        loud: Loud::default(),
        now: Instant::now(),
    };
    fresh.short();
    assert_eq!(fresh.hears(error(false, "odd")), ["end Failed no"], "never configured");
}

#[test]
fn an_answer_asked_for_too_early_comes_after_the_running_one() {
    let mut scene = Scene::begun();
    scene.says("a", "Was ist neu?");
    assert!(
        scene
            .hears(error(true, "conversation_already_has_active_response"))
            .is_empty()
    );
    assert_eq!(scene.hears(done(vec![])), [CREATE]);
}

#[test]
fn a_cut_answer_stays_cut_until_it_ends_and_a_refused_one_leaves_the_next_alone() {
    let mut scene = Scene::begun();
    scene.says("a", "Was ist neu?");
    scene.says("b", "Stopp!");
    let refused = scene.hears(error(true, "conversation_already_has_active_response"));
    assert!(refused.is_empty());
    assert!(scene.speaks("answer").is_empty(), "the cut one still runs");
    assert_eq!(scene.hears(error(true, "odd")), ["Listening"], "it does not come");
    assert_eq!(scene.speaks("next"), ["Speaking"]);
}

#[test]
fn a_round_that_reads_and_acts_is_spoken_about_without_a_tone() {
    for read_first in [true, false] {
        let mut scene = Scene::begun();
        scene.says("a", "Was ist neu?");
        scene.hears(done(vec![call("c1", "overview"), call("c2", "stop")]));
        let read = || Outcome::result(json!({}));
        let acted = || super::super::tools::sent(Ok::<_, String>("cmd".into()));
        let last = if read_first {
            scene.answers("c1", read());
            scene.answers("c2", acted())
        } else {
            scene.answers("c2", acted());
            scene.answers("c1", read())
        };
        assert_eq!(last.last().map(String::as_str), Some(CREATE), "{last:?}");
        assert!(scene.loud.told().is_empty());
    }
}

#[test]
fn a_refused_key_is_told_apart_from_a_broken_connection() {
    let mut scene = Scene::begun();
    scene.conversation.lost("HTTP 401");
    let refused = scene.short();
    let mut scene = Scene::begun();
    scene.conversation.lost("reset by peer");
    let broken = scene.short();
    assert!(broken[0].starts_with("end Failed") && broken[0].ends_with("reset by peer"));
    assert!(!refused[0].contains("401"), "{refused:?}");
}

#[test]
fn the_tone_is_short_and_fades_in_and_out() {
    let tone = chime();
    assert_eq!(tone.len(), 24 * 210);
    assert_eq!(tone.first(), Some(&0));
    assert!(tone.iter().all(|sample| sample.abs() <= 6_000));
}
