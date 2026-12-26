//! The overlays' backend for OpenCode over its v2 HTTP API (E147): the management calls of `ide_opencode`, read
//! into the neutral model; OpenCode writes its own configuration. What the API does not offer stays greyed with the
//! reason.

use std::path::PathBuf;
use std::sync::Arc;

use ide_core::explain::Explained;
use ide_opencode::{AgentSession, McpConfig, McpStatus};
use ide_thread::Thread;
use splat_i18n::t;

use super::model::{
    Account, Aside, Blocked, Exported, Hooks, InstructionFile, McpCaps, McpDraft, McpServer, McpState, Memory,
    PermissionCaps, PermissionRule, Permissions, PluginCaps, PluginStep, Plugins, Scope, Settings, Skill,
    StatusSection, Transport,
};
use super::opencode_lists as lists;
use super::{Done, Manage, acp};

pub(super) struct OpenCode {
    session: ide_opencode::Session,
    thread: Arc<Thread>,
    cwd: PathBuf,
}

impl OpenCode {
    pub(super) fn new(session: ide_opencode::Session, thread: Arc<Thread>, cwd: PathBuf) -> OpenCode {
        OpenCode { session, thread, cwd }
    }

    fn provider(&self) -> Option<String> {
        self.session
            .capabilities()
            .effective_model()
            .map(|model| model.provider.clone())
    }
}

/// `error` in the user's words; a route this release of OpenCode lacks says so.
pub(super) fn why(error: &ide_opencode::SessionError) -> Explained {
    if error.is_unsupported()
        && !matches!(
            error,
            ide_opencode::SessionError::Own(ide_opencode::OpenCodeError::Unsupported { .. })
        )
    {
        Explained(t("Diese OpenCode-Version kann das nicht.").to_string())
    } else {
        Explained::of(error)
    }
}

pub(super) fn answer<T: Send + 'static, U: Send + 'static>(
    reply: ide_opencode::Reply<T>,
    done: Done<U>,
    map: impl FnOnce(T) -> U + Send + 'static,
) {
    reply.then(move |result| done(result.map(map).map_err(|e| why(&e))));
}

/// Why plugins cannot be installed, switched or removed here.
fn plugins_in_config() -> &'static str {
    t("OpenCode verwaltet seine Plugins in opencode.json.")
}

/// Why `/hooks` has nothing to show.
fn no_hooks() -> &'static str {
    t("OpenCode hat keine Hooks; seine Plugins übernehmen diese Aufgabe.")
}

impl Manage for OpenCode {
    fn live(&self) -> bool {
        self.session.is_ready() && !self.session.is_ended()
    }

    fn status(&self, done: Done<Vec<StatusSection>>) {
        let caps = self.session.capabilities();
        let cwd = self.cwd.clone();
        answer(self.session.credentials(), done, move |credentials| {
            status(&caps, &cwd, &credentials)
        });
    }

    fn export(&self, done: Done<Exported>) {
        done(Ok(Exported {
            text: acp::export(&self.thread),
            file_name: super::export_name(&self.thread),
        }));
    }

    fn mcp_caps(&self) -> McpCaps {
        McpCaps {
            live: None,
            toggle: None,
            reconnect: None,
            sign_in: Some(t(
                "OpenCode meldet sich bei einem Server mit „opencode mcp auth“ im Terminal an.",
            )),
            add: None,
            remove: None,
            restart: Some(t("Änderungen gelten sofort.")),
            transports: vec![Transport::Stdio, Transport::Http],
            scopes: vec![Scope::User],
        }
    }

    fn mcp_servers(&self, done: Done<Vec<McpServer>>) {
        answer(self.session.mcp_servers(), done, |servers| {
            servers
                .into_iter()
                .map(|server| {
                    let (state, detail) = match server.status {
                        McpStatus::Connected => (McpState::Connected, None),
                        McpStatus::Pending => (McpState::Pending, None),
                        McpStatus::Disabled => (McpState::Disabled, None),
                        McpStatus::NeedsAuth(why) => (McpState::NeedsSignIn, Some(why).filter(|w| !w.is_empty())),
                        McpStatus::Failed(why) => (McpState::Failed, Some(why).filter(|w| !w.is_empty())),
                    };
                    McpServer {
                        name: server.name,
                        state,
                        detail,
                        transport: None,
                        scope: Some(Scope::User),
                        tools: None,
                        remote: false,
                    }
                })
                .collect()
        });
    }

    fn mcp_toggle(&self, name: &str, enabled: bool, done: Done<()>) {
        let reply = if enabled {
            self.session.connect_mcp(name)
        } else {
            self.session.disconnect_mcp(name)
        };
        answer(reply, done, |()| ());
    }

    fn mcp_reconnect(&self, name: &str, done: Done<()>) {
        answer(self.session.connect_mcp(name), done, |()| ());
    }

    fn mcp_add(&self, draft: McpDraft, done: Done<()>) {
        let config = match draft.transport {
            Transport::Stdio => McpConfig::Local {
                command: draft.command,
                environment: draft.env,
                cwd: None,
                disabled: false,
            },
            Transport::Http | Transport::Sse => McpConfig::Remote {
                url: draft.url,
                headers: draft.headers,
                disabled: false,
            },
        };
        answer(self.session.add_mcp(&draft.name, &config), done, |()| ());
    }

    fn mcp_remove(&self, name: &str, _scope: Scope, done: Done<()>) {
        answer(self.session.remove_mcp(name), done, |()| ());
    }

    fn memory(&self, done: Done<Memory>) {
        let path = self.cwd.join("AGENTS.md");
        done(Ok(Memory {
            files: vec![InstructionFile {
                label: t("Anweisungen des Projekts").to_string(),
                place: "AGENTS.md".to_string(),
                exists: path.exists(),
                path,
            }],
            folders: Vec::new(),
            automatic: None,
        }));
    }

    fn settings(&self, done: Done<Settings>) {
        let caps = self.session.capabilities();
        done(Ok(Settings {
            settings: acp::settings("opencode", &caps.settings()),
            styles: None,
            styles_blocked: Some(t("Dieser Agent hat keine Ausgabestile.")),
            files: vec![(t("Projekt").to_string(), self.cwd.join("opencode.json"))],
        }));
    }

    fn set_setting(&self, key: &str, value: &str, done: Done<()>) {
        let result = if key == "mode" {
            self.session.set_mode(value)
        } else {
            self.session.set_option(key, value)
        };
        done(result.map_err(|e| why(&e)));
    }

    fn aside(&self, question: &str, _before: &[Aside], done: Done<Aside>) {
        // OpenCode answers from the session's own context, so earlier asides need not be repeated.
        let asked = question.to_string();
        answer(self.session.generate(question), done, move |text| Aside {
            question: asked,
            answer: text,
            note: None,
        });
    }

    fn skills(&self, done: Done<Vec<Skill>>) {
        answer(self.session.skills(), done, |skills| {
            skills.into_iter().map(lists::skill).collect()
        });
    }

    fn skills_blocked(&self) -> Blocked {
        Some(t("OpenCode schaltet Skills nur in seiner Konfiguration."))
    }

    fn plugins(&self, done: Done<Plugins>) {
        // Without network the check fails, and the plain list still shows.
        let session = self.session.clone();
        self.session.check_plugins(None).then(move |checked| match checked {
            Ok(listed) => done(Ok(lists::plugins(&listed))),
            Err(error) => {
                ide_core::diag::report("checking OpenCode's plugins for updates", error);
                answer(session.plugins(), done, |listed| lists::plugins(&listed));
            }
        });
    }

    fn plugin_caps(&self) -> PluginCaps {
        let why = Some(plugins_in_config());
        PluginCaps {
            scopes: Vec::new(),
            install: why,
            toggle: why,
            update: None,
            remove: why,
            markets: why,
        }
    }

    fn plugin_install(&self, id: &str, _scope: Scope, update: bool, _accept: Option<String>, done: Done<PluginStep>) {
        if !update {
            return done(Err(Explained(plugins_in_config().to_string())));
        }
        let session = self.session.clone();
        let target = id.to_string();
        self.session.plugins().then(move |listed| match listed {
            Err(error) => done(Err(why(&error))),
            Ok(listed) if !listed.iter().any(|p| p.target() == Some(target.as_str())) => done(Err(Explained(
                t("Nur Plugins aus einem Paket lassen sich aktualisieren.").to_string(),
            ))),
            Ok(_) => answer(session.update_plugins(&[target]), done, |()| PluginStep::Done),
        });
    }

    fn permission_caps(&self) -> PermissionCaps {
        PermissionCaps {
            add: Some(t(
                "OpenCode speichert eine Freigabe, wenn du eine Anfrage immer erlaubst.",
            )),
            remove: None,
            scopes: Vec::new(),
        }
    }

    fn permissions(&self, done: Done<Permissions>) {
        answer(self.session.saved_permissions(), done, |saved| Permissions {
            rules: saved.into_iter().map(lists::rule).collect(),
            folders: Vec::new(),
        });
    }

    fn rule_remove(&self, rule: &PermissionRule, done: Done<()>) {
        answer(self.session.remove_permission(&rule.source), done, |()| ());
    }

    fn account(&self, done: Done<Account>) {
        let provider = self.provider();
        answer(self.session.credentials(), done, move |credentials| {
            lists::account(&credentials, provider.as_deref())
        });
    }

    fn sign_out(&self, done: Done<()>) {
        let session = self.session.clone();
        let provider = self.provider();
        self.session.credentials().then(move |listed| match listed {
            Err(error) => done(Err(why(&error))),
            Ok(credentials) => match lists::in_use(&credentials, provider.as_deref()) {
                Some(credential) => answer(session.remove_credential(&credential.id), done, |()| ()),
                None => done(Err(Explained(
                    t("Welcher Anbieter abgemeldet werden soll, ist unklar. Melde dich mit „opencode auth logout“ im Terminal ab.")
                        .to_string(),
                ))),
            },
        });
    }

    fn hooks_blocked(&self) -> Blocked {
        Some(no_hooks())
    }

    fn hooks(&self, done: Done<Hooks>) {
        done(Err(Explained(no_hooks().to_string())));
    }
}

fn status(
    caps: &ide_opencode::Capabilities,
    cwd: &std::path::Path,
    credentials: &[ide_opencode::Credential],
) -> Vec<StatusSection> {
    let mut server = vec![(Some(t("Agent").to_string()), "OpenCode".to_string())];
    if let Some(version) = &caps.server_version {
        server.push((Some(t("Version").to_string()), version.clone()));
    }
    server.push((Some(t("Protokoll").to_string()), "HTTP v2".to_string()));
    let mut session = vec![(Some(t("Ordner").to_string()), cwd.display().to_string())];
    if let Some(mode) = caps.mode() {
        session.push((Some(t("Modus").to_string()), mode.to_string()));
    }
    if let Some(model) = caps.effective_model() {
        session.push((
            Some(t("Modell").to_string()),
            format!("{}/{}", model.provider, model.model),
        ));
    }
    let providers: Vec<String> = credentials.iter().filter(|c| c.active).map(lists::shown).collect();
    vec![
        StatusSection {
            title: "OpenCode".to_string(),
            rows: server,
        },
        StatusSection {
            title: t("Sitzung").to_string(),
            rows: session,
        },
        StatusSection {
            title: t("Anbieter").to_string(),
            rows: vec![(
                None,
                if providers.is_empty() {
                    t("Nicht angemeldet").to_string()
                } else {
                    providers.join(", ")
                },
            )],
        },
    ]
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use ide_opencode::{Capabilities, Credential, CredentialKind, ModelRef};

    use super::*;

    fn row(label: &str, value: &str) -> (Option<String>, String) {
        (Some(label.to_string()), value.to_string())
    }

    fn credential(integration: &str, label: &str, active: bool) -> Credential {
        Credential {
            id: format!("cred_{integration}"),
            integration: integration.into(),
            label: label.into(),
            active,
            kind: CredentialKind::Key,
        }
    }

    #[test]
    fn the_status_names_the_session_and_only_the_providers_in_use() {
        let caps = Capabilities {
            server_version: Some("2.2.6".into()),
            agent: Some("build".into()),
            default_model: Some(ModelRef {
                provider: "anthropic".into(),
                model: "claude-opus".into(),
                variant: None,
            }),
            ..Capabilities::default()
        };
        let credentials = [
            credential("anthropic", "Work", true),
            credential("openai", "", true),
            credential("google", "Old", false),
        ];
        let sections = status(&caps, Path::new("/p"), &credentials);
        assert_eq!(sections[0].rows[1], row(t("Version"), "2.2.6"));
        assert_eq!(
            sections[1].rows,
            [
                row(t("Ordner"), "/p"),
                row(t("Modus"), "build"),
                row(t("Modell"), "anthropic/claude-opus")
            ]
        );
        assert_eq!(sections[2].rows, [(None, "anthropic (Work), openai".to_string())]);
    }

    #[test]
    fn a_route_the_release_lacks_says_so_and_other_errors_keep_their_words() {
        let server = |status: u16, tag: Option<&str>| {
            ide_opencode::SessionError::Own(ide_opencode::OpenCodeError::Server(ide_opencode::ServerError {
                status,
                tag: tag.map(str::to_string),
                message: "nope".into(),
            }))
        };
        let lacking = t("Diese OpenCode-Version kann das nicht.");
        assert_eq!(why(&server(404, None)).0, lacking);
        assert_eq!(why(&server(405, None)).0, lacking);
        let missing = server(404, Some("SessionNotFoundError"));
        assert_eq!(why(&missing).0, ide_core::explain::Explain::explain(&missing));
        let old = ide_opencode::SessionError::Own(ide_opencode::OpenCodeError::Unsupported {
            found: None,
            tested: ide_opencode::TESTED,
        });
        assert_eq!(why(&old).0, ide_core::explain::Explain::explain(&old));
    }

    #[test]
    fn a_status_without_a_model_or_providers_says_so() {
        let sections = status(
            &Capabilities::default(),
            Path::new("/p"),
            &[credential("google", "", false)],
        );
        assert_eq!(sections[0].rows.len(), 2, "no version");
        assert_eq!(sections[1].rows, [row(t("Ordner"), "/p")]);
        assert_eq!(sections[2].rows, [(None, t("Nicht angemeldet").to_string())]);
    }
}
