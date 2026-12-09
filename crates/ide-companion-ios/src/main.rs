//! The companion app on the iPhone: the workspaces open on the user's Macs, the sessions in each and a session's
//! details. It builds for iOS only; `cargo xtask companion` runs it in the simulator.

#[cfg(target_os = "ios")]
mod app;
#[cfg(target_os = "ios")]
mod detail;
#[cfg(target_os = "ios")]
mod link;
#[cfg(target_os = "ios")]
mod look;
#[cfg(target_os = "ios")]
mod sessions;
#[cfg(target_os = "ios")]
mod workspaces;

fn main() {
    #[cfg(target_os = "ios")]
    app::run();
    #[cfg(not(target_os = "ios"))]
    eprintln!("The companion app runs on iOS; try `cargo xtask companion`.");
}
