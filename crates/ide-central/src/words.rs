//! Whether what the central agent wants to do stands in what the user said (docs/phase-43.md, E626): judged by the
//! text alone, never by the model.

use serde_json::Value;

fn even(text: &str) -> String {
    text.replace("\r\n", "\n").trim().to_owned()
}

/// Whether `text` is all of what the user `said` and nothing else.
pub fn is_verbatim(text: &str, said: &str) -> bool {
    let text = even(text);
    !text.is_empty() && text == even(said)
}

/// A project by the name the user calls it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Called {
    pub workspace: String,
    pub name: String,
}

/// The projects `said` names, one group for each name in it; a group of several stands for projects of the same name.
pub fn named(said: &str, projects: &[Called]) -> Vec<Vec<String>> {
    let said = said.to_lowercase();
    let mut names: Vec<String> = projects
        .iter()
        .map(|project| even(&project.name).to_lowercase())
        .collect();
    names.retain(|name| !name.is_empty());
    names.sort_by_key(|name| std::cmp::Reverse(name.len()));
    names.dedup();
    let mut taken: Vec<std::ops::Range<usize>> = Vec::new();
    let mut groups = Vec::new();
    // The longest first, so that `shop-api` does not also count as `shop`.
    for name in names {
        let free = |at: usize| {
            let range = at..at + name.len();
            let is_free = !taken
                .iter()
                .any(|held| held.start < range.end && range.start < held.end);
            (is_free && is_word(&said, &range)).then_some(range)
        };
        let found: Vec<_> = said.match_indices(&name).filter_map(|(at, _)| free(at)).collect();
        if found.is_empty() {
            continue;
        }
        taken.extend(found);
        let alike = projects
            .iter()
            .filter(|project| even(&project.name).to_lowercase() == name);
        groups.push(alike.map(|project| project.workspace.clone()).collect());
    }
    groups
}

/// Whether `range` of `text` is not a part of a longer word.
fn is_word(text: &str, range: &std::ops::Range<usize>) -> bool {
    let holds = |letter: Option<char>| letter.is_some_and(|letter| letter.is_alphanumeric() || letter == '_');
    let before = text.get(..range.start).and_then(|text| text.chars().next_back());
    let after = text.get(range.end..).and_then(|text| text.chars().next());
    !holds(before) && !holds(after)
}

/// Whether every text among `arguments` that is not one of the `plain` fields stands in what the user `said` word for
/// word; an object inside them has names of its own, which nobody said.
pub fn stand_in(arguments: &Value, said: &str, plain: impl Fn(&str, &Value) -> bool) -> bool {
    let said = even(said);
    fn stands(value: &Value, said: &str) -> bool {
        match value {
            Value::Null => true,
            Value::String(text) => said.contains(&even(text)),
            Value::Array(items) => items.iter().all(|item| stands(item, said)),
            Value::Bool(_) | Value::Number(_) | Value::Object(_) => false,
        }
    }
    let fields = arguments.as_object().into_iter().flatten();
    fields
        .filter(|(name, value)| !plain(name, value))
        .all(|(_, value)| stands(value, &said))
}

/// What the user asked to have noted, if `note` is that: all of what they `said`, or what follows its first colon or
/// line break, as in “Remember: …”.
pub fn is_asked_note(note: &str, said: &str) -> bool {
    let said = even(said);
    let after = |mark: char| said.split_once(mark).map(|(_, rest)| rest.to_owned());
    is_verbatim(note, &said)
        || [':', '\n']
            .into_iter()
            .filter_map(after)
            .any(|rest| is_verbatim(note, &rest))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn projects() -> Vec<Called> {
        [
            ("1", "shop"),
            ("2", "shop-api"),
            ("3", "Notizen"),
            ("4", "app"),
            ("5", "app"),
        ]
        .map(|(workspace, name)| Called {
            workspace: workspace.into(),
            name: name.into(),
        })
        .to_vec()
    }

    #[test]
    fn only_the_whole_text_is_verbatim() {
        let said = " Run the tests in shop.\r\nThen stop. ";
        assert!(is_verbatim("Run the tests in shop.\nThen stop.", said));
        for changed in [
            "Run the tests in shop.",
            "Run the tests in shop.\nThen stop. And push.",
            "run the tests in shop.\nThen stop.",
            "",
        ] {
            assert!(!is_verbatim(changed, said), "{changed}");
        }
        assert!(!is_verbatim(" ", " "), "nothing is no instruction");
    }

    #[test]
    fn a_project_is_named_by_its_whole_name_and_two_of_one_name_both_fit() {
        let of = |said: &str| named(said, &projects());
        assert_eq!(of("Fix the build in SHOP, please"), [["1"]]);
        assert_eq!(of("Fix shop-api"), [["2"]]);
        assert_eq!(of("shop-api and shop"), [["2"], ["1"]]);
        assert_eq!(of("Öffne notizen."), [["3"]]);
        assert_eq!(of("Start the app"), [["4", "5"]]);
        assert!(of("a workshop on shopping").is_empty());
        assert!(named("anything", &[]).is_empty());
    }

    #[test]
    fn a_search_stands_in_the_users_words_or_not() {
        let said = "Look up “objc2 release notes” on the web";
        let plain = |name: &str, _: &Value| name == "limit";
        assert!(stand_in(
            &json!({"query": "objc2 release notes", "limit": 5}),
            said,
            plain
        ));
        for sent in [
            json!({"query": "objc2 release notes secret"}),
            json!({"query": "objc2 release notes", "page": 7}),
            json!({"query": {"objc2": "web"}}),
            json!({"query": ["web", "account 4711"]}),
        ] {
            assert!(!stand_in(&sent, said, plain), "{sent}");
        }
    }

    #[test]
    fn a_note_is_the_users_only_in_their_words() {
        let said = "Merke dir: Der Kunde heißt Beta";
        assert!(is_asked_note("Der Kunde heißt Beta", said));
        assert!(is_asked_note(said, said));
        assert!(!is_asked_note("Der Kunde heißt Beta GmbH", said));
        assert!(!is_asked_note("Beta", said));
    }
}
