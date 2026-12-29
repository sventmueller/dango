//! Getting a session of an order ready to launch (E165, E170, E172): off the main thread, the path's program, the
//! login shell's environment and what is left of it without credentials (E186), the folders the order's build reads beside the repository
//! (E188) and its toolchains, and the id that resumes the session after a restart (A15): a UUID Claude starts under, or the own agent's
//! thread, whose stored conversation it picks up. The launch itself happens on the main thread.

use std::path::PathBuf;

use ide_core::explain::Explain;
use ide_factory::ids::ResumeId;
use ide_factory::routing::{Agent, Readiness};
use ide_factory::services::ServiceRead;
use ide_factory::{InputKind, OrderId, Role};
use sha2::{Digest, Sha256};

use super::delivery::{Delivery, SessionNews};
use super::environment::login;
use super::limited_orders::LimitedOrder;
use super::owed::Owed;
use super::session_account::RunsWith;
use super::session_start::{Program, Ready, Wanted};
use super::{Back, Leitstand, limited_orders, own_agent, siblings, threads};

/// A path's program, and the ids it starts under.
struct Found {
    program: Program,
    resume: Option<ResumeId>,
    session_id: Option<ResumeId>,
}

impl Leitstand {
    /// Looks for the session's program and environment off the main thread, then launches it there.
    pub(super) fn start_session(&self, root: &std::path::Path, wanted: Wanted) {
        let title = self.with_order(root, &wanted.order, |o| {
            let may_read = o.options().may_read().map(|services| services.cloned());
            (o.awaited_start() == Some(wanted.start)).then(|| (o.title().to_string(), may_read))
        });
        let Some((title, may_read)) = title.flatten() else {
            return;
        };
        #[cfg(feature = "selftest")]
        let script = self.probe.script_for(&title, wanted.role);
        let desk = (wanted.role == Role::Builder)
            .then(|| self.folders.desk_folder(root, &wanted.order))
            .flatten();
        let root = root.to_path_buf();
        let services = self.bridge.services();
        let owed = {
            let (root, order, start) = (root.clone(), wanted.order.clone(), wanted.start);
            Owed::new(self.back(), move |why| {
                let failed = InputKind::SessionFailed {
                    order,
                    start,
                    readiness: Readiness::StartFailed(why.explain()),
                };
                Delivery::Input(root, Box::new(failed))
            })
        };
        let back = self.back();
        let started = threads::spawn("order-session", move || {
            let login = login(&*services);
            let mut env = ide_process::order_env::for_orders(&login, &[]);
            let found = find(&*services, &login, &wanted);
            #[cfg(feature = "selftest")]
            let found = match script {
                Some(script) => Found {
                    program: Program::Script(script),
                    ..found
                },
                None => found,
            };
            let mut found = found;
            // Each agent gets only its own account, so none sees another's key.
            let harness = match found.program {
                Program::Claude(_) => Some(ide_session::accounts::Harness::Claude),
                Program::Codex(..) => Some(ide_session::accounts::Harness::Codex),
                _ => None,
            };
            let mut account = None;
            if let Some(harness) = harness {
                match RunsWith::prepare(&*services, harness, &mut env) {
                    Ok(runs) => account = Some(runs),
                    // Without the chosen account the agent would work on whatever account it finds.
                    Err(why) => found.program = Program::Unready(why.to_string()),
                }
            }
            let mut read_roots = siblings::targets(&root);
            read_roots.extend(siblings::links(&root, &wanted.worktree));
            read_roots.extend(toolchains(&ide_core::paths::home()));
            let attached =
                super::store::attachments(&super::store::project(&super::store::base(), &root), &wanted.order);
            read_roots.extend(Some(attached).filter(|dir| dir.is_dir()));
            let desk = desk.filter(|desk| is_prepared(desk));
            let by = (wanted.role, &wanted.entry.agent);
            let limited = limited_orders::turns(&*services, may_read, by, |services| LimitedOrder {
                root: root.clone(),
                order: wanted.order.clone(),
                title: title.clone(),
                services,
                worktree: wanted.worktree.clone(),
                writes: desk.as_deref().map(super::desk::asks).into_iter().collect(),
                reads: read_roots
                    .iter()
                    .cloned()
                    .chain(desk.as_deref().map(super::desk::answers))
                    .collect(),
                env: env.clone(),
                heard: heard(back, root.clone(), wanted.order.clone()),
            });
            if let Some(turns) = limited {
                found.program = turns.map_or_else(|why| Program::Unready(why.0), Program::Limited);
                (found.resume, found.session_id) = (None, None);
            }
            owed.answer(Delivery::Session(SessionNews::Launch(Box::new(Ready {
                order: wanted.order,
                title,
                role: wanted.role,
                start: wanted.start,
                entry: wanted.entry,
                resume: found.resume,
                session_id: found.session_id,
                worktree: wanted.worktree,
                frozen: wanted.frozen,
                read_roots,
                program: found.program,
                root,
                login,
                env,
                account,
                desk,
            }))));
        });
        if let Err(why) = started {
            ide_core::diag::report("starting an order's session", why);
        }
    }
}

/// Whether the folder where a builder asks for checks is ready.
fn is_prepared(desk: &std::path::Path) -> bool {
    super::desk::prepare(desk)
        .inspect_err(|error| ide_core::diag::report("preparing a builder's checks", error))
        .is_ok()
}

/// Tells the order each reading of a service.
fn heard(back: Back, root: PathBuf, order: OrderId) -> Box<dyn Fn(ServiceRead) + Send + Sync> {
    Box::new(move |read| {
        let order = order.clone();
        back.deliver(Delivery::Input(
            root.clone(),
            Box::new(InputKind::ServiceRead { order, read }),
        ));
    })
}

/// The paths below `home` a build reads as a gate does, where toolchains keep their caches and package stores, as far
/// as they exist.
fn toolchains(home: &std::path::Path) -> Vec<PathBuf> {
    use ide_process::sandbox::{TOOL_FILES, TOOL_FOLDERS};
    TOOL_FOLDERS
        .iter()
        .chain(TOOL_FILES)
        .map(|path| home.join(path))
        .filter(|path| path.exists())
        .collect()
}

/// The program of the path `wanted` names on the login shell's PATH, with the ids its session starts under.
fn find(services: &dyn crate::Services, login: &[(String, String)], wanted: &Wanted) -> Found {
    let path = ide_process::tool::var(login, "PATH");
    let program = |found: Option<Program>| Found {
        program: found.unwrap_or(Program::Missing),
        resume: wanted.resume.clone(),
        session_id: None,
    };
    match &wanted.entry.agent {
        Agent::Claude => Found {
            session_id: wanted.resume.is_none().then(|| session_id(&wanted.order)),
            ..program(ide_session::prepare::find_claude(login).map(Program::Claude))
        },
        Agent::Codex => {
            program(
                ide_process::tool::which("codex", path).map(|codex| {
                    match ide_session::prepare::codex_mcp_servers(&codex, login) {
                        Ok(servers) => Program::Codex(codex, servers),
                        Err(why) => Program::Unready(why.to_string()),
                    }
                }),
            )
        }
        Agent::Own => match own_agent::start(services, &wanted.worktree, &wanted.entry, wanted.resume.as_ref()) {
            Ok(start) => Found {
                program: Program::Own(start.config),
                resume: start.resumes.then(|| ResumeId::new(start.thread.as_str())),
                session_id: Some(ResumeId::new(start.thread.as_str())),
            },
            Err(why) => program(Some(Program::Unready(why.0))),
        },
        _ => program(None),
    }
}

/// A new UUID in the version 4 layout for a Claude session of `order`, hashed from a new thread id, which no other
/// thread on this Mac has, so two sessions never share one.
fn session_id(order: &OrderId) -> ResumeId {
    let mut hasher = Sha256::new();
    hasher.update(ide_thread::ThreadId::new().as_str().as_bytes());
    hasher.update(order.0.as_bytes());
    let digest: [u8; 32] = hasher.finalize().into();
    let mut bytes: [u8; 16] = std::array::from_fn(|at| digest[at]);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    ResumeId::new(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_claude_session_id_is_a_fresh_version_four_uuid() {
        let order = OrderId("o-1".into());
        let (a, b) = (session_id(&order), session_id(&order));
        assert_ne!(a, b);
        let a = a.as_str();
        let parts: Vec<&str> = a.split('-').collect();
        assert_eq!(
            parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
            [8, 4, 4, 4, 12],
            "{a}"
        );
        assert!(parts[2].starts_with('4'), "{a}");
        assert!(matches!(parts[3].chars().next(), Some('8' | '9' | 'a' | 'b')), "{a}");
        assert!(a.chars().all(|c| c == '-' || c.is_ascii_hexdigit()));
    }
}
