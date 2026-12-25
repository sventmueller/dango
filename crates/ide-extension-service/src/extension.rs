//! One extension, on a thread of its own: its code is started once and asked one thing after the other. What it
//! computes is limited in time and memory; what it wants beyond computing goes to the app.

use std::sync::Arc;
use std::sync::mpsc::Receiver;

use ide_extension_wire::{ApiVersion, Done, Failure, Operation, Worktree, limits};
use wasmtime::component::{Component, Linker, ResourceTable};
use wasmtime::{Store, StoreLimitsBuilder, UpdateDeadline};
use wasmtime_wasi::WasiCtx;

use crate::contain::contained;
use crate::engine::Engines;
use crate::guest::{Guest, guest};
use crate::host::State;
use crate::line::{Asker, Line};
use crate::resources::Folder;
use crate::version::built_for;

/// The most things of the app one extension holds at a time, such as open files.
const HANDLES: usize = 4096;

/// How much an extension may hand over in one call.
const HANDED_OVER: usize = 32 * 1024 * 1024;

/// One thing to ask the extension.
pub(crate) struct Job {
    pub(crate) id: u64,
    pub(crate) worktree: Worktree,
    pub(crate) operation: Operation,
}

/// What an extension starts from.
pub(crate) struct Start {
    pub(crate) id: u64,
    pub(crate) code: Vec<u8>,
    pub(crate) declared: Option<ApiVersion>,
    pub(crate) work: String,
}

struct Extension {
    store: Store<State>,
    guest: Box<dyn Guest>,
    version: ApiVersion,
}

/// Compiles `code`, which the engine keeps.
pub(crate) fn prepare(engines: &Engines, code: &[u8]) -> Result<Done, Failure> {
    let version = known(code, None)?;
    Component::new(&engines.extensions, code).map_err(|error| Failure::Broken(error.to_string()))?;
    Ok(Done::Loaded(version))
}

fn known(code: &[u8], declared: Option<ApiVersion>) -> Result<ApiVersion, Failure> {
    let version = built_for(code)
        .or(declared)
        .ok_or_else(|| Failure::Broken("the code names no version of the interface".into()))?;
    if version.is_known() {
        Ok(version)
    } else {
        Err(Failure::Interface(version))
    }
}

/// Starts the extension and answers the jobs that come, until it stops or nobody can send any more.
pub(crate) fn run(engines: &Engines, line: &Arc<Line>, start: Start, jobs: &Receiver<Job>) {
    let id = start.id;
    let app = Asker::new(line.clone());
    let mut extension = match contained(|| Extension::start(engines, app.clone(), start)) {
        Ok(extension) => {
            line.done(id, Ok((Done::Loaded(extension.version), Vec::new())));
            extension
        }
        Err(failure) => return line.done(id, Err(failure)),
    };
    while let Ok(job) = jobs.recv() {
        app.begin(job.id, limits::GUEST);
        let running = engines.running();
        let outcome = contained(|| extension.answer(&job));
        drop(running);
        // Code that stopped halfway cannot be called again; the app starts it anew.
        let over = matches!(outcome, Err(Failure::Trapped(_) | Failure::TooSlow));
        line.done(job.id, outcome.map(|done| (done, Vec::new())));
        if over {
            return;
        }
    }
}

impl Extension {
    fn start(engines: &Engines, app: Asker, start: Start) -> Result<Extension, Failure> {
        let version = known(&start.code, start.declared)?;
        let broken = |error: wasmtime::Error| Failure::Broken(format!("{error:#}"));
        let component = Component::new(&engines.extensions, &start.code).map_err(broken)?;
        drop(start.code);
        let mut store = store(engines, app.clone(), start.work);
        let mut linker = Linker::new(&engines.extensions);
        add_wasi(&mut linker).map_err(broken)?;
        app.begin(start.id, limits::GUEST);
        let running = engines.running();
        let guest = guest(version, &mut linker, &mut store, &component).map_err(broken)?;
        let started = guest.start(&mut store);
        drop(running);
        started.map_err(|error| stopped(&app, &error))?;
        Ok(Extension { store, guest, version })
    }

    fn answer(&mut self, job: &Job) -> Result<Done, Failure> {
        let folder = Folder {
            id: job.worktree.id,
            root: job.worktree.root.clone(),
        };
        let state = self.store.data_mut();
        let app = state.app.clone();
        let folder = state
            .table
            .push(folder)
            .map_err(|error| Failure::Trapped(error.to_string()))?;
        let held = wasmtime::component::Resource::new_own(folder.rep());
        let outcome = self.guest.run(&mut self.store, &job.operation, folder);
        // Already gone where the guest took it over.
        let _gone = self.store.data_mut().table.delete::<Folder>(held);
        outcome
            .map_err(|error| stopped(&app, &error))?
            .map_err(Failure::Refused)
    }
}

/// The store of one extension, with the limits on its memory and its time.
fn store(engines: &Engines, app: Asker, work: String) -> Store<State> {
    let mut table = ResourceTable::new();
    table.set_max_capacity(HANDLES);
    let state = State {
        wasi: context(&work),
        table,
        limits: StoreLimitsBuilder::new()
            .memory_size(limits::GUEST_MEMORY)
            .table_elements(100_000)
            .instances(64)
            .tables(64)
            .memories(16)
            .build(),
        app,
        work,
    };
    let mut store = Store::new(&engines.extensions, state);
    store.limiter(|state| &mut state.limits);
    store.set_hostcall_fuel(HANDED_OVER);
    store.set_epoch_deadline(1);
    store.epoch_deadline_callback(|store| {
        Ok(if store.data().app.is_late() {
            UpdateDeadline::Interrupt
        } else {
            UpdateDeadline::Continue(1)
        })
    });
    store
}

/// Why the guest stopped: its time was over, or the reason it gives.
fn stopped(app: &Asker, error: &wasmtime::Error) -> Failure {
    if app.is_late() {
        Failure::TooSlow
    } else {
        Failure::Trapped(error.root_cause().to_string())
    }
}

/// The world of a guest beside its files: where it is, a clock and chance, no network, no arguments and no output.
fn context(work: &str) -> WasiCtx {
    let mut context = WasiCtx::builder();
    context.env("PWD", work).allow_tcp(false).allow_udp(false);
    context.build()
}

/// WASI as `wasmtime_wasi` has it, but for the files, which are the app's.
fn add_wasi(linker: &mut Linker<State>) -> wasmtime::Result<()> {
    use wasmtime_wasi::cli::{WasiCli, WasiCliView as _};
    use wasmtime_wasi::clocks::{WasiClocks, WasiClocksView as _};
    use wasmtime_wasi::p2::bindings::{cli, clocks, random, sockets, sync};
    use wasmtime_wasi::random::WasiRandom;
    use wasmtime_wasi::sockets::{WasiSockets, WasiSocketsView as _};
    struct Table;
    impl wasmtime::component::HasData for Table {
        type Data<'a> = &'a mut ResourceTable;
    }
    fn table(state: &mut State) -> &mut ResourceTable {
        &mut state.table
    }
    let l = linker;
    sync::io::error::add_to_linker::<_, Table>(l, table)?;
    sync::io::poll::add_to_linker::<_, Table>(l, table)?;
    sync::io::streams::add_to_linker::<_, Table>(l, table)?;
    clocks::wall_clock::add_to_linker::<_, WasiClocks>(l, State::clocks)?;
    clocks::monotonic_clock::add_to_linker::<_, WasiClocks>(l, State::clocks)?;
    random::random::add_to_linker::<_, WasiRandom>(l, |state| state.wasi.random())?;
    random::insecure::add_to_linker::<_, WasiRandom>(l, |state| state.wasi.random())?;
    random::insecure_seed::add_to_linker::<_, WasiRandom>(l, |state| state.wasi.random())?;
    cli::exit::add_to_linker::<_, WasiCli>(l, State::cli)?;
    cli::environment::add_to_linker::<_, WasiCli>(l, State::cli)?;
    cli::stdin::add_to_linker::<_, WasiCli>(l, State::cli)?;
    cli::stdout::add_to_linker::<_, WasiCli>(l, State::cli)?;
    cli::stderr::add_to_linker::<_, WasiCli>(l, State::cli)?;
    cli::terminal_input::add_to_linker::<_, WasiCli>(l, State::cli)?;
    cli::terminal_output::add_to_linker::<_, WasiCli>(l, State::cli)?;
    cli::terminal_stdin::add_to_linker::<_, WasiCli>(l, State::cli)?;
    cli::terminal_stdout::add_to_linker::<_, WasiCli>(l, State::cli)?;
    cli::terminal_stderr::add_to_linker::<_, WasiCli>(l, State::cli)?;
    sync::sockets::tcp::add_to_linker::<_, WasiSockets>(l, State::sockets)?;
    sync::sockets::udp::add_to_linker::<_, WasiSockets>(l, State::sockets)?;
    sockets::tcp_create_socket::add_to_linker::<_, WasiSockets>(l, State::sockets)?;
    sockets::udp_create_socket::add_to_linker::<_, WasiSockets>(l, State::sockets)?;
    sockets::instance_network::add_to_linker::<_, WasiSockets>(l, State::sockets)?;
    let options = sockets::network::LinkOptions::default();
    sockets::network::add_to_linker::<_, WasiSockets>(l, &options, State::sockets)?;
    sockets::ip_name_lookup::add_to_linker::<_, WasiSockets>(l, State::sockets)?;
    crate::files::add_to_linker(l)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the function `run` of a component whose module is `body`, with a tenth of a second to compute.
    fn run_guest(body: &str) -> Result<(), Failure> {
        let text = format!(
            r#"(component
                (core module $m {body})
                (core instance $i (instantiate $m))
                (func (export "run") (canon lift (core func $i "run"))))"#
        );
        let engines = Engines::new(None).unwrap();
        let app = Asker::new(Line::new(std::io::sink()));
        let mut store = store(&engines, app.clone(), "/work".into());
        let component = Component::new(&engines.extensions, text).unwrap();
        let guest = Linker::new(&engines.extensions).instantiate(&mut store, &component);
        let run = guest.unwrap().get_typed_func::<(), ()>(&mut store, "run").unwrap();
        app.begin(1, std::time::Duration::from_millis(100));
        let _running = engines.running();
        run.call(&mut store, ()).map_err(|error| stopped(&app, &error))
    }

    #[test]
    fn an_endless_loop_is_stopped() {
        let outcome = run_guest(r#"(func (export "run") (loop $again (br $again)))"#);
        assert_eq!(outcome, Err(Failure::TooSlow));
        assert_eq!(run_guest(r#"(func (export "run"))"#), Ok(()));
    }

    #[test]
    fn a_guest_gets_no_more_memory_than_it_may_have() {
        // 1025 pages are more than 64 MiB; `memory.grow` says -1 then.
        let grows = |pages: u32| {
            format!(
                r#"(memory 1) (func (export "run")
                    (if (i32.eq (memory.grow (i32.const {pages})) (i32.const -1)) (then unreachable)))"#
            )
        };
        assert_eq!(run_guest(&grows(1000)), Ok(()));
        assert!(matches!(run_guest(&grows(1025)), Err(Failure::Trapped(_))));
    }

    #[test]
    fn code_of_an_unknown_interface_or_none_is_told_apart() {
        let engines = Engines::new(None).unwrap();
        let component = b"\0asm\x0d\0\x01\0";
        assert!(matches!(known(component, None), Err(Failure::Broken(_))));
        let newer = ApiVersion(0, 99, 0);
        assert_eq!(known(component, Some(newer)), Err(Failure::Interface(newer)));
        assert_eq!(known(component, Some(ApiVersion(0, 7, 0))), Ok(ApiVersion(0, 7, 0)));
        assert!(matches!(prepare(&engines, b"nothing"), Err(Failure::Broken(_))));
    }
}
