use std::sync::mpsc;
use std::time::Duration;

use ide_companion::{TextTail, from_json};

use super::*;
use crate::testing::{answer, scratch, stage, unlinked};

fn lines(lines: &[&str]) -> Detail {
    Detail::Text(TextTail::of(
        "zsh",
        lines.iter().map(|line| (*line).to_owned()).collect(),
        10,
    ))
}

fn receipt_in(fields: &[(String, Value)]) -> Receipt {
    let (key, value) = &fields[0];
    assert_eq!(key, RECEIPT_FIELD);
    from_json(value.text().unwrap()).unwrap()
}

#[test]
fn a_forwarded_answer_hands_its_outcome_and_detail_to_the_server() {
    let (sent, got) = answer();
    sent.done(Ok(()));
    assert_eq!(
        got.try_recv().ok(),
        Some(Forwarded {
            outcome: Outcome::Done,
            detail: None,
            asset: None,
            unclear: false,
        })
    );
    let (sent, got) = answer();
    sent.refuse("no");
    assert_eq!(got.try_recv().ok(), Some(Forwarded::refused("no")));
    let (sent, got) = answer();
    sent.detail(Err(Explained("none".into())));
    assert_eq!(got.try_recv().ok(), Some(Forwarded::refused("none")));
    let (sent, got) = answer();
    sent.detail(Ok(lines(&["a"])));
    assert_eq!(
        got.try_recv().ok(),
        Some(Forwarded {
            outcome: Outcome::Done,
            detail: Some(to_json(&lines(&["a"]))),
            asset: None,
            unclear: false,
        })
    );
}

#[test]
fn an_answer_that_leaves_open_whether_the_command_took_effect_says_so_to_the_server() {
    let (sent, got) = answer();
    sent.unclear("late");
    assert_eq!(got.try_recv().ok(), Some(Forwarded::unclear("late")));
    let (sent, got) = answer();
    sent.finish(Err(ide_ui_agent::Unsent::Unclear(Explained("slow".into())).into()));
    assert_eq!(got.try_recv().ok(), Some(Forwarded::unclear("slow")));
    let (sent, got) = answer();
    sent.finish(Err(ide_ui_agent::Unsent::Refused(Explained("ended".into())).into()));
    assert_eq!(got.try_recv().ok(), Some(Forwarded::refused("ended")));
}

#[test]
fn an_unclear_receipt_reads_as_a_refusal_to_an_older_iphone() {
    let stage = stage(Vec::new());
    let (cx, fake) = stage.linked("mac");
    Answer::new(&cx, "c1").unclear("late");
    Answer::new(&cx, "c2").refuse("no");
    let unclear = receipt_in(&fake.saved(&receipt_record("c1")).unwrap());
    assert_eq!(
        (unclear.outcome, unclear.unclear),
        (Outcome::Refused("late".into()), true)
    );
    let refused = receipt_in(&fake.saved(&receipt_record("c2")).unwrap());
    assert!(!refused.unclear);
}

#[test]
fn a_receipt_says_privately_whether_the_command_was_carried_out() {
    let stage = stage(Vec::new());
    let (cx, fake) = stage.linked("mac");
    Answer::new(&cx, "c1").done(Ok(()));
    Answer::new(&cx, "c2").refuse("no");
    let done = fake.saved(&receipt_record("c1")).unwrap();
    let receipt = receipt_in(&done);
    assert_eq!((receipt.command.as_str(), receipt.outcome), ("c1", Outcome::Done));
    assert!(matches!(&done[0].1, Value::Private { sealed: false, .. }));
    assert!(matches!(&done[1], (key, Value::Number(at)) if key == DETAIL_AT && *at > 0.0));
    let refused = receipt_in(&fake.saved(&receipt_record("c2")).unwrap());
    assert_eq!(refused.outcome, Outcome::Refused("no".into()));
    assert!(fake.calls().iter().all(|call| call.kind == RECEIPT_TYPE));
}

#[test]
fn a_small_detail_goes_inline_with_its_receipt_in_one_request() {
    let stage = stage(Vec::new());
    let (cx, fake) = stage.linked("mac");
    Answer::new(&cx, "c3").detail(Ok(lines(&["one", "two"])));
    let calls = fake.calls();
    let names: Vec<(&str, &str)> = (calls.iter())
        .map(|call| (call.kind.as_str(), call.name.as_str()))
        .collect();
    let (detail, receipt) = (detail_record("c3"), receipt_record("c3"));
    assert_eq!(
        names,
        [(DETAIL_TYPE, detail.as_str()), (RECEIPT_TYPE, receipt.as_str())]
    );
    let (key, value) = &calls[0].fields[0];
    assert_eq!(key, DETAIL_FIELD);
    assert_eq!(value.text().and_then(from_json::<Detail>), Some(lines(&["one", "two"])));
    assert_eq!(receipt_in(&calls[1].fields).outcome, Outcome::Done);
    Answer::new(&cx, "c4").detail(Err(Explained("none".into())));
    assert!(fake.saved(&detail_record("c4")).is_none());
    assert_eq!(
        receipt_in(&fake.saved(&receipt_record("c4")).unwrap()).outcome,
        Outcome::Refused("none".into())
    );
}

#[test]
fn a_detail_too_large_to_go_inline_is_written_to_a_scratch_file() {
    let stage = stage(Vec::new());
    let (cx, fake) = stage.linked("mac");
    let command = format!("large-{}", std::process::id());
    let file = std::env::temp_dir().join(format!("companion-detail-{command}.json"));
    let long = "x".repeat(DETAIL_INLINE_BYTES);
    Answer::new(&cx, &command).detail(Ok(lines(&[&long])));
    ide_core::testing::eventually(Duration::from_secs(10), "the scratch file", || file.exists());
    let written = std::fs::read_to_string(&file).unwrap();
    assert_eq!(from_json::<Detail>(&written), Some(lines(&[&long])));
    assert!(fake.calls().is_empty(), "the asset is saved back on the main thread");
    let _ = std::fs::remove_file(file);
}

#[test]
fn a_detail_with_its_file_removes_the_scratch_file_whether_or_not_it_was_saved() {
    let stage = stage(Vec::new());
    let (cx, fake) = stage.linked("mac");
    let dir = scratch("answer-asset");
    let asset = |name: &str| {
        let file = dir.join(name);
        std::fs::write(&file, "{}").unwrap();
        file
    };
    let saved = asset("saved.json");
    save_detail(
        &cx,
        "c5".into(),
        vec![(DETAIL_ASSET, Value::Asset(saved.clone()))],
        Some(saved.clone()),
    );
    assert!(!saved.exists());
    let fields = fake.saved(&detail_record("c5")).unwrap();
    assert_eq!(fields[0], (DETAIL_ASSET.to_owned(), Value::Asset(saved)));
    assert!(fake.saved(&receipt_record("c5")).is_some());
    fake.refuse(Some((25, "full")));
    let refused = asset("refused.json");
    save_detail(&cx, "c6".into(), Vec::new(), Some(refused.clone()));
    assert!(!refused.exists());
    let left = asset("unlinked.json");
    save_detail(&unlinked(), "c7".into(), Vec::new(), Some(left.clone()));
    assert!(!left.exists());
    assert!(fake.saved(&detail_record("c7")).is_none());
}

#[test]
fn answers_expire_after_their_lifetime_or_without_the_time_they_were_written() {
    let now = 10.0 * DETAIL_LIFETIME_MS;
    let at = |ms: f64| vec![(DETAIL_AT.to_owned(), Value::Number(ms))];
    let records = vec![
        ("old".to_owned(), at(now - DETAIL_LIFETIME_MS - 1.0)),
        ("fresh".to_owned(), at(now - 1.0)),
        (
            "timeless".to_owned(),
            vec![(DETAIL_AT.to_owned(), Value::Text("x".into()))],
        ),
    ];
    assert_eq!(expired(records, now), ["old", "timeless"]);
}

#[test]
fn the_sweep_looks_at_the_details_and_the_receipts() {
    let stage = stage(Vec::new());
    let (cx, fake) = stage.linked("mac");
    fake.holds(
        DETAIL_TYPE,
        "detail-old",
        vec![(DETAIL_AT.to_owned(), Value::Number(0.0))],
    );
    sweep(&cx);
    let kinds: Vec<(&str, String)> = (fake.calls().into_iter()).map(|call| (call.op, call.kind)).collect();
    assert_eq!(
        kinds,
        [("query", DETAIL_TYPE.to_owned()), ("query", RECEIPT_TYPE.to_owned())]
    );
    sweep(&unlinked());
    assert_eq!(fake.calls().len(), 2, "a state without the link sweeps nothing");
}

#[test]
fn work_for_an_answer_runs_off_the_main_thread_where_it_was_sent() {
    let (sent, got) = mpsc::channel();
    let on_thread = sent.clone();
    let (answer, _) = answer();
    answer.after(
        Off::Thread("companion-test"),
        move || {
            let _ = on_thread.send(std::thread::current().name().map(str::to_owned));
        },
        |_, (), answer| answer.done(Ok(())),
    );
    let (detail, _) = crate::testing::answer();
    detail.detail_after(Off::Lane(&ide_core::lane::WORK), move || {
        let _ = sent.send(Some("lane".to_owned()));
        Ok(lines(&[]))
    });
    let mut ran = [
        got.recv_timeout(Duration::from_secs(10)).unwrap(),
        got.recv_timeout(Duration::from_secs(10)).unwrap(),
    ];
    ran.sort();
    assert_eq!(ran, [Some("companion-test".to_owned()), Some("lane".to_owned())]);
}

#[test]
fn a_preview_is_read_off_the_main_thread() {
    let (sent, got) = mpsc::channel();
    let (answer, _) = answer();
    answer.preview_after(move || {
        let _ = sent.send(());
        Err(Explained("gone".into()))
    });
    assert!(got.recv_timeout(Duration::from_secs(10)).is_ok());
}

#[test]
fn a_command_the_server_handed_on_keeps_the_iphones_id_where_it_named_it() {
    let cx = unlinked();
    let named = Answer::forwarded(&cx, |_| {}, Some("c7".to_owned()));
    assert_eq!(named.command(), Some("c7"));
    named.done(Ok(()));
    let unnamed = Answer::forwarded(&cx, |_| {}, None);
    assert_eq!(unnamed.command(), None);
    unnamed.done(Ok(()));
    let direct = Answer::new(&cx, "c8");
    assert_eq!(direct.command(), Some("c8"));
    drop(direct);
}

#[test]
fn a_command_the_server_handed_on_is_refused_at_once_while_the_lane_is_full() {
    static FULL: ide_core::lane::Lane = ide_core::lane::Lane::new("companion-full", 1, 1);
    let (hold, held) = mpsc::channel::<()>();
    let (tell, started) = mpsc::channel();
    FULL.try_run(move || {
        let _ = tell.send(());
        let _ = held.recv();
    })
    .unwrap();
    started.recv().unwrap();
    FULL.try_run(|| ()).unwrap();
    let (sent, got) = answer();
    sent.after(Off::Lane(&FULL), || (), |_, (), answer| answer.done(Ok(())));
    assert_eq!(
        got.try_recv().ok(),
        Some(Forwarded::refused(t(
            "Der Mac ist gerade beschäftigt. Bitte gleich noch einmal."
        )))
    );
    drop(hold);
}
