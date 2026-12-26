//! What writes a text and how the checked request reaches it: the model chosen in the settings from the own agent's
//! providers (E6), else `claude -p` without tools (E21), else none. A provider outside the Mac needs the user's
//! consent once (E101).

use std::path::PathBuf;

use ide_agent::{ApiKey, Cancel, Delta, Endpoint, Http, Message, ModelChoice, Provider, Request, Stop};

use crate::claude;
use crate::purpose::{Answer, CLAUDE, Ended, Failure, Purpose, Surroundings, Words, Writer};
use ide_core::settings::Settings;
use splat_i18n::tf;

/// How the user knows `claude -p`.
const CLAUDE_NAME: &str = "Claude (claude -p)";

/// What writes the text.
#[derive(Clone)]
pub enum Source {
    /// A model of one of the own agent's endpoints.
    Provider {
        endpoint: Endpoint,
        model: String,
        key: Option<ApiKey>,
    },
    /// `claude -p` at this path.
    Claude(PathBuf),
}

impl Purpose {
    /// What writes now, as the settings and this Mac have it; `Err` says why nothing can.
    pub fn source(&self, around: &dyn Surroundings) -> Result<Source, &'static str> {
        Source::resolve(
            Settings::load_user().get(&self.model),
            &(self.words)(),
            |id| around.endpoint(id),
            |endpoint| around.key(endpoint),
            claude_here(around),
        )
    }

    /// Who writes now, or why nobody can; reads no key.
    pub fn writer(&self, around: &dyn Surroundings) -> Result<Writer, &'static str> {
        let words = (self.words)();
        let Some(choice) = Settings::load_user().get(&self.model) else {
            return claude_here(around).map(|_| self.claude_writer()).ok_or(words.no_model);
        };
        let endpoint = chosen(&choice, &words, |id| around.endpoint(id))?;
        Ok(Writer::of(&endpoint, &choice.model))
    }

    /// Who `source` is, as [`Purpose::writer`] names it.
    pub fn writer_of(&self, source: &Source) -> Writer {
        match source {
            Source::Provider { endpoint, model, .. } => Writer::of(endpoint, model),
            Source::Claude(_) => self.claude_writer(),
        }
    }

    fn claude_writer(&self) -> Writer {
        Writer {
            provider: CLAUDE_NAME.to_string(),
            model: self.claude_model.to_string(),
            endpoint: None,
        }
    }

    /// Why nothing goes to `source` any more after the user took its consent back, asked right before the request
    /// goes out; `None` while it may.
    pub fn withdrawn(&self, source: &Source) -> Option<String> {
        let id = source.consent_id()?;
        (!self.consented(&id)).then(|| {
            tf(
                "Nichts gesendet: Die Erlaubnis für {} wurde inzwischen zurückgenommen.",
                &[&source.name()],
            )
        })
    }

    /// Why no model can write now, if none can; reads no key.
    pub fn unavailable(&self, around: &dyn Surroundings) -> Option<&'static str> {
        self.writer(around).err()
    }
}

impl Writer {
    fn of(endpoint: &Endpoint, model: &str) -> Writer {
        Writer {
            provider: endpoint.name.clone(),
            model: model.to_string(),
            endpoint: Some(endpoint.clone()),
        }
    }
}

/// The endpoint `choice` names; `Err` says in `words` that it is gone or that its model is still to be chosen.
fn chosen(
    choice: &ModelChoice,
    words: &Words,
    endpoint: impl Fn(&str) -> Option<Endpoint>,
) -> Result<Endpoint, &'static str> {
    let endpoint = endpoint(&choice.endpoint).ok_or(words.provider_gone)?;
    if choice.model.is_empty() {
        return Err(words.no_model);
    }
    Ok(endpoint)
}

/// `claude` on the login shell's PATH, once that is known.
fn claude_here(around: &dyn Surroundings) -> Option<PathBuf> {
    let environment = around.environment();
    if environment.is_empty() {
        return None;
    }
    around.claude_program(&environment)
}

impl Source {
    /// The model `choice` names, or `claude` at `claude` when it names none; `Err` says in `words` why there is none.
    pub fn resolve(
        choice: Option<ModelChoice>,
        words: &Words,
        endpoint: impl Fn(&str) -> Option<Endpoint>,
        key: impl Fn(&Endpoint) -> Option<ApiKey>,
        claude: Option<PathBuf>,
    ) -> Result<Source, &'static str> {
        let Some(choice) = choice else {
            return claude.map(Source::Claude).ok_or(words.no_model);
        };
        let endpoint = chosen(&choice, words, endpoint)?;
        let key = key(&endpoint);
        if key.is_none() && endpoint.kind.takes_key() && endpoint.is_first_party() {
            return Err(words.key_missing);
        }
        Ok(Source::Provider {
            endpoint,
            model: choice.model,
            key,
        })
    }

    /// The name the consent is kept under; `None` for a model on this Mac, which needs none.
    pub fn consent_id(&self) -> Option<String> {
        match self {
            Source::Provider { endpoint, .. } if on_this_mac(endpoint) => None,
            Source::Provider { endpoint, .. } => Some(endpoint.id.clone()),
            Source::Claude(_) => Some(CLAUDE.to_string()),
        }
    }

    /// The provider's name for the user.
    pub fn name(&self) -> String {
        match self {
            Source::Provider { endpoint, .. } => endpoint.name.clone(),
            Source::Claude(_) => CLAUDE_NAME.to_string(),
        }
    }

    /// Sends `text`, which the check for secrets passed, for `purpose` and hands each piece of the answer to `on` as
    /// it arrives; the whole answer at the end.
    pub fn send(
        &self,
        purpose: &Purpose,
        around: &dyn Surroundings,
        text: &str,
        cancel: &Cancel,
        on: &mut dyn FnMut(&str),
    ) -> Result<Answer, Failure> {
        if cancel.is_cancelled() {
            return Err(Failure::Cancelled);
        }
        match self {
            Source::Provider { endpoint, model, key } => {
                let http = Http::new();
                let closing = http.clone();
                cancel.on_cancel(move || closing.close());
                let provider = Provider::new(endpoint.clone(), key.clone(), http);
                let messages = [Message::user(text)];
                let request = Request {
                    model,
                    system: purpose.system,
                    messages: &messages,
                    tools: &[],
                    max_tokens: Some(purpose.max_tokens),
                    effort: None,
                };
                let mut forward = |delta: Delta| {
                    if let Delta::Text(piece) = delta {
                        on(&piece);
                    }
                };
                let reply = provider.stream(&request, cancel, &mut forward);
                // A closed connection can also read as a failure or as an answer that simply ended.
                if cancel.is_cancelled() {
                    return Err(Failure::Cancelled);
                }
                let reply = reply.map_err(|error| Failure::Failed(around.provider_error(&error)))?;
                Ok(Answer {
                    text: reply.message.text(),
                    ended: ended(&reply.stop)?,
                })
            }
            Source::Claude(program) => claude::run(program, &around.environment(), purpose, text, cancel, on),
        }
    }
}

/// What a provider's `stop` makes of the answer.
fn ended(stop: &Stop) -> Result<Ended, Failure> {
    match stop {
        Stop::Cancelled => Err(Failure::Cancelled),
        Stop::MaxTokens => Ok(Ended::Cut),
        Stop::Refusal(_) => Ok(Ended::Refused),
        Stop::EndTurn | Stop::ToolUse | Stop::Other(_) => Ok(Ended::Done),
    }
}

/// Whether the model of `endpoint` runs on this Mac: Ollama or LM Studio at a loopback address. A server of another
/// kind on this Mac may pass the request on to a service outside it, as proxies do.
fn on_this_mac(endpoint: &Endpoint) -> bool {
    endpoint.kind.is_local() && loopback(&endpoint.base_url)
}

fn loopback(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split('/').next().unwrap_or("");
    let authority = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let host = if let Some(bracketed) = authority.strip_prefix('[') {
        bracketed.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    host.eq_ignore_ascii_case("localhost")
        || host == "::1"
        || host.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| ip.is_loopback())
}

#[cfg(test)]
mod tests {
    use std::io::{ErrorKind, Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    use ide_agent::ProviderKind;

    use super::*;
    use crate::testing::{PURPOSE, WORDS};

    fn choice(endpoint: &str) -> Option<ModelChoice> {
        Some(ModelChoice {
            endpoint: endpoint.into(),
            model: "m".into(),
        })
    }

    #[test]
    fn the_chosen_model_comes_first_then_claude_and_without_both_there_is_none() {
        let anthropic = Endpoint::preset(ProviderKind::Anthropic).unwrap();
        let found = |id: &str| (id == "anthropic").then(|| anthropic.clone());
        let claude = Some(PathBuf::from("/usr/local/bin/claude"));
        let key = |_: &Endpoint| ApiKey::new("sk-test");
        let no_key = |_: &Endpoint| None;
        let why = |found: Result<Source, &'static str>| found.err();
        assert!(matches!(
            Source::resolve(choice("anthropic"), &WORDS, found, key, claude.clone()),
            Ok(Source::Provider { .. })
        ));
        assert_eq!(
            why(Source::resolve(
                choice("anthropic"),
                &WORDS,
                found,
                no_key,
                claude.clone()
            )),
            Some(WORDS.key_missing)
        );
        assert_eq!(
            why(Source::resolve(choice("gone"), &WORDS, found, key, claude.clone())),
            Some(WORDS.provider_gone)
        );
        assert!(matches!(
            Source::resolve(None, &WORDS, found, key, claude),
            Ok(Source::Claude(_))
        ));
        assert_eq!(
            why(Source::resolve(None, &WORDS, found, key, None)),
            Some(WORDS.no_model)
        );
    }

    #[test]
    fn a_provider_without_a_chosen_model_writes_nothing_and_claude_does_not_step_in() {
        let choice = ModelChoice {
            endpoint: "ollama".into(),
            model: String::new(),
        };
        let found = |_: &str| Endpoint::preset(ProviderKind::Ollama);
        let claude = Some(PathBuf::from("/usr/local/bin/claude"));
        let source = Source::resolve(Some(choice), &WORDS, found, |_| None, claude);
        assert_eq!(source.err(), Some(WORDS.no_model));
    }

    #[test]
    fn writers_differ_by_the_place_their_endpoint_leads_to() {
        let at = |url: &str| {
            PURPOSE.writer_of(&Source::Provider {
                endpoint: Endpoint::new("e", ProviderKind::OpenAiCompatible, "E", url),
                model: "m".into(),
                key: ApiKey::new("sk-test"),
            })
        };
        assert_eq!(at("https://one.example/v1"), at("https://one.example/v1/"));
        assert_ne!(at("https://one.example/v1"), at("https://two.example/v1"));
        assert_eq!(
            PURPOSE.writer_of(&Source::Claude(PathBuf::from("claude"))).model,
            PURPOSE.claude_model
        );
    }

    #[test]
    fn a_consent_taken_back_holds_the_request_back() {
        ide_core::paths::set_home(ide_core::testing::scratch("writer-home").keep());
        let source = Source::Claude(PathBuf::from("claude"));
        PURPOSE.consent(CLAUDE).unwrap();
        assert_eq!(PURPOSE.withdrawn(&source), None);
        PURPOSE.revoke_all().unwrap();
        assert!(PURPOSE.withdrawn(&source).is_some_and(|why| why.contains(CLAUDE_NAME)));
        let here = Source::Provider {
            endpoint: Endpoint::preset(ProviderKind::Ollama).unwrap(),
            model: "m".into(),
            key: None,
        };
        assert_eq!(PURPOSE.withdrawn(&here), None, "a model on this Mac needs none");
    }

    struct Nowhere;

    impl Surroundings for Nowhere {
        fn endpoint(&self, _id: &str) -> Option<Endpoint> {
            None
        }

        fn key(&self, _endpoint: &Endpoint) -> Option<ApiKey> {
            None
        }

        fn provider_error(&self, error: &ide_agent::ProviderError) -> String {
            error.message.clone()
        }

        fn environment(&self) -> Vec<(String, String)> {
            Vec::new()
        }

        fn claude_program(&self, _environment: &[(String, String)]) -> Option<PathBuf> {
            None
        }
    }

    /// A model of the server at `listener`.
    fn at(listener: &TcpListener) -> Source {
        let base = format!("http://{}/v1", listener.local_addr().unwrap());
        Source::Provider {
            endpoint: Endpoint::new("stub", ProviderKind::OpenAiCompatible, "Stub", &base),
            model: "m".into(),
            key: None,
        }
    }

    #[test]
    fn stopping_ends_a_request_whose_server_only_shows_that_it_is_there() {
        const HEAD: &[u8] = b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\r\n: here\n\n";
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let source = at(&listener);
        let cancel = Cancel::new();
        let server = std::thread::spawn({
            let cancel = cancel.clone();
            move || {
                let (mut connection, _) = listener.accept().unwrap();
                connection.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
                assert!(connection.read(&mut [0; 1024]).unwrap() > 0);
                connection.write_all(HEAD).unwrap();
                cancel.cancel();
                let hung_up = std::io::copy(&mut connection, &mut std::io::sink());
                hung_up.map_or_else(|error| error.kind() == ErrorKind::ConnectionReset, |_| true)
            }
        });
        let answer = source.send(&PURPOSE, &Nowhere, "text", &cancel, &mut |_| {});
        assert_eq!(answer, Err(Failure::Cancelled));
        assert!(server.join().unwrap(), "the connection stayed open");
    }

    #[test]
    fn a_request_stopped_before_it_starts_reaches_nobody() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let cancel = Cancel::new();
        cancel.cancel();
        let answer = at(&listener).send(&PURPOSE, &Nowhere, "text", &cancel, &mut |_| {});
        assert_eq!(answer, Err(Failure::Cancelled));
        assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    }

    #[test]
    fn only_ollama_and_lm_studio_on_this_mac_go_without_consent() {
        let consent = |kind: ProviderKind, url: &str| {
            Source::Provider {
                endpoint: Endpoint::new("e", kind, "E", url),
                model: "m".into(),
                key: None,
            }
            .consent_id()
        };
        assert_eq!(consent(ProviderKind::Ollama, "http://localhost:11434/v1"), None);
        assert_eq!(consent(ProviderKind::LmStudio, "http://127.0.0.1:1234/v1"), None);
        assert_eq!(consent(ProviderKind::Ollama, "http://[::1]:11434/v1"), None);
        assert_eq!(
            consent(ProviderKind::Ollama, "http://studio.local:11434/v1"),
            Some("e".into())
        );
        assert_eq!(
            consent(ProviderKind::OpenAiCompatible, "http://127.0.0.1:4000/v1"),
            Some("e".into())
        );
        assert_eq!(
            consent(ProviderKind::Anthropic, "https://api.anthropic.com"),
            Some("e".into())
        );
        assert_eq!(
            Source::Claude(PathBuf::from("claude")).consent_id(),
            Some(CLAUDE.into())
        );
    }

    #[test]
    fn an_answer_that_ran_out_of_room_or_was_declined_is_known() {
        assert_eq!(ended(&Stop::EndTurn), Ok(Ended::Done));
        assert_eq!(ended(&Stop::MaxTokens), Ok(Ended::Cut));
        assert_eq!(ended(&Stop::Cancelled), Err(Failure::Cancelled));
        assert_eq!(ended(&Stop::Other("length".into())), Ok(Ended::Done));
    }
}
