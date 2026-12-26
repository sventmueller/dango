//! The extensions of installed packages at work (E548, E551): what they get from the app, how their servers start, and
//! why one does not. Everything here but `quit` waits for the disk, the service or the user, so it belongs on a worker.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ide_core::explain::Explain;
use ide_core::settings::Settings;
use ide_core::thread;
use ide_extension_host::{
    Access, App, Decision, Error, Extensions, Failure, Request, Right, ServiceError, SettingsQuery, Setup, Status,
};
use ide_extensions::{ExtensionId, Package};
use ide_lsp::{PackagedServer, ServerConfig};
use ide_process::Supervisor;
use serde_json::Value;
use splat_i18n::{t, tf};

use crate::consent;
use crate::held::packaged::{AtWork, Engine, Extra};
use crate::held::servers::Follower;
use crate::host;
use crate::keys::EXTENSION_SERVERS;
use crate::state::Way;

/// How long an extension waits for the login shell's environment.
const SHELL: Duration = Duration::from_secs(20);

/// The server of the app that packages may tell something, by the name they know it by.
pub(crate) const TYPESCRIPT: &str = "vtsls";

/// The app as extensions reach it.
struct Around(Follower);

impl App for Around {
    fn access(&self, workspace: &Path) -> Access {
        if host::is_copy(workspace) {
            Access::Remote
        } else if host::is_trusted(workspace) {
            Access::Trusted
        } else {
            Access::Untrusted
        }
    }

    fn environment(&self) -> Vec<(String, String)> {
        ide_ui_common::workspace_host::environment(SHELL)
    }

    fn settings(&self, _workspace: &Path, query: &SettingsQuery) -> Value {
        let key = query.key.as_deref().filter(|_| query.category == "lsp");
        key.and_then(|key| Settings::load_user().get(&EXTENSION_SERVERS).remove(key))
            .unwrap_or(Value::Null)
    }

    fn status(&self, extension: &ExtensionId, server: &str, status: &Status) {
        self.0.loading(extension.clone(), server.to_owned(), status.clone());
    }

    fn ask(&self, request: Request) {
        self.0.asked(request);
    }

    fn stop(&self, extension: &ExtensionId) {
        self.0.stopped(extension.clone());
    }
}

/// The extensions, made ready at the first call; `follower` hears what they report.
pub(crate) fn open(engine: &Engine, follower: &Follower) -> Result<Extensions, Error> {
    let mut at_work = engine.at_work();
    match &*at_work {
        AtWork::Yes(extensions) => Ok(extensions.clone()),
        AtWork::Over => Err(Error::Stopped),
        AtWork::NotYet => {
            let own = ide_core::paths::data_dir().join("extensions");
            let extensions = Extensions::new(Setup {
                starter: Box::new(ide_extension_host::XpcStarter {
                    name: format!("{}.extensions", ide_core::identity().bundle_id),
                }),
                app: Arc::new(Around(follower.clone())),
                net: Box::new(ide_net::Http::new("extensions")),
                supervisor: Supervisor::global().clone(),
                rights: ide_core::paths::data_dir().join("extension-rights.json"),
                folder: own,
                tools: ide_core::paths::tools_dir(),
            })?;
            *at_work = AtWork::Yes(extensions.clone());
            Ok(extensions)
        }
    }
}

/// The extensions, if they were used since the app started.
pub(crate) fn opened(engine: &Engine) -> Option<Extensions> {
    match &*engine.at_work() {
        AtWork::Yes(extensions) => Some(extensions.clone()),
        AtWork::NotYet | AtWork::Over => None,
    }
}

/// Runs `work` with the extensions on a thread of its own, if they were used since the app started.
pub(crate) fn tell(engine: &Arc<Engine>, work: impl FnOnce(&Engine, &Extensions) + Send + 'static) {
    let engine = engine.clone();
    thread::detach_or_run("extensions", move || {
        if let Some(extensions) = opened(&engine) {
            work(&engine, &extensions);
        }
    });
}

/// Has the state `way` leads to know the rights `extension` has now.
pub(crate) fn tell_rights(way: &Way, extensions: &Extensions, extension: &ExtensionId) {
    let (extension, rights) = (extension.clone(), extensions.rights(extension));
    way.soon(move |state| {
        let before = state.packaged.rights.borrow_mut().insert(extension, rights.clone());
        if before.as_ref() != Some(&rights) {
            host::extensions_changed();
        }
    });
}

/// Ends all extensions for good.
pub(crate) fn quit(engine: &Engine) {
    let before = std::mem::replace(&mut *engine.at_work(), AtWork::Over);
    if let AtWork::Yes(extensions) = before {
        extensions.shut_down();
    }
}

/// How to start `server` of `package` for the project in `folder`.
pub(crate) fn config(
    extensions: &Extensions,
    package: &Package,
    server: &PackagedServer,
    folder: &Path,
) -> Result<ServerConfig, Error> {
    let name = &server.server;
    let start = extensions.server(package, name, folder)?;
    let mut config = ServerConfig::new(name, &start.program, folder, start.env);
    config.args = start.args;
    config.initialization_options = extensions.initialization_options(package, name, folder)?;
    config.settings = extensions
        .workspace_configuration(package, name, folder)?
        .unwrap_or(Value::Null);
    Ok(config)
}

/// What `server` of `package` wants TypeScript's server to be told for the project in `folder`, such as the plugin with
/// which it understands Vue's files.
pub(crate) fn extra(
    extensions: &Extensions,
    package: &Package,
    server: &PackagedServer,
    folder: &Path,
) -> Result<Option<Extra>, Error> {
    let name = &server.server;
    let extra = Extra {
        options: extensions.additional_initialization_options(package, name, TYPESCRIPT, folder)?,
        settings: extensions.additional_workspace_configuration(package, name, TYPESCRIPT, folder)?,
    };
    Ok((extra.options.is_some() || extra.settings.is_some()).then_some(extra))
}

/// Why a server of `extension` does not start, as the status bar says it.
pub(crate) fn why_not(engine: &Engine, extension: &ExtensionId, error: &Error) -> String {
    let may_be_refused = matches!(error, Error::Program { .. } | Error::Extension(Failure::Refused(_)));
    if may_be_refused {
        if engine.unanswered().contains(extension) {
            return t("Die Erweiterung braucht erst deine Erlaubnis").to_owned();
        }
        let rights = opened(engine).map(|extensions| extensions.rights(extension));
        if let Some(refused) = refused(&rights.unwrap_or_default()).first() {
            return consent::decided(refused, Decision::Refused);
        }
    }
    words(error)
}

pub(crate) fn refused(rights: &[(Right, Decision)]) -> Vec<Right> {
    let refused = rights.iter().filter(|(_, decision)| *decision == Decision::Refused);
    refused.map(|(right, _)| right.clone()).collect()
}

/// `error` for the user.
pub(crate) fn words(error: &Error) -> String {
    match error {
        Error::Untrusted => t("Sprachserver aus: Ordner nicht vertraut").to_owned(),
        Error::Remote => t("Erweiterungen laufen nicht in einem entfernten Arbeitsbereich").to_owned(),
        Error::Missing(what) => tf("In der Erweiterung fehlt etwas: {}", &[what]),
        Error::Io(error) => error.explain(),
        Error::Extension(failure) => match failure {
            Failure::Broken(why) => tf("Der Code der Erweiterung lässt sich nicht laden: {}", &[why]),
            Failure::Interface(version) => tf(
                "Die Erweiterung braucht die Schnittstelle {}, die diese App nicht kennt",
                &[&version.to_string()],
            ),
            Failure::Trapped(why) => tf("Die Erweiterung ist abgestürzt: {}", &[why]),
            Failure::Refused(why) => tf("Die Erweiterung meldet: {}", &[why]),
            Failure::TooSlow => t("Die Erweiterung hat zu lange gebraucht").to_owned(),
            Failure::Unknown | Failure::Invalid => t("Die Erweiterung antwortet nicht richtig").to_owned(),
        },
        Error::Program { program, why } => tf("{} startet nicht: {}", &[program, why]),
        Error::Service(error) => match error {
            ServiceError::Start(error) => tf("Der Dienst für Erweiterungen startet nicht: {}", &[&error.explain()]),
            ServiceError::Crashed => t("Der Dienst für Erweiterungen ist abgestürzt").to_owned(),
            ServiceError::TooSlow => t("Die Erweiterung hat zu lange gebraucht").to_owned(),
            ServiceError::TooMuchMemory => t("Die Erweiterung hat zu viel Speicher gebraucht").to_owned(),
            ServiceError::Resting(_) => {
                t("Der Dienst für Erweiterungen ist mehrmals ausgefallen und startet gleich wieder").to_owned()
            }
            ServiceError::Blocked => {
                t("Eine Grammatik ist zweimal gescheitert und wird nicht mehr verwendet").to_owned()
            }
        },
        Error::Stopped => t("Die Erweiterung wurde beendet").to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_reads_as_what_the_user_can_do_about_it() {
        let engine = Engine::default();
        let id = ExtensionId::new("birch").unwrap();
        let refused = Error::Extension(Failure::Refused("the user did not answer".into()));
        assert!(why_not(&engine, &id, &refused).contains("the user did not answer"));
        engine.unanswered().insert(id.clone());
        assert!(!why_not(&engine, &id, &refused).contains("the user did not answer"));
        let crashed = Error::Service(ServiceError::Crashed);
        assert_eq!(why_not(&engine, &id, &crashed), words(&crashed));
    }

    #[test]
    fn an_interface_the_app_does_not_know_is_named() {
        let error = Error::Extension(Failure::Interface(ide_extension_host::ApiVersion(0, 9, 0)));
        assert!(words(&error).contains("0.9.0"));
    }

    #[test]
    fn after_the_app_quits_nothing_starts_again() {
        let engine = Engine::default();
        quit(&engine);
        assert!(matches!(&*engine.at_work(), AtWork::Over));
        assert!(opened(&engine).is_none());
    }

    #[test]
    fn only_refused_rights_are_asked_for_again() {
        let rights = [
            (Right::OwnPrograms, Decision::Allowed),
            (Right::Npm("x".into()), Decision::Refused),
        ];
        assert_eq!(super::refused(&rights), [Right::Npm("x".into())]);
    }
}
