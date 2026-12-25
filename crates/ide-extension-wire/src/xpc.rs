//! The few calls of libxpc that hand a socket from the app to its extension service, which macOS starts on demand from
//! the app bundle in a sandbox of its own (E548), after the pattern of Splat's decoder.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::{Mutex, PoisonError};

use block2::{Block, RcBlock};

type Object = *mut c_void;

unsafe extern "C" {
    fn xpc_connection_create(name: *const c_char, queue: *mut c_void) -> Object;
    fn xpc_connection_set_event_handler(connection: Object, handler: &Block<dyn Fn(Object)>);
    fn xpc_connection_resume(connection: Object);
    fn xpc_connection_cancel(connection: Object);
    fn xpc_connection_get_pid(connection: Object) -> libc::pid_t;
    fn xpc_connection_send_message(connection: Object, message: Object);
    fn xpc_connection_send_message_with_reply(
        connection: Object,
        message: Object,
        queue: *mut c_void,
        handler: &Block<dyn Fn(Object)>,
    );
    fn xpc_connection_send_message_with_reply_sync(connection: Object, message: Object) -> Object;
    fn xpc_dictionary_create(keys: *const *const c_char, values: *const Object, count: usize) -> Object;
    fn xpc_dictionary_create_reply(original: Object) -> Object;
    fn xpc_dictionary_get_remote_connection(dictionary: Object) -> Object;
    fn xpc_dictionary_set_fd(dictionary: Object, key: *const c_char, fd: c_int);
    fn xpc_dictionary_dup_fd(dictionary: Object, key: *const c_char) -> c_int;
    fn xpc_dictionary_set_bool(dictionary: Object, key: *const c_char, value: bool);
    fn xpc_dictionary_get_bool(dictionary: Object, key: *const c_char) -> bool;
    fn xpc_get_type(object: Object) -> *const c_void;
    fn xpc_retain(object: Object) -> Object;
    fn xpc_release(object: Object);
    fn xpc_main(handler: extern "C" fn(Object)) -> !;
    static _xpc_type_dictionary: u8;
}

const STREAM: &CStr = c"stream";
const TAKEN: &CStr = c"taken";
const WORK: &CStr = c"work";
const REST: &CStr = c"rest";
const END: &CStr = c"end";

fn is_dictionary(object: Object) -> bool {
    // SAFETY: Any object or null may be asked for its type, and the type object is a static of libxpc.
    !object.is_null() && unsafe { xpc_get_type(object) == (&raw const _xpc_type_dictionary).cast() }
}

/// A message, released when dropped.
struct Message(Object);

impl Message {
    fn new() -> Message {
        // SAFETY: An empty dictionary: no keys and no values to read.
        Message(unsafe { xpc_dictionary_create(std::ptr::null(), std::ptr::null(), 0) })
    }

    /// A message that says `key`.
    fn saying(key: &CStr) -> Message {
        let message = Message::new();
        // SAFETY: The message is a dictionary, the key ends with a NUL.
        unsafe { xpc_dictionary_set_bool(message.0, key.as_ptr(), true) };
        message
    }

    fn says(&self, key: &CStr) -> bool {
        // SAFETY: A dictionary is read only after its type was checked.
        is_dictionary(self.0) && unsafe { xpc_dictionary_get_bool(self.0, key.as_ptr()) }
    }
}

impl Drop for Message {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: An object this value holds a reference to.
            unsafe { xpc_release(self.0) };
        }
    }
}

/// The app's connection to the service with this identifier in its bundle.
pub struct Connection(Object);

// SAFETY: libxpc objects are reference counted with atomic operations and their calls may come from any thread.
unsafe impl Send for Connection {}
// SAFETY: As above; the connection is only read through `&self`.
unsafe impl Sync for Connection {}

impl Connection {
    pub fn to_service(name: &str) -> Option<Connection> {
        let name = CString::new(name).ok()?;
        // SAFETY: A NUL-terminated name; without a queue libxpc uses a queue of its own for the events.
        let connection = unsafe { xpc_connection_create(name.as_ptr(), std::ptr::null_mut()) };
        if connection.is_null() {
            return None;
        }
        // libxpc would start the service again for the next message to one that ended, so the connection ends with it.
        let cancel = RcBlock::new(move |event: Object| {
            if !is_dictionary(event) {
                // SAFETY: libxpc keeps the connection for as long as it calls its handler; cancelling twice is allowed.
                unsafe { xpc_connection_cancel(connection) };
            }
        });
        // SAFETY: A connection just created, not resumed yet; libxpc copies the handler.
        unsafe {
            xpc_connection_set_event_handler(connection, &cancel);
            xpc_connection_resume(connection);
        }
        Some(Connection(connection))
    }

    /// Hands `stream` to the service, starting it; the number of its process once it has taken the socket.
    pub fn hand_over(&self, stream: OwnedFd) -> Option<u32> {
        let message = Message::new();
        // SAFETY: The message is a dictionary; libxpc duplicates the descriptor, which `stream` closes after.
        unsafe { xpc_dictionary_set_fd(message.0, STREAM.as_ptr(), stream.as_raw_fd()) };
        drop(stream);
        // SAFETY: A resumed connection and a dictionary; the reply comes back retained.
        let reply = Message(unsafe { xpc_connection_send_message_with_reply_sync(self.0, message.0) });
        if !reply.says(TAKEN) {
            return None;
        }
        // SAFETY: The connection has exchanged a message, so it knows the process at its other end.
        u32::try_from(unsafe { xpc_connection_get_pid(self.0) }).ok()
    }

    /// Tells the service that work comes over the socket. macOS runs a service at background priority unless a message
    /// of the app waits for its reply, and knows nothing of the socket; so the service owes this one its reply until
    /// [`rest`](Self::rest).
    pub fn work(&self) {
        let message = Message::saying(WORK);
        let ignore = RcBlock::new(|_: Object| {});
        // SAFETY: A resumed connection and a dictionary; without a queue the reply comes on the connection's own, and
        // libxpc copies the handler.
        unsafe { xpc_connection_send_message_with_reply(self.0, message.0, std::ptr::null_mut(), &ignore) };
    }

    /// Tells the service that the work it was told of is done.
    pub fn rest(&self) {
        self.tell(REST);
    }

    /// Asks the service to end.
    pub fn end(&self) {
        self.tell(END);
    }

    fn tell(&self, key: &CStr) {
        let message = Message::saying(key);
        // SAFETY: The message is a dictionary, the connection resumed.
        unsafe { xpc_connection_send_message(self.0, message.0) };
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // SAFETY: The connection this value created and owns, cancelled once before its last release.
        unsafe {
            xpc_connection_cancel(self.0);
            xpc_release(self.0);
        }
    }
}

/// Runs the service: `take` gets the socket the app hands over, on a thread of its own, after which the process ends.
/// libxpc calls plain functions, so what they need is found through [`Serving`].
pub fn serve(take: fn(OwnedFd)) -> ! {
    *lock(&SERVING.take) = Some(take);
    // SAFETY: `accept` has the signature libxpc calls for each new connection.
    unsafe { xpc_main(accept) }
}

/// What the callbacks of libxpc share.
struct Serving {
    take: Mutex<Option<fn(OwnedFd)>>,
    /// The app's message that work comes, which gets its reply once the work is done.
    owed: Mutex<Option<Owed>>,
}

static SERVING: Serving = Serving {
    take: Mutex::new(None),
    owed: Mutex::new(None),
};

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A panic in what libxpc calls ends here, not in libxpc.
fn guarded(f: impl FnOnce()) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_err() {
        std::process::exit(4);
    }
}

extern "C" fn accept(peer: Object) {
    guarded(|| {
        let handler = RcBlock::new(|message: Object| guarded(|| receive(message)));
        // SAFETY: A new connection libxpc hands over, not resumed yet; libxpc copies the handler.
        unsafe {
            xpc_connection_set_event_handler(peer, &handler);
            xpc_connection_resume(peer);
        }
    });
}

/// A message of the app that gets its reply when this value goes.
struct Owed(Message);

// SAFETY: libxpc objects are reference counted with atomic operations and their calls may come from any thread.
unsafe impl Send for Owed {}

impl Drop for Owed {
    fn drop(&mut self) {
        reply(self.0.0, None);
    }
}

/// Answers `message`, saying `key` if there is one; on a connection that has gone it reaches nobody.
fn reply(message: Object, key: Option<&CStr>) {
    // SAFETY: The message is a dictionary somebody holds a reference to, and the reply is one or null.
    unsafe {
        let reply = xpc_dictionary_create_reply(message);
        if reply.is_null() {
            return;
        }
        if let Some(key) = key {
            xpc_dictionary_set_bool(reply, key.as_ptr(), true);
        }
        xpc_connection_send_message(xpc_dictionary_get_remote_connection(message), reply);
        xpc_release(reply);
    }
}

fn receive(message: Object) {
    if !is_dictionary(message) {
        // A connection has gone; the socket's end ends the process.
        return;
    }
    // SAFETY: A dictionary libxpc hands over for the length of the call; the reference taken is given back on drop.
    let message = Message(unsafe { xpc_retain(message) });
    if message.says(END) {
        std::process::exit(0);
    }
    if message.says(REST) {
        lock(&SERVING.owed).take();
        return;
    }
    if message.says(WORK) {
        *lock(&SERVING.owed) = Some(Owed(message));
        return;
    }
    // SAFETY: A dictionary; a key without a descriptor gives -1.
    let fd = unsafe { xpc_dictionary_dup_fd(message.0, STREAM.as_ptr()) };
    let Some(take) = lock(&SERVING.take).take() else {
        return;
    };
    if fd < 0 {
        return;
    }
    // SAFETY: A descriptor libxpc duplicated for this process alone.
    let stream = unsafe { OwnedFd::from_raw_fd(fd) };
    let run = move || {
        take(stream);
        std::process::exit(0);
    };
    if std::thread::Builder::new().name("connection".into()).spawn(run).is_ok() {
        reply(message.0, Some(TAKEN));
    }
}
