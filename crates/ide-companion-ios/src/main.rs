//! The companion app on the iPhone: the workspaces open on the user's Macs, the sessions in each and a session's
//! details. It builds for iOS only; `cargo xtask companion` runs it in the simulator.
//!
//! # Layers
//!
//! A module names only those below it:
//!
//! 1. the models and the helpers without the app, such as `feed`, `clock`, `outbox`, `appearance` and `ui_helpers`
//! 2. `context`: what the running app keeps, which every layer above reaches
//! 3. `direct`, `prompts`, `account_check`, then `link` and `remote`: the ways to the Macs and servers
//! 4. `presence`, `notify`, `voice`, `deliver`, `mac_reach`, `subscriptions`: what runs beside the screens
//! 5. `screen`, `list`, `code`, then one module per screen; `workspaces` opens all others
//! 6. `app`: the delegates, which wire the layers to UIKit

#[cfg(target_os = "ios")]
mod account_check;
#[cfg(target_os = "ios")]
mod accounts;
#[cfg_attr(
    all(not(target_os = "ios"), not(test)),
    expect(dead_code, reason = "the screen that uses it builds for iOS only")
)]
mod accounts_model;
#[cfg(target_os = "ios")]
mod app;
#[cfg(target_os = "ios")]
mod appearance;
#[cfg_attr(
    all(not(target_os = "ios"), not(test)),
    expect(dead_code, reason = "the screen that uses it builds for iOS only")
)]
mod ask_model;
#[cfg(target_os = "ios")]
mod auth;
#[cfg(target_os = "ios")]
mod changes;
#[cfg(target_os = "ios")]
mod ci;
#[cfg_attr(
    all(not(target_os = "ios"), not(test)),
    expect(dead_code, reason = "the app that uses it builds for iOS only")
)]
mod clock;
#[cfg(target_os = "ios")]
mod code;
#[cfg(target_os = "ios")]
mod compose;
#[cfg_attr(
    all(not(target_os = "ios"), not(test)),
    expect(dead_code, reason = "the voice that uses it builds for iOS only")
)]
mod configure;
#[cfg_attr(
    all(not(target_os = "ios"), not(test)),
    expect(dead_code, reason = "the voice that uses it builds for iOS only")
)]
mod consent;
#[cfg(target_os = "ios")]
mod context;
#[cfg_attr(
    all(not(target_os = "ios"), not(test)),
    expect(dead_code, reason = "the voice that uses it builds for iOS only")
)]
mod cost;
#[cfg(target_os = "ios")]
mod create;
#[cfg(target_os = "ios")]
mod deliver;
#[cfg_attr(
    all(not(target_os = "ios"), not(test)),
    expect(dead_code, reason = "the app that uses it builds for iOS only")
)]
mod diag;
#[cfg_attr(
    all(not(target_os = "ios"), not(test)),
    expect(dead_code, reason = "the voice that uses it builds for iOS only")
)]
mod dictation;
#[cfg_attr(
    all(not(target_os = "ios"), not(test)),
    expect(dead_code, reason = "the voice that uses it builds for iOS only")
)]
mod digest;
#[cfg_attr(
    not(target_os = "ios"),
    expect(dead_code, reason = "the screen that uses it builds for iOS only")
)]
mod direct;
#[cfg_attr(
    not(target_os = "ios"),
    expect(dead_code, reason = "the screens that use it build for iOS only")
)]
mod feed;
#[cfg(target_os = "ios")]
mod files;
#[cfg(target_os = "ios")]
mod fresh_thread;
#[cfg(target_os = "ios")]
mod git;
#[cfg_attr(
    all(not(target_os = "ios"), not(test)),
    expect(dead_code, reason = "the app that uses it builds for iOS only")
)]
mod icloud_account;
#[cfg(target_os = "ios")]
mod icloud_error;
#[cfg(target_os = "ios")]
mod later;
#[cfg(target_os = "ios")]
mod link;
#[cfg(target_os = "ios")]
mod list;
#[cfg_attr(
    all(not(target_os = "ios"), not(test)),
    expect(dead_code, reason = "the screen that uses it builds for iOS only")
)]
mod live;
#[cfg(target_os = "ios")]
mod mac_reach;
#[cfg_attr(
    not(target_os = "ios"),
    expect(dead_code, reason = "the screens that use it build for iOS only")
)]
mod markdown;
#[cfg(target_os = "ios")]
mod message_text;
#[cfg_attr(
    all(not(target_os = "ios"), not(test)),
    expect(dead_code, reason = "the notifications that use it build for iOS only")
)]
mod notice;
#[cfg(target_os = "ios")]
mod notify;
#[cfg_attr(
    all(not(target_os = "ios"), not(test)),
    expect(dead_code, reason = "the screen that uses it builds for iOS only")
)]
mod on_view;
#[cfg(target_os = "ios")]
mod order;
#[cfg_attr(
    all(not(target_os = "ios"), not(test)),
    expect(dead_code, reason = "the screen that uses it builds for iOS only")
)]
mod order_model;
#[cfg_attr(
    all(not(target_os = "ios"), not(test)),
    expect(dead_code, reason = "the screen that uses it builds for iOS only")
)]
mod outbox;
#[cfg(target_os = "ios")]
mod overview;
#[cfg_attr(
    all(not(target_os = "ios"), not(test)),
    expect(dead_code, reason = "the screens that use it build for iOS only")
)]
mod pending;
#[cfg(target_os = "ios")]
mod presence;
#[cfg(target_os = "ios")]
mod preview;
#[cfg(target_os = "ios")]
mod project;
#[cfg(target_os = "ios")]
mod prompts;
#[cfg(target_os = "ios")]
mod protected;
#[cfg(target_os = "ios")]
mod push_wait;
#[cfg(target_os = "ios")]
mod reach;
#[cfg_attr(
    all(not(target_os = "ios"), not(test)),
    expect(dead_code, reason = "the link that uses it builds for iOS only")
)]
mod records;
#[cfg(target_os = "ios")]
mod remote;
#[cfg(target_os = "ios")]
mod screen;
#[cfg_attr(
    all(not(target_os = "ios"), not(test)),
    expect(dead_code, reason = "the screen that uses it builds for iOS only")
)]
mod sent_images;
#[cfg_attr(
    not(target_os = "ios"),
    expect(dead_code, reason = "the screen that uses it builds for iOS only")
)]
mod server_cache;
#[cfg(target_os = "ios")]
mod sessions;
#[cfg(target_os = "ios")]
mod settings;
#[cfg(target_os = "ios")]
mod signals;
#[cfg_attr(
    not(target_os = "ios"),
    expect(dead_code, reason = "the voice that uses it builds for iOS only")
)]
mod speech;
#[cfg_attr(
    all(not(target_os = "ios"), not(test)),
    expect(dead_code, reason = "the voice that uses it builds for iOS only")
)]
mod speech_check;
#[cfg_attr(
    all(not(target_os = "ios"), not(test)),
    expect(dead_code, reason = "the screens that use it build for iOS only")
)]
mod staleness;
#[cfg(target_os = "ios")]
mod subscriptions;
#[cfg_attr(
    all(not(target_os = "ios"), not(test)),
    expect(dead_code, reason = "the screens that use it build for iOS only")
)]
mod tab_state;
#[cfg(target_os = "ios")]
mod thread;
#[cfg_attr(
    not(target_os = "ios"),
    expect(dead_code, reason = "the screen that uses it builds for iOS only")
)]
mod thread_model;
#[cfg(target_os = "ios")]
mod ui_helpers;
#[cfg(target_os = "ios")]
mod view_kit;
#[cfg(target_os = "ios")]
mod voice;
#[cfg_attr(
    all(not(target_os = "ios"), not(test)),
    expect(dead_code, reason = "the app that uses it builds for iOS only")
)]
mod watched_threads;
#[cfg(target_os = "ios")]
mod widget;
#[cfg_attr(
    not(target_os = "ios"),
    expect(dead_code, reason = "the screens that use it build for iOS only")
)]
mod words;
#[cfg(target_os = "ios")]
mod worker;
#[cfg(target_os = "ios")]
mod workspaces;
#[cfg(target_os = "ios")]
mod write_sheet;

fn main() {
    #[cfg(target_os = "ios")]
    app::run();
    #[cfg(not(target_os = "ios"))]
    eprintln!("The companion app runs on iOS; try `cargo xtask companion`.");
}
