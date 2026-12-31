use super::*;

fn env(pairs: &[(&str, &Path)]) -> Variables {
    let pairs = pairs.iter();
    pairs
        .map(|(name, value)| ((*name).to_owned(), value.display().to_string()))
        .collect()
}

#[test]
fn a_model_of_a_sign_in_belongs_to_its_own_agent() {
    let dir = ide_core::testing::scratch("logins-models");
    let cache = r#"{"models":[{"slug":"gpt-a","visibility":"list"},{"slug":"gpt-b","visibility":"hide"}]}"#;
    std::fs::write(dir.join("models_cache.json"), cache).unwrap();
    let env = env(&[("CODEX_HOME", dir.path())]);
    let models = models(Agent::Codex, &env);
    let ids: Vec<&str> = models.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["subscription/codex/", "subscription/codex/gpt-a"]);
    let of = |agent, id: &str| Login::of(agent, id, env.clone(), &dir.join("connectors"));
    assert_eq!(of(Agent::Codex, ids[1]).unwrap().model(), Some("gpt-a"));
    assert!(of(Agent::Codex, ids[0]).unwrap().model().is_none());
    for (agent, id) in [
        (Agent::Claude, ids[1]),
        (Agent::Codex, "gpt-a"),
        (Agent::Codex, "subscription/codex/--config"),
        (Agent::Codex, "subscription/codex/a b"),
    ] {
        assert!(of(agent, id).is_none(), "{id}");
    }
}

#[test]
fn each_agent_says_in_its_own_way_whether_it_is_signed_in() {
    let (plan, key) = (Status::SignedIn { plan: true }, Status::SignedIn { plan: false });
    for (agent, said, status) in [
        (
            Agent::Claude,
            r#"{"loggedIn": true, "authMethod": "claude.ai"} Warning: soon over"#,
            &plan,
        ),
        (Agent::Claude, r#"{"loggedIn": true, "authMethod": "api_key"}"#, &key),
        (
            Agent::Claude,
            r#"{"loggedIn": false, "authMethod": "none"}"#,
            &Status::Out,
        ),
        (Agent::Claude, "a word", &Status::Out),
        (Agent::Codex, "Logged in using ChatGPT\n", &plan),
        (Agent::Codex, "Logged in using an API key\n", &key),
        (Agent::Codex, "Not logged in\n", &Status::Out),
        (
            Agent::OpenCode,
            r#"[{"id": "openai", "connections": [{"type": "credential", "method": "oauth"}]}]"#,
            &plan,
        ),
        (
            Agent::OpenCode,
            r#"[{"id": "openai", "connections": [{"type": "env", "name": "OPENAI_API_KEY"}]}]"#,
            &Status::Out,
        ),
        (
            Agent::OpenCode,
            r#"[{"id": "mistral", "connections": [{"type": "credential", "method": "key"}]}]"#,
            &Status::Out,
        ),
    ] {
        assert_eq!(&status_of(agent, said), status, "{said}");
    }
    assert!(plan.hint(Agent::Claude).is_none() && key.hint(Agent::Codex).is_none());
    assert!(Status::Out.hint(Agent::Codex).unwrap().contains("codex login"));
}

#[test]
fn claude_finds_its_entry_in_the_keychain_only_under_the_usual_folder_unnamed() {
    let of = |env: Variables| {
        let login = Login::of(
            Agent::Claude,
            "subscription/claude/",
            env,
            Path::new("/data/connectors"),
        );
        login.unwrap().variables(Path::new("/session")).unwrap()
    };
    let has = |env: &[(&'static str, String)], name: &str| env.iter().any(|(is, _)| *is == name);
    let usual = of(vec![("USER".into(), "me".into())]);
    assert!(has(&usual, "HOME") && has(&usual, "USER") && !has(&usual, "CLAUDE_CONFIG_DIR"));
    let account = of(env(&[("CLAUDE_CONFIG_DIR", Path::new("/data/accounts/a"))]));
    assert!(has(&account, "CLAUDE_CONFIG_DIR") && !has(&account, "HOME"));
}

#[test]
fn codex_keeps_its_sign_in_where_the_user_has_it() {
    let dir = ide_core::testing::scratch("logins-store");
    let login = Login::of(
        Agent::Codex,
        "subscription/codex/",
        env(&[("CODEX_HOME", dir.path())]),
        &dir.join("connectors"),
    )
    .unwrap();
    assert_eq!(login.codex_store(), None);
    for (config, store) in [
        ("cli_auth_credentials_store = \"keyring\"\n", Some("keyring")),
        (
            "model = \"a\"\ncli_auth_credentials_store='auto' # mine\n",
            Some("auto"),
        ),
        ("cli_auth_credentials_store = \"file\"\n", None),
        ("[profiles.a]\ncli_auth_credentials_store = \"keyring\"\n", None),
    ] {
        std::fs::write(dir.join("config.toml"), config).unwrap();
        assert_eq!(login.codex_store(), store, "{config}");
    }
}

#[test]
fn a_talk_leaves_the_database_of_the_users_opencode_and_stays_noted_until_it_did() {
    let dir = ide_core::testing::scratch("logins-talk");
    let asked = dir.join("asked");
    let deletes = |word: &str| {
        let script = format!("#!/bin/sh\necho \"$*\" >> '{}'\n{word}\n", asked.display());
        ide_core::testing::script(dir.path(), "opencode", &script)
    };
    let login = |agent: Agent| {
        let id = format!("subscription/{}/", agent.command());
        Login::of(agent, &id, Vec::new(), &dir.join("connectors")).unwrap()
    };
    let notes = || ide_core::atomic_write::entries(&dir.join(TALKS)).unwrap();

    let program = deletes("echo 'the database is locked'; exit 1");
    let talk = login(Agent::OpenCode).talk(&program).unwrap().unwrap();
    let id = talk.id.clone();
    assert_eq!(notes().len(), 1);
    drop(talk);
    assert_eq!(notes().len(), 1, "it is still to go");
    let deleted = std::fs::read_to_string(&asked).unwrap();
    assert_eq!(deleted, format!("session delete --standalone {id}\n"));

    let program = deletes("echo 'Session not found'; exit 1");
    forget(&program, &[], &id, &notes()[0]);
    assert!(notes().is_empty());
    assert!(login(Agent::Claude).talk(&program).unwrap().is_none());
}
