//! What a message, a language and a call may take at most (E548).

use std::time::Duration;

/// The most bytes of a frame's JSON.
pub const HEAD: usize = 2 * 1024 * 1024;

/// The most bytes that travel beside it, such as a grammar or a document's text.
pub const BODY: usize = 64 * 1024 * 1024;

/// The longest text that is coloured.
pub const TEXT: usize = 8 * 1024 * 1024;

/// The most spans one answer brings.
pub const SPANS: usize = 400_000;

/// The most texts in other languages one answer names.
pub const EMBEDDED: usize = 2_000;

/// The longest name of a language, in bytes.
pub const LANGUAGE_NAME: usize = 64;

/// How long one parse, or one search for colours, may take.
pub const PARSE: Duration = Duration::from_secs(2);

/// How long loading a grammar with its query may take, most of it compiling.
pub const LOAD: Duration = Duration::from_secs(30);

/// How long an extension may compute for one call; waiting for the app does not count.
pub const GUEST: Duration = Duration::from_secs(10);

/// How long compiling an extension's code may take.
pub const COMPILE: Duration = Duration::from_secs(60);

/// How much longer than the service itself the app waits before it ends the service.
pub const GRACE: Duration = Duration::from_millis(500);

/// The memory one language may take, its code, its trees and its documents.
pub const LANGUAGE_MEMORY: u64 = 150 * 1024 * 1024;

/// The memory the whole service may take.
pub const SERVICE_MEMORY: u64 = 400 * 1024 * 1024;

/// The linear memory of one extension.
pub const GUEST_MEMORY: usize = 64 * 1024 * 1024;

/// How long the service lives without work.
pub const IDLE: Duration = Duration::from_secs(60);
