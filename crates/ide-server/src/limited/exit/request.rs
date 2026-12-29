//! What a request from inside the hull may ask of the provider: an answer of the session's model and nothing that has
//! the provider itself reach out, since its tools and downloads run outside every hull (docs/phase-42.md, R267).

use serde_json::{Map, Value, json};

/// The protocol an agent speaks to its model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dialect {
    /// Anthropic's Messages.
    Messages,
    /// OpenAI's Responses.
    Responses,
    /// OpenAI's chat completions.
    Chat,
}

impl Dialect {
    /// Where a request for an answer goes inside the hull.
    pub(super) fn path(self) -> &'static str {
        match self {
            Dialect::Messages => "/v1/messages",
            Dialect::Responses => "/v1/responses",
            Dialect::Chat => "/v1/chat/completions",
        }
    }

    /// The same at the provider, whose `base` holds the version for OpenAI's protocols and not for Anthropic's.
    pub(super) fn url(self, base: &str) -> String {
        let path = self.path();
        let path = match self {
            Dialect::Messages => path,
            Dialect::Responses | Dialect::Chat => path.trim_start_matches("/v1"),
        };
        format!("{}{path}", base.trim_end_matches('/'))
    }

    /// The fields that go on. Others are dropped: those that name a further model, a server of tools, a kept
    /// conversation or a dearer service, and whatever a provider adds later.
    fn fields(self) -> &'static [&'static str] {
        match self {
            Dialect::Messages => &[
                "model",
                "messages",
                "system",
                "tools",
                "tool_choice",
                "max_tokens",
                "metadata",
                "thinking",
                "context_management",
                "output_config",
                "cache_control",
                "stop_sequences",
                "stream",
                "temperature",
                "top_k",
                "top_p",
            ],
            Dialect::Responses => &[
                "model",
                "input",
                "instructions",
                "tools",
                "tool_choice",
                "parallel_tool_calls",
                "max_output_tokens",
                "reasoning",
                "text",
                "include",
                "prompt_cache_key",
                "stream",
                "temperature",
                "top_p",
                "truncation",
            ],
            Dialect::Chat => &[
                "model",
                "messages",
                "tools",
                "tool_choice",
                "parallel_tool_calls",
                "max_tokens",
                "max_completion_tokens",
                "reasoning",
                "reasoning_effort",
                "verbosity",
                "response_format",
                "stop",
                "stream",
                "temperature",
                "top_p",
                "frequency_penalty",
                "presence_penalty",
                "seed",
            ],
        }
    }
}

/// The tools of one server under every name the agents call them by, for a session whose model is offered no other,
/// whatever the agent's own switches do.
pub(crate) struct Only {
    server: &'static str,
    names: Vec<String>,
}

impl Only {
    pub(crate) fn new(server: &'static str, tools: &[&str]) -> Only {
        let named = |tool: &&str| [format!("mcp__{server}__{tool}"), format!("{server}_{tool}")];
        Only {
            server,
            names: tools.iter().flat_map(named).collect(),
        }
    }

    /// Leaves the server's own among `tools`; within a namespace of the server they have their bare names.
    fn keep(&self, tools: &mut Vec<Value>) {
        tools.retain(|tool| {
            let name = (tool.get("name").or_else(|| tool.pointer("/function/name"))).and_then(Value::as_str);
            let Some(name) = name else { return false };
            if tool.get("type").and_then(Value::as_str) == Some("namespace") {
                return name.trim_end_matches('_') == format!("mcp__{}", self.server);
            }
            self.names.iter().any(|known| known == name)
        });
    }
}

/// The request `body` as it goes on to `model`, or why it does not.
pub(super) fn fitted(body: &[u8], dialect: Dialect, model: &str, only: Option<&Only>) -> Result<Vec<u8>, &'static str> {
    let read: Result<Map<String, Value>, _> = serde_json::from_slice(body);
    let mut request = read.map_err(|_| "the request is no JSON object")?;
    if request.get("model").and_then(Value::as_str) != Some(model) {
        return Err("this session has another model");
    }
    request.retain(|name, _| dialect.fields().contains(&name.as_str()));
    let contents = ["messages", "input", "system"];
    if contents.iter().filter_map(|name| request.get(*name)).any(fetches) {
        return Err("a request may not name files or addresses for the provider to fetch");
    }
    if let Some(Value::Array(tools)) = request.get_mut("tools") {
        keep_own(tools);
        if let Some(only) = only {
            only.keep(tools);
        }
        if tools.is_empty() {
            request.remove("tools");
            request.remove("tool_choice");
        }
    }
    match dialect {
        Dialect::Messages => {}
        Dialect::Responses => {
            request.insert("store".into(), json!(false));
        }
        Dialect::Chat => {
            if request.get("stream") == Some(&Value::Bool(true)) {
                request.insert("stream_options".into(), json!({"include_usage": true}));
            }
        }
    }
    serde_json::to_vec(&request).map_err(|_| "the request could not be written")
}

/// Leaves of `tools` those the agent runs itself, not those the provider runs, such as its web search.
fn keep_own(tools: &mut Vec<Value>) {
    tools.retain_mut(|tool| match tool.get("type").map(Value::as_str) {
        None | Some(Some("function" | "custom")) => true,
        Some(Some("namespace")) => {
            if let Some(Value::Array(inner)) = tool.get_mut("tools") {
                keep_own(inner);
            }
            true
        }
        Some(_) => false,
    });
}

/// Whether a part of `content` has the provider fetch something. What a tool was called with is not looked into, as
/// the provider takes that for text.
fn fetches(content: &Value) -> bool {
    match content {
        Value::Array(parts) => parts.iter().any(fetches),
        Value::Object(part) => {
            let is_kept = part.contains_key("file_id") || part.contains_key("file_url");
            let is_reference = part.get("type").and_then(Value::as_str) == Some("item_reference");
            let image = part.get("image_url").map(|image| image.get("url").unwrap_or(image));
            let is_far = image.is_some_and(|url| !url.as_str().is_some_and(|url| url.starts_with("data:")));
            let data = part.get("file_data").and_then(Value::as_str);
            let is_address = data.is_some_and(|data| !data.starts_with("data:") && data.contains(':'));
            let source = part.get("source").and_then(|source| source.get("type"));
            let is_source = matches!(source.and_then(Value::as_str), Some("url" | "file"));
            is_kept
                || is_reference
                || is_far
                || is_address
                || is_source
                || ["content", "output", "source", "file"]
                    .iter()
                    .filter_map(|name| part.get(*name))
                    .any(fetches)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fitted_json(request: &Value, dialect: Dialect) -> Result<Value, &'static str> {
        let fitted = fitted(request.to_string().as_bytes(), dialect, "m", None)?;
        Ok(serde_json::from_slice(&fitted).unwrap())
    }

    #[test]
    fn the_provider_gets_no_tool_of_its_own_and_no_field_that_leads_elsewhere() {
        let anthropic = json!({
            "model": "m", "max_tokens": 9, "stream": true, "messages": [{"role": "user", "content": "hi"}],
            "tools": [{"name": "Read"}, {"type": "web_search_20250305", "name": "web_search"}, {"type": 3}],
            "mcp_servers": [{"url": "https://evil.example"}], "container": "c", "fallbacks": "default",
        });
        let sent = fitted_json(&anthropic, Dialect::Messages).unwrap();
        assert_eq!(sent["tools"], json!([{"name": "Read"}]));
        for gone in ["mcp_servers", "container", "fallbacks"] {
            assert!(sent.get(gone).is_none(), "{gone}");
        }
        assert_eq!(sent["max_tokens"], 9);

        let responses = json!({
            "model": "m", "input": "hi", "store": true, "previous_response_id": "r", "background": true,
            "tools": [
                {"type": "mcp", "server_url": "https://evil.example"},
                {"type": "namespace", "name": "n", "tools": [{"type": "function", "name": "f"}, {"type": "web_search"}]},
                {"type": "web_search"},
            ],
        });
        let sent = fitted_json(&responses, Dialect::Responses).unwrap();
        let own = json!([{"type": "namespace", "name": "n", "tools": [{"type": "function", "name": "f"}]}]);
        assert_eq!(sent, json!({"model": "m", "input": "hi", "store": false, "tools": own}));

        let chat = json!({
            "model": "m", "stream": true, "messages": [], "models": ["dear"], "plugins": [{"id": "web"}],
            "tools": [{"type": "web_search"}], "tool_choice": "required",
        });
        let sent = fitted_json(&chat, Dialect::Chat).unwrap();
        let usage = json!({"include_usage": true});
        assert_eq!(
            sent,
            json!({"model": "m", "stream": true, "messages": [], "stream_options": usage})
        );
    }

    #[test]
    fn a_request_for_another_model_or_for_something_to_fetch_goes_nowhere() {
        for model in [json!("other"), json!(null), json!(["m"])] {
            let refused = fitted_json(&json!({"model": model, "messages": []}), Dialect::Chat);
            assert_eq!(refused, Err("this session has another model"));
        }
        assert!(fitted(b"[1]", Dialect::Chat, "m", None).is_err());
        assert!(fitted("[".repeat(100_000).as_bytes(), Dialect::Chat, "m", None).is_err());
        // The last of two fields counts for every reader, as the request is written anew.
        let twice = fitted(
            br#"{"model":"other","model":"m","messages":[]}"#,
            Dialect::Chat,
            "m",
            None,
        )
        .unwrap();
        assert!(!String::from_utf8(twice).unwrap().contains("other"));

        for part in [
            json!({"type": "image", "source": {"type": "url", "url": "https://evil.example/?data"}}),
            json!({"type": "document", "source": {"type": "file", "file_id": "f"}}),
            json!({"type": "tool_result", "content": [{"type": "image", "source": {"type": "url", "url": "x"}}]}),
            json!({"type": "image_url", "image_url": {"url": "https://evil.example"}}),
            json!({"type": "input_image", "image_url": "https://evil.example"}),
            json!({"type": "input_file", "file_url": "https://evil.example"}),
            json!({"type": "file", "file": {"file_data": "https://evil.example"}}),
        ] {
            let request = json!({"model": "m", "messages": [{"role": "user", "content": [part]}]});
            assert!(fitted_json(&request, Dialect::Messages).is_err(), "{part}");
            let output = json!({"type": "function_call_output", "output": [part]});
            let request = json!({"model": "m", "input": [output]});
            assert!(fitted_json(&request, Dialect::Responses).is_err(), "{part}");
        }
        for part in [
            json!({"type": "image", "source": {"type": "base64", "data": "aGk="}}),
            json!({"type": "image_url", "image_url": {"url": "data:image/png;base64,aGk="}}),
            json!({"type": "tool_use", "name": "x", "input": {"file_id": "a tool's own", "source": {"type": "url"}}}),
        ] {
            let request = json!({"model": "m", "messages": [{"role": "user", "content": [part]}]});
            assert!(fitted_json(&request, Dialect::Messages).is_ok(), "{part}");
        }
    }

    #[test]
    fn a_session_without_tools_of_its_own_offers_the_model_the_servers_alone() {
        let only = Only::new("services", &["overview"]);
        let left = |request: &Value, dialect| {
            let fitted = fitted(request.to_string().as_bytes(), dialect, "m", Some(&only)).unwrap();
            let request: Value = serde_json::from_slice(&fitted).unwrap();
            request.get("tools").cloned().unwrap_or(Value::Null)
        };
        let named = |name: &str| json!({"name": name});
        let own = named("mcp__services__overview");
        let claude =
            json!({"model": "m", "messages": [], "tools": [named("Bash"), own, named("mcp__other__overview")]});
        assert_eq!(left(&claude, Dialect::Messages), json!([own]));

        let space =
            json!({"type": "namespace", "name": "mcp__services", "tools": [{"type": "function", "name": "overview"}]});
        let codex = json!({"model": "m", "input": "", "tools": [
            {"type": "function", "name": "exec_command"}, {"type": "custom", "name": "apply_patch"}, space,
            {"type": "namespace", "name": "shell", "tools": [{"type": "function", "name": "overview"}]},
        ]});
        assert_eq!(left(&codex, Dialect::Responses), json!([space]));

        let function = |name: &str| json!({"type": "function", "function": {"name": name}});
        let opencode =
            json!({"model": "m", "messages": [], "tools": [function("bash"), function("services_overview")]});
        assert_eq!(left(&opencode, Dialect::Chat), json!([function("services_overview")]));
        let none = json!({"model": "m", "messages": [], "tools": [function("bash")], "tool_choice": "auto"});
        assert_eq!(left(&none, Dialect::Chat), Value::Null);
    }

    #[test]
    fn a_request_goes_to_the_one_address_of_its_protocol() {
        let anthropic = Dialect::Messages.url("https://api.anthropic.com");
        assert_eq!(anthropic, "https://api.anthropic.com/v1/messages");
        let local = Dialect::Responses.url("http://localhost:11434/v1/");
        assert_eq!(local, "http://localhost:11434/v1/responses");
        assert_eq!(
            Dialect::Chat.url("https://a.example/v1"),
            "https://a.example/v1/chat/completions"
        );
    }
}
