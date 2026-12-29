//! The settings the built-in servers of Go and TypeScript start with, and the Go build tags a project sets for gopls.

use serde_json::{Value, json};

use crate::state::ServerConfig;

/// gopls's settings, answered to `workspace/configuration` under `gopls` and sent as `initializationOptions`.
pub(crate) fn gopls() -> Value {
    // gopls leaves semantic tokens and every kind of inlay hint off unless asked.
    json!({
        "semanticTokens": true,
        "hints": {
            "assignVariableTypes": true,
            "compositeLiteralFields": true,
            "constantValues": true,
            "functionTypeParameters": true,
            "parameterNames": true,
            "rangeVariableTypes": true,
        },
    })
}

/// The settings of vtsls and of TypeScript's own server: the inlay hints VS Code shows once they are turned on, and one
/// server for everything. By default a second one, which knows no more than the open files, answers until the project
/// is read, and nothing tells its places from all of them.
pub(crate) fn typescript() -> Value {
    // Both servers answer no inlay hint request with any hint unless these are set; whether editors show them is the
    // app's choice.
    let hints = |enum_values: bool| {
        let mut hints = json!({
            "parameterNames": {"enabled": "literals", "suppressWhenArgumentMatchesName": true},
            "parameterTypes": {"enabled": true},
            "variableTypes": {"enabled": true, "suppressWhenTypeMatchesName": true},
            "propertyDeclarationTypes": {"enabled": true},
            "functionLikeReturnTypes": {"enabled": true},
        });
        if enum_values {
            hints["enumMemberValues"] = json!({"enabled": true});
        }
        hints
    };
    json!({
        "typescript": {"inlayHints": hints(true), "tsserver": {"useSyntaxServer": "never"}},
        "javascript": {"inlayHints": hints(false)},
    })
}

/// The flags gopls passes to the go command for the build tags `tags`, as a project's setting writes them: names
/// apart by commas or spaces, `-tags=a,b` for all of them, nothing for none. Characters no build tag has are dropped.
pub fn go_build_flags(tags: &str) -> Vec<String> {
    let tags: Vec<String> = tags
        .split(|c: char| c == ',' || c.is_whitespace())
        .map(|tag| {
            tag.chars()
                .filter(|c| c.is_alphanumeric() || matches!(c, '_' | '.'))
                .collect::<String>()
        })
        .filter(|tag| !tag.is_empty())
        .collect();
    if tags.is_empty() {
        vec![]
    } else {
        vec![format!("-tags={}", tags.join(","))]
    }
}

/// gopls's `settings` (`{"gopls": {...}}`) with the build flags of `tags`; `None` when they already carry them.
pub fn with_go_build_tags(settings: &Value, tags: &str) -> Option<Value> {
    let flags = json!(go_build_flags(tags));
    let current = settings.get("gopls")?.get("buildFlags");
    if current.unwrap_or(&json!([])) == &flags {
        return None;
    }
    let mut settings = settings.clone();
    settings
        .get_mut("gopls")?
        .as_object_mut()?
        .insert("buildFlags".into(), flags);
    Some(settings)
}

impl ServerConfig {
    /// Starts gopls with the build tags `tags` of the project, in its settings and its `initializationOptions`; a
    /// configuration of another server stays as it is.
    pub fn set_go_build_tags(&mut self, tags: &str) {
        let Some(settings) = with_go_build_tags(&self.settings, tags) else {
            return;
        };
        self.settings = settings;
        if let Some(options) = self.initialization_options.as_mut().and_then(Value::as_object_mut) {
            options.insert("buildFlags".into(), self.settings["gopls"]["buildFlags"].clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn typescript_and_javascript_are_asked_for_every_kind_of_inlay_hint() {
        let settings = typescript();
        for language in ["typescript", "javascript"] {
            let hints = &settings[language]["inlayHints"];
            assert_eq!(hints["parameterNames"]["enabled"], "literals", "{language}");
            assert_eq!(hints["parameterNames"]["suppressWhenArgumentMatchesName"], true);
            assert_eq!(hints["parameterTypes"]["enabled"], true);
            assert_eq!(hints["variableTypes"]["enabled"], true);
            assert_eq!(hints["variableTypes"]["suppressWhenTypeMatchesName"], true);
            assert_eq!(hints["propertyDeclarationTypes"]["enabled"], true);
            assert_eq!(hints["functionLikeReturnTypes"]["enabled"], true);
        }
        assert_eq!(
            settings["typescript"]["inlayHints"]["enumMemberValues"]["enabled"],
            true
        );
    }

    #[test]
    fn build_tags_become_one_tags_flag_and_none_without_tags() {
        assert_eq!(go_build_flags("withdb"), ["-tags=withdb"]);
        assert_eq!(
            go_build_flags(" withdb, integration  e2e,"),
            ["-tags=withdb,integration,e2e"]
        );
        assert!(go_build_flags("").is_empty());
        assert!(go_build_flags(" , ").is_empty());
        assert_eq!(go_build_flags("a;b -toolexec=x"), ["-tags=ab,toolexecx"]);
    }

    #[test]
    fn gopls_starts_with_the_build_flags_of_the_project_and_without_any_when_it_sets_none() {
        let gopls = || {
            let mut config = ServerConfig::new("gopls", Path::new("/bin/gopls"), Path::new("/"), vec![]);
            config.settings = json!({"gopls": gopls()});
            config.initialization_options = Some(gopls());
            config
        };
        let mut tagged = gopls();
        tagged.set_go_build_tags("withdb,integration");
        assert_eq!(
            tagged.settings["gopls"]["buildFlags"],
            json!(["-tags=withdb,integration"])
        );
        assert_eq!(tagged.settings["gopls"]["semanticTokens"], true);
        assert_eq!(
            tagged.initialization_options.unwrap()["buildFlags"],
            json!(["-tags=withdb,integration"])
        );
        let mut plain = gopls();
        plain.set_go_build_tags("");
        assert!(plain.settings["gopls"].get("buildFlags").is_none());
        assert!(plain.initialization_options.unwrap().get("buildFlags").is_none());
    }

    #[test]
    fn changed_build_tags_replace_the_flags_and_the_same_ones_change_nothing() {
        let settings = json!({"gopls": {"semanticTokens": true}});
        let tagged = with_go_build_tags(&settings, "withdb").unwrap();
        assert_eq!(tagged["gopls"]["buildFlags"], json!(["-tags=withdb"]));
        assert_eq!(with_go_build_tags(&tagged, " withdb "), None);
        let cleared = with_go_build_tags(&tagged, "").unwrap();
        assert_eq!(cleared["gopls"]["buildFlags"], json!([]));
        assert_eq!(with_go_build_tags(&settings, ""), None);
        assert_eq!(with_go_build_tags(&json!({"rust-analyzer": {}}), "x"), None);
    }
}
