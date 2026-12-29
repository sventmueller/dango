use serde_json::json;

use super::*;

fn listed(name: &str) -> Listed {
    Listed {
        name: name.into(),
        title: None,
        description: "Reads".into(),
        schema: json!({"type": "object", "a": 1, "b": 2}),
        says_it_reads: true,
    }
}

/// Whose host the address of each recipe has to be.
const HOSTS: [(&str, &str); RECIPES.len()] = [
    ("airtable", "airtable.com"),
    ("atlassian", "atlassian.com"),
    ("calendly", "calendly.com"),
    ("cloudflare", "cloudflare.com"),
    ("context7", "context7.com"),
    ("datadog", "datadoghq.com"),
    ("figma", "figma.com"),
    ("firecrawl", "firecrawl.dev"),
    ("gitlab", "gitlab.com"),
    ("grafana", "grafana.com"),
    ("linear", "linear.app"),
    ("microsoft-learn", "microsoft.com"),
    ("neon", "neon.tech"),
    ("pagerduty", "pagerduty.com"),
    ("resend", "resend.com"),
    ("semgrep", "semgrep.dev"),
    ("sentry", "sentry.dev"),
    ("stripe", "stripe.com"),
    ("supabase", "supabase.com"),
    ("todoist", "todoist.net"),
    ("trello", "trello.com"),
    ("vercel", "vercel.com"),
];

fn judged(recipe: &str, action: &str) -> Action {
    let action = Action::judged(listed(action), find(recipe));
    assert!(action.judged, "{recipe} does not judge {}", action.name);
    action
}

#[test]
fn every_recipe_reads_and_leads_to_an_https_address_of_its_vendor() {
    assert_eq!(all().len(), RECIPES.len());
    for (recipe, (id, host)) in all().iter().zip(HOSTS) {
        assert_eq!(recipe.id, id);
        assert!(crate::address::is_https(&recipe.address), "{id}");
        let (origin, _) = crate::address::split(&recipe.address).unwrap();
        let of = origin.strip_prefix("https://").unwrap();
        assert!(of == host || of.ends_with(&format!(".{host}")), "{id} is at {of}");
        assert_eq!(find(id), Some(recipe));
    }
}

#[test]
fn nothing_is_checked_yet_and_only_the_first_four_are_offered_so() {
    assert!(all().iter().all(|recipe| !recipe.checked));
    let offered: Vec<_> = all().iter().filter(|recipe| recipe.is_offered()).collect();
    let ids: Vec<_> = offered.iter().map(|recipe| recipe.id.as_str()).collect();
    assert_eq!(ids, ["context7", "gitlab", "linear", "sentry"]);
}

#[test]
fn every_recipe_judges_actions_but_the_one_whose_vendor_names_none() {
    for recipe in all() {
        assert_eq!(recipe.judges().next().is_none(), recipe.id == "linear", "{}", recipe.id);
    }
}

/// The first words of names that say an action changes something.
const CHANGES: [&str; 16] = [
    "add", "archive", "cancel", "create", "delete", "deploy", "edit", "execute", "manage", "merge", "remove", "save",
    "send", "set", "update", "write",
];

#[test]
fn no_action_named_after_a_change_counts_as_reading() {
    for recipe in all() {
        for (name, judged) in &recipe.actions {
            // Calendly puts the area before the name of an action.
            let own = name.rsplit_once('-').filter(|_| recipe.id == "calendly");
            let own = own.map_or(name.as_str(), |(_, own)| own);
            let first = own.split(|c: char| !c.is_ascii_lowercase()).next().unwrap_or_default();
            let reads = judged.class == Class::Read;
            assert!(!(reads && CHANGES.contains(&first)), "{}: {name}", recipe.id);
        }
    }
}

#[test]
fn what_deletes_pays_or_gives_rights_away_is_no_mere_change() {
    for (recipe, action) in [
        ("atlassian", "deleteJiraIssue"),
        ("atlassian", "enableConfluencePublicLink"),
        ("cloudflare", "execute"),
        ("neon", "run_sql"),
        ("pagerduty", "manage_schedules"),
        ("resend", "create-api-key"),
        ("sentry", "add_team_to_project"),
        ("stripe", "send_money"),
        ("stripe", "stripe_api_write"),
        ("supabase", "execute_sql"),
        ("vercel", "buy_domain"),
    ] {
        assert_eq!(judged(recipe, action).class, Class::Delete, "{recipe}: {action}");
    }
}

#[test]
fn what_strangers_write_and_what_goes_out_is_marked() {
    for (recipe, action) in [
        ("atlassian", "getJiraIssue"),
        ("gitlab", "list_work_items"),
        ("resend", "get-received-email"),
        ("sentry", "search_issues"),
        ("vercel", "get_runtime_logs"),
    ] {
        let action = judged(recipe, action);
        assert!(
            action.class == Class::Read && action.private && action.foreign,
            "{recipe}"
        );
    }
    let search = json!({"query": "x"});
    assert_eq!(judged("firecrawl", "firecrawl_search").reach(&search), Field::Others);
    assert_eq!(judged("sentry", "search_issues").reach(&search), Field::Own);
    assert_eq!(
        judged("trello", "trelloSearch").reach(&search),
        Field::Others,
        "its vendor names no arguments"
    );
    let page = json!({"url": "https://a.example/x"});
    assert_eq!(judged("firecrawl", "firecrawl_scrape").reach(&page), Field::Address);
    assert_eq!(judged("vercel", "web_fetch_vercel_url").reach(&page), Field::Address);
    assert!(judged("neon", "run_sql").takes_statement());
}

#[test]
fn what_no_recipe_judges_counts_as_the_worst_though_the_service_says_it_reads() {
    let action = Action::judged(listed("new_one"), find("context7"));
    assert!(action.class == Class::Write && action.private && action.foreign && !action.judged);
    assert_eq!(action.reach(&json!({"id": 4, "all": true})), Field::Plain);
    assert_eq!(action.reach(&json!({"id": 4, "text": "x"})), Field::Others);
    let known = Action::judged(listed("query-docs"), find("context7"));
    assert!(known.class == Class::Read && !known.private && known.foreign);
}

#[test]
fn an_action_whose_required_text_nobody_may_write_is_not_wordless() {
    let mut action = Action::judged(listed("get"), None);
    assert!(action.is_wordless(), "it requires nothing");
    action.schema = json!({
        "properties": {"id": {"type": "string"}, "page": {"type": "integer"}},
        "required": ["id", "page"],
    });
    assert!(!action.is_wordless(), "nobody says what the text is");
    action.fields.insert("id".into(), Field::Plain);
    assert!(action.is_wordless());
    for field in [Field::Own, Field::Others, Field::Address] {
        action.fields.insert("id".into(), field);
        assert!(!action.is_wordless(), "{field:?}");
    }
}

#[test]
fn the_mark_follows_the_meaning_and_not_the_order_of_a_schema() {
    let action = Action::judged(listed("a"), None);
    let mut same = action.clone();
    same.schema = json!({"b": 2, "a": 1, "type": "object"});
    assert_eq!(action.print(), same.print());
    for change in [
        |action: &mut Action| action.description.push('!'),
        |action: &mut Action| action.schema = json!({}),
        |action: &mut Action| action.class = Class::Delete,
    ] {
        let mut changed = action.clone();
        change(&mut changed);
        assert_ne!(action.print(), changed.print());
    }
}

#[test]
fn generated_text_goes_into_what_an_action_writes_and_never_into_its_target() {
    for (recipe, action, content, target) in [
        ("atlassian", "addOrEditJiraIssueComment", "commentBody", "issueIdOrKey"),
        ("gitlab", "create_issue", "description", "id"),
        ("grafana", "create_annotation", "text", "dashboardUID"),
        ("resend", "send-email", "text", "to"),
        ("vercel", "reply_to_toolbar_thread", "markdown", "threadId"),
    ] {
        let action = judged(recipe, action);
        assert_eq!(action.wording(content), Wording::Content, "{recipe}");
        assert_eq!(action.wording(target), Wording::Target, "{recipe}");
        assert_eq!(action.wording("new_one"), Wording::Unjudged, "{recipe}");
        assert_eq!(action.reach(&json!({content: "x"})), Field::Others, "{recipe}");
    }
    let send = crate::mail::actions()
        .into_iter()
        .find(|one| one.name == crate::mail::SEND);
    let send = send.unwrap();
    assert_eq!(send.wording("body"), Wording::Content);
    assert_eq!(send.wording("to"), Wording::Target);
    assert_eq!(judged("neon", "run_sql").wording("sql"), Wording::Target);
    assert_eq!(
        Action::judged(listed("new_one"), None).wording("body"),
        Wording::Unjudged
    );
}

#[test]
fn only_changing_actions_have_content_to_word() {
    for recipe in all() {
        for (name, judged) in &recipe.actions {
            let has_text = judged.fields.values().any(|field| *field == Field::Text);
            assert!(!has_text || judged.class == Class::Write, "{}: {name}", recipe.id);
        }
    }
}
