//! What an extension holds of the app, by handles the runtime checks.

#![expect(
    unreachable_pub,
    reason = "the generated bindings hand the resource types on as public"
)]

/// The folder a call is for, as the guest holds it.
pub struct Folder {
    pub(crate) id: u64,
    pub(crate) root: String,
}

/// A resource of a part of the interface nobody calls here, such as debuggers.
pub struct Unused;

/// A response the guest takes in pieces.
pub struct Chunks(pub(crate) std::vec::IntoIter<u8>);
