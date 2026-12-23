use serde_json::{Value, json};

use super::*;

named_fields! {
    Timed { at: SystemTime as Time, text: String }
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Holds {
    #[serde(with = "As::<Time>")]
    at: SystemTime,
    #[serde(default, with = "As::<Maybe<Time>>")]
    ended: Option<SystemTime>,
    #[serde(with = "As::<Millis>")]
    took: Duration,
    #[serde(default, with = "As::<Maybe<Lines>>")]
    lines: Option<(u32, u32)>,
    #[serde(with = "As::<List<NameValue>>")]
    env: Vec<(String, String)>,
    #[serde(with = "As::<Shared<Values<String, Timed>>>")]
    places: Arc<HashMap<String, (SystemTime, String)>>,
    #[serde(with = "As::<Outcome<Keep<()>, Maybe<Keep<String>>>>")]
    sent: Result<(), Option<String>>,
    #[serde(with = "As::<Bytes>")]
    bytes: Vec<u8>,
}

fn holds(sent: Result<(), Option<String>>) -> Holds {
    let at = UNIX_EPOCH + Duration::from_millis(1_500);
    Holds {
        at,
        ended: None,
        took: Duration::from_millis(2_250),
        lines: Some((3, 7)),
        env: vec![("A".into(), "1".into())],
        places: Arc::new(HashMap::from([("x".to_owned(), (at, "y".to_owned()))])),
        sent,
        bytes: vec![0, 1, 250, 255],
    }
}

#[test]
fn a_value_is_written_to_be_read_without_rust() {
    assert_eq!(
        serde_json::to_value(holds(Ok(()))).unwrap(),
        json!({
            "at": 1500, "ended": null, "took": 2250, "lines": {"first": 3, "last": 7},
            "env": [{"name": "A", "value": "1"}], "places": {"x": {"at": 1500, "text": "y"}}, "sent": {"ok": null},
            "bytes": "AAH6/w==",
        })
    );
    let refused = serde_json::to_value(holds(Err(Some("no".into())))).unwrap();
    assert_eq!(refused["sent"], json!({"error": "no"}));
}

#[test]
fn both_the_written_form_and_the_derived_one_read() {
    let time = json!({"secs_since_epoch": 1, "nanos_since_epoch": 500_000_000});
    let derived = |sent: Value| {
        json!({
            "at": time, "took": {"secs": 2, "nanos": 250_000_000}, "lines": [3, 7], "env": [["A", "1"]],
            "places": {"x": [time, "y"]}, "sent": sent, "bytes": [0, 1, 250, 255],
        })
    };
    for sent in [Ok(()), Err(None), Err(Some("no".to_owned()))] {
        let expected = holds(sent.clone());
        let written = serde_json::to_string(&expected).unwrap();
        assert_eq!(serde_json::from_str::<Holds>(&written).unwrap(), expected);
        let came = derived(serde_json::to_value(&sent).unwrap()).to_string();
        assert_eq!(serde_json::from_str::<Holds>(&came).unwrap(), expected, "{came}");
    }
}

#[test]
fn what_cannot_be_read_costs_only_itself_where_the_form_says_so() {
    let read = |came: Value| serde_json::from_value::<Came<Readable<Lines>>>(came).unwrap().0;
    assert_eq!(read(json!({"first": 1, "last": 2})), Some((1, 2)));
    assert_eq!(read(json!(null)), None);
    assert_eq!(read(json!("all")), None);
}

#[test]
fn what_is_no_time_is_refused() {
    let read = |came: Value| serde_json::from_value::<Came<Time>>(came).is_ok();
    assert!(read(json!(0)));
    for broken in [json!("now"), json!(-1), json!({"secs": 1}), json!([1, 2])] {
        assert!(!read(broken.clone()), "{broken}");
    }
}

#[test]
fn a_time_keeps_its_milliseconds_only() {
    let at = UNIX_EPOCH + Duration::new(5, 123_456_789);
    assert_eq!(whole_millis(at), UNIX_EPOCH + Duration::from_millis(5_123));
    let written = serde_json::to_value(Written::<Time>(&at)).unwrap();
    assert_eq!(
        serde_json::from_value::<Came<Time>>(written).unwrap().0,
        whole_millis(at)
    );
}
