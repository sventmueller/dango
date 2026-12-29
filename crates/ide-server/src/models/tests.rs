use ide_agent::ProviderKind;
use ide_agent::stub::{Answer, Stub};
use ide_core::testing::{Scratch, scratch};

use super::*;

const CALLS: &str = r#"{"tool_calls": [{"index": 0, "id": "c", "function": {"name": "ready", "arguments": "{}"}}]}"#;

fn answer(delta: &str, reason: &str) -> Answer {
    let chunk = format!(r#"{{"choices": [{{"index": 0, "delta": {delta}, "finish_reason": "{reason}"}}]}}"#);
    Answer::events(&format!("data: {chunk}\n\ndata: [DONE]\n\n"))
}

fn at(base: &str) -> ServerModel {
    ServerModel {
        endpoint: Endpoint::new("local", ProviderKind::OpenAiCompatible, "Local", base),
        model: "m".into(),
    }
}

fn models(name: &str) -> (Scratch, Arc<ide_secrets::Memory>, Models) {
    let folder = scratch(name);
    let secrets = Arc::new(ide_secrets::Memory::default());
    let models = Models::open(folder.join("models.json"), secrets.clone()).unwrap();
    (folder, secrets, models)
}

/// What a request with the key of the one model says it is.
fn sends(models: &Models, stub: &Stub) -> Option<String> {
    let (provider, model) = models.provider("local").unwrap();
    check(&provider, &model, &Cancel::new()).unwrap();
    stub.seen().last().unwrap().header("authorization").map(str::to_owned)
}

#[test]
fn a_key_stays_out_of_the_file_and_goes_only_to_its_address() {
    let (folder, secrets, models) = models("server-models");
    let answers = || Stub::script(vec![answer(CALLS, "tool_calls"), answer(CALLS, "tool_calls")]).unwrap();
    let (first, second) = (answers(), answers());
    models.set(at(&first.url()), Some(" hush ")).unwrap();
    assert_eq!(sends(&models, &first).as_deref(), Some("Bearer hush"));
    let file = std::fs::read_to_string(folder.join("models.json")).unwrap();
    assert!(!file.contains("hush"), "{file}");

    // Somebody else changes the file, and the server starts again.
    std::fs::write(folder.join("models.json"), file.replace(&first.url(), &second.url())).unwrap();
    let again = Models::open(folder.join("models.json"), secrets.clone()).unwrap();
    assert_eq!(sends(&again, &second), None);

    // The user moves it without typing the key anew.
    models.set(at(&second.url()), None).unwrap();
    assert_eq!(secrets.get(&account("local")).unwrap(), None);
}

#[test]
fn a_service_without_its_key_is_not_asked_and_a_removed_one_is_gone() {
    let (_folder, secrets, models) = models("server-models-key");
    let anthropic = ServerModel {
        endpoint: Endpoint::preset(ProviderKind::Anthropic).unwrap(),
        model: "m".into(),
    };
    models.set(anthropic.clone(), None).unwrap();
    assert!(models.provider("anthropic").is_err());
    models.set(anthropic.clone(), Some("k")).unwrap();
    models.set(anthropic, None).unwrap();
    assert!(models.provider("anthropic").is_ok(), "the key stays with its address");
    models.remove("anthropic").unwrap();
    assert!(models.listed().is_empty() && models.provider("anthropic").is_err());
    assert_eq!(secrets.get(&account("anthropic")).unwrap(), None);
}

#[test]
fn the_key_of_a_model_that_could_not_be_kept_does_not_stay() {
    let (folder, secrets, models) = models("server-models-unkept");
    // A folder in its place takes no file.
    std::fs::create_dir_all(folder.join("models.json").join("x")).unwrap();
    assert!(models.set(at("http://localhost:1/v1"), Some("hush")).is_err());
    assert_eq!(secrets.get(&account("local")).unwrap(), None);
    assert!(!models.holds_keys());
}

#[test]
fn the_check_tells_a_model_that_calls_tools_from_one_that_only_answers() {
    let (_folder, _secrets, models) = models("server-models-check");
    let stub = Stub::script(vec![
        answer(CALLS, "tool_calls"),
        answer(r#"{"content": "I am ready."}"#, "stop"),
    ])
    .unwrap();
    models.set(at(&stub.url()), None).unwrap();
    let (provider, model) = models.provider("local").unwrap();
    assert_eq!(check(&provider, &model, &Cancel::new()), Ok(Ability::CallsTools));
    assert_eq!(check(&provider, &model, &Cancel::new()), Ok(Ability::AnswersOnly));
}
