//! The way between the server and the reading program: a service launchd starts the program for when the first message
//! comes (docs/phase-44.md, E640). Each side has libxpc check the other's signature with every message; the program
//! also looks at the process behind it.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use block2::{Block, RcBlock};
use ide_core::LockRepairing;
use ide_mac_sources::Helper;
use ide_mac_sources::wire::{Answer, Refused, Reply, Request};

type Object = *mut c_void;
type Handler<'a> = Block<dyn Fn(Object) + 'a>;

unsafe extern "C" {
    #[cfg(test)]
    fn xpc_connection_create(name: *const c_char, queue: *mut c_void) -> Object;
    fn xpc_connection_create_mach_service(name: *const c_char, queue: *mut c_void, flags: u64) -> Object;
    #[cfg(test)]
    fn xpc_connection_create_from_endpoint(endpoint: Object) -> Object;
    #[cfg(test)]
    fn xpc_endpoint_create(connection: Object) -> Object;
    fn xpc_connection_set_peer_code_signing_requirement(connection: Object, requirement: *const c_char) -> c_int;
    fn xpc_connection_set_event_handler(connection: Object, handler: &Handler<'_>);
    fn xpc_connection_resume(connection: Object);
    fn xpc_connection_cancel(connection: Object);
    fn xpc_connection_get_pid(connection: Object) -> libc::pid_t;
    fn xpc_connection_send_message(connection: Object, message: Object);
    fn xpc_connection_send_message_with_reply(
        connection: Object,
        message: Object,
        queue: *mut c_void,
        handler: &Handler<'_>,
    );
    fn xpc_dictionary_create(keys: *const *const c_char, values: *const Object, count: usize) -> Object;
    fn xpc_dictionary_create_reply(original: Object) -> Object;
    fn xpc_dictionary_get_remote_connection(dictionary: Object) -> Object;
    fn xpc_dictionary_set_data(dictionary: Object, key: *const c_char, bytes: *const c_void, length: usize);
    fn xpc_dictionary_get_data(dictionary: Object, key: *const c_char, length: *mut usize) -> *const c_void;
    fn xpc_get_type(object: Object) -> *const c_void;
    fn xpc_retain(object: Object) -> Object;
    fn xpc_release(object: Object);
    static _xpc_type_dictionary: u8;
    static _xpc_type_connection: u8;
    static _xpc_error_connection_invalid: u8;
}

const LISTENER: u64 = 1;
const SAID: &CStr = c"said";
/// The largest request, which holds the texts of one event.
const LARGEST: usize = 1024 * 1024;

/// A reference to an object of libxpc.
struct Held(Object);

// SAFETY: libxpc objects are reference counted with atomic operations and their calls may come from any thread.
unsafe impl Send for Held {}
// SAFETY: As above; the object is only used through calls libxpc allows from every thread.
unsafe impl Sync for Held {}

impl Held {
    /// Takes over a reference somebody made; none for null.
    fn of(object: Object) -> Option<Held> {
        (!object.is_null()).then_some(Held(object))
    }

    fn is(&self, kind: *const c_void) -> bool {
        // SAFETY: An object this value holds a reference to may be asked for its type.
        unsafe { xpc_get_type(self.0) == kind }
    }

    /// Whether it says that its connection never works again and its message reached nobody.
    fn is_invalid(&self) -> bool {
        self.0.cast_const() == (&raw const _xpc_error_connection_invalid).cast()
    }

    fn is_dictionary(&self) -> bool {
        self.is((&raw const _xpc_type_dictionary).cast())
    }

    /// The bytes a dictionary carries.
    fn said(&self) -> Option<Vec<u8>> {
        let mut length = 0;
        if !self.is_dictionary() {
            return None;
        }
        // SAFETY: The object is a dictionary; the bytes belong to it and are copied while it is held.
        unsafe {
            let bytes = xpc_dictionary_get_data(self.0, SAID.as_ptr(), &raw mut length);
            (!bytes.is_null()).then(|| std::slice::from_raw_parts(bytes.cast::<u8>(), length).to_vec())
        }
    }

    fn say(&self, bytes: &[u8]) {
        // SAFETY: Only called on dictionaries made here; libxpc copies the bytes.
        unsafe { xpc_dictionary_set_data(self.0, SAID.as_ptr(), bytes.as_ptr().cast(), bytes.len()) };
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: The reference this value holds is given back once.
        unsafe { xpc_release(self.0) };
    }
}

/// A reference of one's own to the object a handler is called with.
fn retained(object: Object) -> Option<Held> {
    if object.is_null() {
        return None;
    }
    // SAFETY: libxpc keeps the object for the length of the call, and the reference taken is given back on drop.
    Held::of(unsafe { xpc_retain(object) })
}

/// Has libxpc drop every message over `connection` from a process not signed as `requirement`; false where it cannot.
fn demand(connection: &Held, requirement: &str) -> bool {
    let Ok(requirement) = CString::new(requirement) else {
        return false;
    };
    // SAFETY: A connection not resumed yet and a text that ends with a NUL.
    unsafe { xpc_connection_set_peer_code_signing_requirement(connection.0, requirement.as_ptr()) == 0 }
}

/// How long an answer may take; the user may have to answer macOS first.
const PATIENCE: Duration = Duration::from_mins(2);

/// The reading program, as the server reaches it.
pub struct Program {
    connect: Box<dyn Fn() -> Option<Connection> + Send + Sync>,
    connection: Mutex<Option<Arc<Connection>>>,
}

impl Program {
    /// The program launchd starts for `service`, if it is signed as `requirement`.
    pub fn at(service: &str, requirement: &str) -> Option<Program> {
        let (name, requirement) = (CString::new(service).ok()?, requirement.to_owned());
        Some(Program::over(move || {
            // SAFETY: A name that ends with a NUL; without a queue libxpc uses one of its own.
            let connection = unsafe { xpc_connection_create_mach_service(name.as_ptr(), std::ptr::null_mut(), 0) };
            let connection = Held::of(connection)?;
            demand(&connection, &requirement).then(|| Connection::over(connection))
        }))
    }

    fn over(connect: impl Fn() -> Option<Connection> + Send + Sync + 'static) -> Program {
        Program {
            connect: Box::new(connect),
            connection: Mutex::default(),
        }
    }

    /// The connection in use, made anew in place of `worn`.
    fn connection(&self, worn: Option<&Arc<Connection>>) -> Option<Arc<Connection>> {
        let mut connection = self.connection.lock_repairing("the reading program", |_| {});
        let is_worn = |used: &Arc<Connection>| worn.is_some_and(|worn| Arc::ptr_eq(used, worn));
        if connection.as_ref().is_none_or(is_worn) {
            *connection = (self.connect)().map(Arc::new);
        }
        connection.clone()
    }
}

/// A connection to the program, cancelled when it is dropped.
struct Connection(Held);

impl Connection {
    fn over(connection: Held) -> Connection {
        // An interrupted connection starts the program again with the next message, and an invalid one shows in the
        // reply, so there is nothing to do about either here.
        let ignore = RcBlock::new(|_: Object| {});
        // SAFETY: A connection not resumed yet; libxpc copies the handler.
        unsafe {
            xpc_connection_set_event_handler(connection.0, &ignore);
            xpc_connection_resume(connection.0);
        }
        Connection(connection)
    }

    /// What comes back for `bytes`, an error of libxpc's included; none where nothing comes in time.
    fn ask(&self, bytes: &[u8]) -> Option<Held> {
        // SAFETY: An empty dictionary, so there are no keys and values to read.
        let message = Held::of(unsafe { xpc_dictionary_create(std::ptr::null(), std::ptr::null(), 0) })?;
        message.say(bytes);
        let (answered, answer) = mpsc::channel();
        let take = RcBlock::new(move |reply: Object| {
            guarded(|| {
                // Whoever asked may have given up.
                drop(answered.send(retained(reply)));
            });
        });
        // SAFETY: A resumed connection and a dictionary; libxpc copies the handler and calls it once.
        unsafe { xpc_connection_send_message_with_reply(self.0.0, message.0, std::ptr::null_mut(), &take) };
        answer.recv_timeout(PATIENCE).ok().flatten()
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // SAFETY: A resumed connection, cancelled once.
        unsafe { xpc_connection_cancel(self.0.0) };
    }
}

impl Helper for Program {
    fn ask(&self, request: &Request) -> Result<Answer, Refused> {
        let bytes = serde_json::to_vec(request).map_err(|error| Refused::Failed { why: error.to_string() })?;
        let connection = self.connection(None).ok_or(Refused::Away)?;
        let mut reply = connection.ask(&bytes);
        // One made before the user switched the program on stays invalid, though launchd knows the service by now.
        if reply.as_ref().is_some_and(Held::is_invalid) {
            reply = self.connection(Some(&connection)).ok_or(Refused::Away)?.ask(&bytes);
        }
        let said = reply.and_then(|reply| reply.said()).ok_or(Refused::Away)?;
        match serde_json::from_slice(&said) {
            Ok(Reply::Ok(answer)) => Ok(answer),
            Ok(Reply::Err(refused)) => Err(refused),
            Err(error) => Err(Refused::Failed { why: error.to_string() }),
        }
    }
}

/// Who asks and who answers: `may` looks at the process of whoever sent a message, `helper` answers it.
pub struct Service {
    pub requirement: String,
    pub may: Box<dyn Fn(u32) -> bool + Send + Sync>,
    pub helper: Arc<dyn Helper>,
}

/// The program's end; it answers for as long as this value lives.
pub struct Listening {
    listener: Held,
}

impl Listening {
    /// Answers whoever reaches `name`, which launchd has to know as a service of this program.
    pub fn on(name: &str, service: Service) -> Option<Listening> {
        let name = CString::new(name).ok()?;
        // SAFETY: A name that ends with a NUL; without a queue libxpc uses one of its own.
        let listener = unsafe { xpc_connection_create_mach_service(name.as_ptr(), std::ptr::null_mut(), LISTENER) };
        Some(Listening::over(Held::of(listener)?, service))
    }

    /// A service without a name, which only [`program`](Self::program) reaches.
    #[cfg(test)]
    pub fn unnamed(service: Service) -> Option<Listening> {
        // SAFETY: Without a name libxpc makes a listener of its own.
        let listener = unsafe { xpc_connection_create(std::ptr::null(), std::ptr::null_mut()) };
        Some(Listening::over(Held::of(listener)?, service))
    }

    /// The other end of an unnamed service; `requirement` is what it asks of this one.
    #[cfg(test)]
    fn connect(&self, requirement: Option<&str>) -> Option<Connection> {
        // SAFETY: The listener is a connection, of which an endpoint may be made, and of that a connection.
        let connection = unsafe {
            let endpoint = Held::of(xpc_endpoint_create(self.listener.0))?;
            Held::of(xpc_connection_create_from_endpoint(endpoint.0))?
        };
        let demanded = requirement.is_none_or(|requirement| demand(&connection, requirement));
        demanded.then(|| Connection::over(connection))
    }

    #[cfg(test)]
    pub fn program(self: &Arc<Self>, requirement: Option<&str>) -> Program {
        let (listening, requirement) = (self.clone(), requirement.map(str::to_owned));
        Program::over(move || listening.connect(requirement.as_deref()))
    }

    fn over(listener: Held, service: Service) -> Listening {
        let service = Arc::new(service);
        let accept = RcBlock::new(move |peer: Object| {
            guarded(|| {
                let service = service.clone();
                let Some(peer) = retained(peer).filter(|peer| peer.is((&raw const _xpc_type_connection).cast())) else {
                    return;
                };
                take_on(&peer, service);
            });
        });
        // SAFETY: A listener not resumed yet; libxpc copies the handler.
        unsafe {
            xpc_connection_set_event_handler(listener.0, &accept);
            xpc_connection_resume(listener.0);
        }
        Listening { listener }
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        // SAFETY: A resumed listener, cancelled once.
        unsafe { xpc_connection_cancel(self.listener.0) };
    }
}

fn take_on(peer: &Held, service: Arc<Service>) {
    let trusted = service.requirement.is_empty() && cfg!(test);
    let demanded = trusted || demand(peer, &service.requirement);
    let receive = RcBlock::new(move |message: Object| {
        guarded(|| {
            let service = service.clone();
            if let Some(message) = retained(message).filter(Held::is_dictionary) {
                // A question to the user must not hold up the next message.
                let answer = move || guarded(|| answer(&message, &service));
                if let Err(why) = ide_ui_common::util::spawn("query", answer) {
                    ide_core::diag::report("answering a query", why.0);
                }
            }
        });
    });
    // SAFETY: A new connection libxpc hands over, not resumed yet; libxpc copies the handler. One that cannot be
    // checked is cancelled instead of resumed, for which libxpc wants it resumed first.
    unsafe {
        xpc_connection_set_event_handler(peer.0, &receive);
        if !demanded {
            xpc_connection_cancel(peer.0);
        }
        xpc_connection_resume(peer.0);
    }
}

fn answer(message: &Held, service: &Service) {
    // SAFETY: A dictionary that came over a connection knows it for as long as it is held.
    let peer = unsafe { xpc_connection_get_pid(xpc_dictionary_get_remote_connection(message.0)) };
    let may = u32::try_from(peer).is_ok_and(|peer| (service.may)(peer));
    let reply = if may {
        let request = message.said().filter(|said| said.len() <= LARGEST);
        match request.map(|said| serde_json::from_slice::<Request>(&said)) {
            Some(Ok(request)) => service.helper.ask(&request),
            Some(Err(error)) => Err(Refused::Failed { why: error.to_string() }),
            None => Err(Refused::Unknown),
        }
    } else {
        Err(Refused::Caller)
    };
    let said = serde_json::to_vec(&Reply::from(reply)).unwrap_or_default();
    // SAFETY: The message is a dictionary; one that wants no reply gives null, which is left alone.
    unsafe {
        let Some(reply) = Held::of(xpc_dictionary_create_reply(message.0)) else {
            return;
        };
        reply.say(&said);
        xpc_connection_send_message(xpc_dictionary_get_remote_connection(message.0), reply.0);
    }
}

/// A panic in what libxpc calls ends the process, not in libxpc; launchd starts it anew with the next message.
fn guarded(run: impl FnOnce()) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).is_err() {
        std::process::abort();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    /// Answers every request with nothing done.
    struct Willing;

    impl Helper for Willing {
        fn ask(&self, _: &Request) -> Result<Answer, Refused> {
            Ok(Answer::Done {})
        }
    }

    fn listening(requirement: &str, may: bool) -> Arc<Listening> {
        let service = Service {
            requirement: requirement.into(),
            may: Box::new(move |pid| may && pid == std::process::id()),
            helper: Arc::new(Willing),
        };
        Arc::new(Listening::unnamed(service).unwrap())
    }

    #[test]
    fn a_process_that_may_ask_is_answered_and_another_is_refused() {
        let open = listening("", true);
        assert_eq!(open.program(None).ask(&Request::State {}), Ok(Answer::Done {}));
        let shut = listening("", false);
        assert_eq!(shut.program(None).ask(&Request::State {}), Err(Refused::Caller));
    }

    #[test]
    fn a_program_signed_otherwise_gets_no_answer() {
        let shut = listening(&ide_mac_sources::signed::server(""), true);
        assert_eq!(shut.program(None).ask(&Request::State {}), Err(Refused::Away));
    }

    #[test]
    fn a_reading_program_signed_otherwise_is_not_asked() {
        let open = listening("", true);
        let program = open.program(Some(&ide_mac_sources::signed::sources("")));
        assert_eq!(program.ask(&Request::State {}), Err(Refused::Away));
    }

    #[test]
    fn a_program_switched_on_after_the_first_question_answers_the_next() {
        let open = listening("", true);
        let is_on = Arc::new(AtomicBool::new(false));
        let (listening, on) = (open.clone(), is_on.clone());
        let program = Program::over(move || {
            if on.load(Ordering::Acquire) {
                return listening.connect(None);
            }
            // SAFETY: A name that ends with a NUL and that no service has.
            let unknown =
                unsafe { xpc_connection_create_mach_service(c"app.unknown".as_ptr(), std::ptr::null_mut(), 0) };
            Held::of(unknown).map(Connection::over)
        });
        assert_eq!(program.ask(&Request::State {}), Err(Refused::Away));
        is_on.store(true, Ordering::Release);
        assert_eq!(program.ask(&Request::State {}), Ok(Answer::Done {}));
    }
}
