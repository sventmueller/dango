//! What the adapter sends on its own: events, which become the session's state and `Event`s, and its requests to run
//! a program in a terminal or to start a child session.

use std::path::PathBuf;
use std::sync::{Arc, Weak};

use serde_json::{Map, Value};

use super::{Event, Inner, Reach, Session, TerminalAnswer, start, stop};
use crate::adapter::Adapter;
use crate::connection::{Handler, Responder};
use crate::convert;
use crate::error::Refusal;
use crate::launch::LaunchConfig;
use crate::types::{Request, State, TerminalRequest, ThreadId};

pub(super) struct Events {
    inner: Weak<Inner>,
}

impl Events {
    pub(super) fn new(inner: &Arc<Inner>) -> Events {
        Events {
            inner: Arc::downgrade(inner),
        }
    }
}

impl Handler for Events {
    fn event(&self, event: &str, body: Value) {
        if let Some(inner) = self.inner.upgrade() {
            on_event(&inner, event, &body);
        }
    }

    fn request(&self, command: &str, arguments: Value, responder: Responder) {
        let Some(inner) = self.inner.upgrade() else {
            return responder.fail(Refusal::Ended);
        };
        match command {
            "runInTerminal" => run_in_terminal(&inner, &arguments, responder),
            "startDebugging" => start_child(&inner, &arguments, responder),
            _ => responder.fail(Refusal::Unsupported),
        }
    }

    fn closed(&self) {
        if let Some(inner) = self.inner.upgrade() {
            stop::connection_closed(&inner);
        }
    }
}

fn thread_of(body: &Value) -> Option<ThreadId> {
    body.get("threadId").and_then(Value::as_i64).map(ThreadId)
}

fn on_event(inner: &Arc<Inner>, event: &str, body: &Value) {
    match event {
        "initialized" => start::configure(inner),
        "capabilities" => {
            let capabilities = {
                let mut shared = inner.lock();
                if let Some(changed) = body.get("capabilities") {
                    shared.capabilities.update(changed);
                }
                shared.capabilities.clone()
            };
            inner.emit(Event::Capabilities(capabilities));
        }
        "stopped" => {
            let stop = convert::stop(body);
            {
                let mut shared = inner.lock();
                if matches!(shared.state, State::Ended(_) | State::Stopping) {
                    return;
                }
                shared.stops += 1;
                shared.state = State::Stopped(stop.clone());
            }
            inner.changed.notify_all();
            inner.emit(Event::Stopped(stop));
        }
        "continued" => continued(inner, body),
        "thread" => match body.get("reason").and_then(Value::as_str) {
            Some("started") => thread_of(body)
                .into_iter()
                .for_each(|t| inner.emit(Event::ThreadStarted(t))),
            Some("exited") => thread_of(body)
                .into_iter()
                .for_each(|t| inner.emit(Event::ThreadExited(t))),
            _ => {}
        },
        "output" => {
            if let Some(output) = convert::output(body) {
                inner.emit(Event::Output(output));
            }
        }
        "breakpoint" => {
            if let Some(breakpoint) = body.get("breakpoint") {
                inner.emit(Event::Breakpoint(convert::breakpoint(breakpoint)));
            }
        }
        "process" => {
            let program = convert::program(body);
            inner.lock().program = Some(program.clone());
            inner.emit(Event::Program(program));
        }
        "exited" => {
            if let Some(code) = body.get("exitCode").and_then(Value::as_i64) {
                inner.lock().exit_code = Some(code);
                inner.emit(Event::Exited(code));
            }
        }
        "terminated" => stop::terminated(inner),
        "invalidated" => inner.emit(Event::Invalidated),
        _ => {}
    }
}

fn continued(inner: &Arc<Inner>, body: &Value) {
    {
        let mut shared = inner.lock();
        if !matches!(shared.state, State::Stopped(_)) {
            return;
        }
        shared.state = State::Running;
    }
    inner.changed.notify_all();
    inner.emit(Event::Continued {
        thread: thread_of(body),
        all_threads: body.get("allThreadsContinued").and_then(Value::as_bool).unwrap_or(true),
    });
}

fn run_in_terminal(inner: &Arc<Inner>, arguments: &Value, responder: Responder) {
    if inner.there.is_some() {
        return responder.fail(Refusal::Unsupported);
    }
    let args: Vec<String> = arguments
        .get("args")
        .and_then(Value::as_array)
        .map(|args| args.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    if args.is_empty() {
        return responder.fail(Refusal::NoProgram);
    }
    let env: Vec<(String, Option<String>)> = arguments
        .get("env")
        .and_then(Value::as_object)
        .map(|env| {
            env.iter()
                .map(|(key, value)| (key.clone(), value.as_str().map(str::to_string)))
                .collect()
        })
        .unwrap_or_default();
    if let Some(refusal) = unsafe_for_a_shell(&args, &env) {
        return responder.fail(refusal);
    }
    let request = TerminalRequest {
        title: arguments.get("title").and_then(Value::as_str).map(str::to_string),
        cwd: PathBuf::from(arguments.get("cwd").and_then(Value::as_str).unwrap_or("/")),
        args,
        env,
        external: arguments.get("kind").and_then(Value::as_str) == Some("external"),
    };
    inner.lock().in_terminal = true;
    inner.emit(Event::RunInTerminal(request, TerminalAnswer { responder }));
}

/// Why `args` and `env` cannot be typed into a shell as one line of quoted words and `export`s, if they cannot.
fn unsafe_for_a_shell(args: &[String], env: &[(String, Option<String>)]) -> Option<Refusal> {
    if let Some((name, _)) = env.iter().find(|(name, _)| !is_variable_name(name)) {
        return Some(Refusal::VariableName(name.clone()));
    }
    let values = env.iter().filter_map(|(_, value)| value.as_deref());
    args.iter()
        .map(String::as_str)
        .chain(values)
        .any(|text| text.chars().any(char::is_control))
        .then_some(Refusal::ControlCharacter)
}

/// Whether `name` matches `[A-Za-z_][A-Za-z0-9_]*`, the names POSIX shells take for `export` and `unset`.
fn is_variable_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c == '_' || c.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// Starts the session the adapter asks for beneath this one, on a connection of its own to the same adapter.
fn start_child(inner: &Arc<Inner>, arguments: &Value, responder: Responder) {
    let reach = inner.lock().reach.clone();
    if matches!(reach, Reach::Single) {
        return responder.fail(Refusal::SingleConnection);
    }
    let request = match arguments.get("request").and_then(Value::as_str) {
        Some("attach") => Request::Attach,
        _ => Request::Launch,
    };
    let configuration: Map<String, Value> = arguments
        .get("configuration")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let name = configuration
        .get("name")
        .and_then(Value::as_str)
        .map_or_else(|| inner.config.name.clone(), str::to_string);
    let config = LaunchConfig {
        name,
        kind: inner.kind,
        // A child's program is the parent's: it belongs to the session the user started (Review C7).
        request: inner.config.request.max_ownership(request),
        arguments: configuration,
        process_pick: false,
    };
    let alive = {
        let supervisor = inner.supervisor.clone();
        let adapter = inner.lock().adapter;
        move || adapter.is_none_or(|id| supervisor.wait(id, std::time::Duration::ZERO).is_none())
    };
    let streams: std::io::Result<super::remote::Streams> = match &reach {
        Reach::Port(port) => {
            start::dial(*port, alive).and_then(|s| Ok((Box::new(s.try_clone()?) as _, Box::new(s) as _)))
        }
        Reach::There(socket) => super::remote::dial(inner, socket),
        Reach::Single => return responder.fail(Refusal::SingleConnection),
    };
    let stream = match streams {
        Ok(streams) => streams,
        Err(error) => return responder.fail(Refusal::Child(error)),
    };
    let mut adapter = Adapter::streams(inner.kind, &inner.label, stream.0, stream.1);
    adapter.there = inner.there.clone();
    let setup = inner.lock().setup.clone();
    match Session::begin(&inner.supervisor, adapter, config, setup, inner.sink.clone()) {
        Ok(child) => {
            child.inner().lock().reach = reach;
            responder.ok(Value::Null);
            inner.lock().children.push(child.clone());
            inner.emit(Event::Child(child));
        }
        Err(error) => responder.fail(Refusal::Child(error)),
    }
}

impl Request {
    /// The ownership a child session gets: whatever the adapter asks, a program of a launched session belongs to it.
    fn max_ownership(self, child: Request) -> Request {
        match self {
            Request::Launch => Request::Launch,
            Request::Attach => child,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refusal(args: &[&str], env: &[(&str, Option<&str>)]) -> Option<String> {
        let args: Vec<String> = args.iter().map(|a| (*a).to_string()).collect();
        let env: Vec<(String, Option<String>)> = env
            .iter()
            .map(|(name, value)| ((*name).to_string(), value.map(str::to_string)))
            .collect();
        unsafe_for_a_shell(&args, &env).map(|r| r.to_string())
    }

    #[test]
    fn only_names_a_shell_can_export_pass() {
        let fine = [
            ("A", Some("1")),
            ("_x9", None),
            ("NODE_OPTIONS", Some("--inspect 'q' $HOME")),
        ];
        assert_eq!(refusal(&["/p/app", "--x"], &fine), None);
        for name in ["", "9A", "A-B", "A B", "A=B", "A;rm -rf ~;B", "$(id)", "Ä"] {
            assert_eq!(
                refusal(&["/p/app"], &[(name, Some("1"))]),
                Some(format!(
                    "runInTerminal with the variable name {name:?}, which no shell sets"
                )),
                "{name:?}"
            );
            assert!(refusal(&["/p/app"], &[(name, None)]).is_some(), "{name:?}");
        }
    }

    #[test]
    fn a_control_character_in_an_argument_or_value_refuses_the_whole_request() {
        let control = "runInTerminal with a control character in an argument or value";
        for text in ["a\nb", "a\rb", "\x03", "\x1b[2J", "\t", "\x7f", "\u{9b}"] {
            assert_eq!(refusal(&["/p/app", text], &[]).as_deref(), Some(control), "{text:?}");
            assert_eq!(
                refusal(&["/p/app"], &[("A", Some(text))]).as_deref(),
                Some(control),
                "{text:?}"
            );
        }
        assert_eq!(refusal(&["/p/app", "ü 😀 'quoted'"], &[("A", Some("é"))]), None);
    }
}
