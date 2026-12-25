//! The interfaces of extensions, generated from the WIT files of the Apache-licensed crate `zed_extension_api`
//! (wit/README.md). What did not change between two versions is one set of types, that of the newest.

/// The world of one version; `with` names what it takes over from the newest.
macro_rules! world {
    ($name:ident, $path:literal, { $($resource:literal: $ty:ty),* $(,)? }, { $($interface:literal: $module:path),* $(,)? }) => {
        pub(crate) mod $name {
            wasmtime::component::bindgen!({
                path: $path,
                world: "extension",
                imports: { default: trappable },
                with: {
                    $($resource: $ty,)*
                    $($interface: $module,)*
                },
            });
        }
    };
}

pub(crate) mod v0_6 {
    wasmtime::component::bindgen!({
        path: "wit/interface/0.6.0",
        world: "extension",
        imports: { default: trappable },
        with: {
            "worktree": crate::resources::Folder,
            "project": crate::resources::Unused,
            "key-value-store": crate::resources::Unused,
            "zed:extension/http-client.http-response-stream": crate::resources::Chunks,
        },
    });
    pub(crate) use zed::extension::*;
}

world!(v0_5, "wit/interface/0.5.0", {
    "worktree": crate::resources::Folder,
    "project": crate::resources::Unused,
    "key-value-store": crate::resources::Unused,
}, {
    "zed:extension/common": crate::bindings::v0_6::zed::extension::common,
    "zed:extension/context-server": crate::bindings::v0_6::zed::extension::context_server,
    "zed:extension/github": crate::bindings::v0_6::zed::extension::github,
    "zed:extension/http-client": crate::bindings::v0_6::zed::extension::http_client,
    "zed:extension/lsp": crate::bindings::v0_6::zed::extension::lsp,
    "zed:extension/nodejs": crate::bindings::v0_6::zed::extension::nodejs,
    "zed:extension/platform": crate::bindings::v0_6::zed::extension::platform,
    "zed:extension/process": crate::bindings::v0_6::zed::extension::process,
    "zed:extension/slash-command": crate::bindings::v0_6::zed::extension::slash_command,
});

world!(v0_4, "wit/interface/0.4.0", {
    "worktree": crate::resources::Folder,
    "project": crate::resources::Unused,
    "key-value-store": crate::resources::Unused,
}, {
    "zed:extension/common": crate::bindings::v0_6::zed::extension::common,
    "zed:extension/github": crate::bindings::v0_6::zed::extension::github,
    "zed:extension/http-client": crate::bindings::v0_6::zed::extension::http_client,
    "zed:extension/lsp": crate::bindings::v0_6::zed::extension::lsp,
    "zed:extension/nodejs": crate::bindings::v0_6::zed::extension::nodejs,
    "zed:extension/platform": crate::bindings::v0_6::zed::extension::platform,
    "zed:extension/process": crate::bindings::v0_6::zed::extension::process,
    "zed:extension/slash-command": crate::bindings::v0_6::zed::extension::slash_command,
});

world!(v0_3, "wit/interface/0.3.0", {
    "worktree": crate::resources::Folder,
    "project": crate::resources::Unused,
    "key-value-store": crate::resources::Unused,
}, {
    "zed:extension/common": crate::bindings::v0_6::zed::extension::common,
    "zed:extension/github": crate::bindings::v0_6::zed::extension::github,
    "zed:extension/http-client": crate::bindings::v0_6::zed::extension::http_client,
    "zed:extension/lsp": crate::bindings::v0_6::zed::extension::lsp,
    "zed:extension/nodejs": crate::bindings::v0_6::zed::extension::nodejs,
    "zed:extension/platform": crate::bindings::v0_6::zed::extension::platform,
    "zed:extension/process": crate::bindings::v0_6::zed::extension::process,
    "zed:extension/slash-command": crate::bindings::v0_6::zed::extension::slash_command,
});

world!(v0_2, "wit/interface/0.2.0", {
    "worktree": crate::resources::Folder,
    "project": crate::resources::Unused,
    "key-value-store": crate::resources::Unused,
}, {
    "zed:extension/common": crate::bindings::v0_6::zed::extension::common,
    "zed:extension/github": crate::bindings::v0_6::zed::extension::github,
    "zed:extension/http-client": crate::bindings::v0_6::zed::extension::http_client,
    "zed:extension/lsp": crate::bindings::v0_6::zed::extension::lsp,
    "zed:extension/nodejs": crate::bindings::v0_6::zed::extension::nodejs,
    "zed:extension/platform": crate::bindings::v0_6::zed::extension::platform,
    "zed:extension/slash-command": crate::bindings::v0_6::zed::extension::slash_command,
});

world!(v0_1, "wit/interface/0.1.0", {
    "worktree": crate::resources::Folder,
    "key-value-store": crate::resources::Unused,
}, {
    "zed:extension/common": crate::bindings::v0_6::zed::extension::common,
    "zed:extension/github": crate::bindings::v0_6::zed::extension::github,
    "zed:extension/http-client": crate::bindings::v0_6::zed::extension::http_client,
    "zed:extension/nodejs": crate::bindings::v0_6::zed::extension::nodejs,
    "zed:extension/platform": crate::bindings::v0_6::zed::extension::platform,
    "zed:extension/slash-command": crate::bindings::v0_6::zed::extension::slash_command,
});

/// The types of the oldest version that differ from the newest.
pub(crate) use v0_1::zed::extension::lsp as lsp_0_1;
