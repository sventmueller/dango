use std::sync::OnceLock;

/// Declares the slot a UI crate keeps its app's host in: the static `HOST`, the function that installs the host
/// once and, optionally, the function that returns it, which panics with the given message before the app installed
/// one.
///
/// ```ignore
/// ide_ui_common::host_slot! {
///     /// Makes `host` the app the Git panels belong to; once, before the first workspace opens.
///     pub fn install(Host);
///     pub(crate) fn host() expects "the app installs its host before the first Git panel";
/// }
/// ```
///
/// `cargo xtask rules` reads the invocation as the items it declares (`xtask/src/source/host_slot.rs`), so a change
/// to what it generates goes there too.
#[macro_export]
macro_rules! host_slot {
    (
        $(#[$install_attr:meta])*
        $install_vis:vis fn $install:ident($host:path);
        $(
            $(#[$getter_attr:meta])*
            $getter_vis:vis fn $getter:ident() expects $missing:literal;
        )?
    ) => {
        static HOST: ::std::sync::OnceLock<&'static (dyn $host + Sync)> = ::std::sync::OnceLock::new();

        $(#[$install_attr])*
        $install_vis fn $install(host: &'static (dyn $host + Sync)) {
            let _ = HOST.set(host);
        }

        $(
            $(#[$getter_attr])*
            $getter_vis fn $getter() -> &'static (dyn $host + Sync) {
                $crate::installed_host(&HOST, $missing)
            }
        )?
    };
}

/// The host in `slot`; panics with `missing` while the app has installed none.
#[doc(hidden)]
#[expect(
    clippy::expect_used,
    reason = "the app installs its host at startup, before any view of this crate exists"
)]
pub fn installed_host<T: ?Sized>(slot: &OnceLock<&'static T>, missing: &str) -> &'static T {
    slot.get().expect(missing)
}
