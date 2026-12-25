//! What is installed for each tool. The digests are the SHA-256 of the files as downloaded from the projects' official
//! releases, for Apple silicon (`aarch64`) and Intel (`x86_64`).

use crate::{File, Gem, License, Origin, Pack, Pin, Tool, Toolchain, Upstream};

impl Tool {
    /// What is installed for it.
    pub fn pin(self) -> &'static Pin {
        match self {
            Tool::Basedpyright => &BASEDPYRIGHT,
            Tool::BashLanguageServer => &BASH_LANGUAGE_SERVER,
            Tool::Copilot => &COPILOT,
            Tool::CsharpLs => &CSHARP_LS,
            Tool::Emmet => &EMMET,
            Tool::Eslint => &ESLINT,
            Tool::Gopls => &GOPLS,
            Tool::Intelephense => &INTELEPHENSE,
            Tool::Jdk => &JDK,
            Tool::Jdtls => &JDTLS,
            Tool::LuaLanguageServer => &LUA_LANGUAGE_SERVER,
            Tool::Marksman => &MARKSMAN,
            Tool::Oxfmt => &OXFMT,
            Tool::Oxlint => &OXLINT,
            Tool::Prettier => &PRETTIER,
            Tool::Ruff => &RUFF,
            Tool::RubyLsp => &RUBY_LSP,
            Tool::RustAnalyzer => &RUST_ANALYZER,
            Tool::ShellCheck => &SHELLCHECK,
            Tool::Shfmt => &SHFMT,
            Tool::Taplo => &TAPLO,
            Tool::VscodeServers => &VSCODE_SERVERS,
            Tool::Vtsls => &VTSLS,
            Tool::YamlLanguageServer => &YAML_LANGUAGE_SERVER,
        }
    }
}

/// A tool from npm, whose program the caller names.
const fn npm(
    id: &'static str,
    name: &'static str,
    version: &'static str,
    package: &'static str,
    manifest: &'static str,
    lock: &'static str,
    without_optional_from: Option<u32>,
) -> Pin {
    Pin {
        id,
        name,
        version,
        program: "",
        probe: &[],
        origin: Origin::Npm {
            package,
            manifest,
            lock,
            without_optional_from,
        },
        upstream: Upstream::Registry,
        needs: None,
        toolchain: None,
        license: None,
    }
}

static BASEDPYRIGHT: Pin = Pin {
    program: "node_modules/.bin/basedpyright-langserver",
    probe: &[],
    license: None,
    ..npm(
        "basedpyright",
        "basedpyright",
        "1.40.3",
        "basedpyright",
        include_str!("../locks/basedpyright/package.json"),
        include_str!("../locks/basedpyright/package-lock.json"),
        None,
    )
};

static BASH_LANGUAGE_SERVER: Pin = Pin {
    program: "node_modules/.bin/bash-language-server",
    probe: &["--version"],
    license: None,
    ..npm(
        "bash-language-server",
        "bash-language-server",
        "5.8.1",
        "bash-language-server",
        include_str!("../locks/bash-language-server/package.json"),
        include_str!("../locks/bash-language-server/package-lock.json"),
        None,
    )
};

// The optional packages, five sixths of the size, are the server as a native program and GitHub's agent, which completions
// do not use.
static COPILOT: Pin = Pin {
    program: "node_modules/.bin/copilot-language-server",
    probe: &[],
    license: None,
    ..npm(
        "copilot-language-server",
        "Copilot",
        "1.583.0",
        "@github/copilot-language-server",
        include_str!("../locks/copilot-language-server/package.json"),
        include_str!("../locks/copilot-language-server/package-lock.json"),
        Some(23),
    )
};

static CSHARP_LS: Pin = Pin {
    id: "csharp-ls",
    name: "csharp-ls",
    version: "0.30.0",
    program: "csharp-ls",
    probe: &["--version"],
    origin: Origin::Nuget {
        package: "csharp-ls",
        sha256: "51ef23b9134d2c046bbc0cad7f2e11a2e0256fdbd85d3c146759ba9a25754f12",
    },
    upstream: Upstream::Registry,
    needs: None,
    toolchain: Some(Toolchain {
        program: "dotnet",
        at_least: (11, 0),
        hint: "brew install dotnet",
    }),
    license: None,
};

static EMMET: Pin = Pin {
    program: "node_modules/.bin/emmet-language-server",
    probe: &[],
    license: None,
    ..npm(
        "emmet-language-server",
        "Emmet",
        "2.8.1",
        "@olrtg/emmet-language-server",
        include_str!("../locks/emmet-language-server/package.json"),
        include_str!("../locks/emmet-language-server/package-lock.json"),
        None,
    )
};

static ESLINT: Pin = Pin {
    id: "eslint-server",
    name: "ESLint",
    version: "3.0.34",
    program: "server/out/eslintServer.js",
    probe: &[],
    origin: Origin::Source(File {
        arch: None,
        url: "https://github.com/microsoft/vscode-eslint/archive/refs/tags/release/3.0.34.tar.gz",
        sha256: "f82fb2aab96eede6273af2d9aafeb9a29c5723c5af5a9819e37c61d7f51cc052",
        top: Some("vscode-eslint-release-3.0.34"),
    }),
    upstream: Upstream::GitHub {
        repository: "microsoft/vscode-eslint",
        prefix: "release/",
    },
    needs: None,
    toolchain: None,
    license: None,
};

static GOPLS: Pin = Pin {
    id: "gopls",
    name: "gopls",
    version: "v0.25.0",
    program: "gopls",
    probe: &["version"],
    origin: Origin::Go {
        module: "golang.org/x/tools/gopls",
        sums: GOPLS_SUMS,
    },
    upstream: Upstream::Registry,
    needs: None,
    toolchain: Some(Toolchain {
        program: "go",
        at_least: (1, 21),
        hint: "brew install go",
    }),
    license: None,
};

/// The modules gopls is built from with their hashes, as `go version -m` prints them.
const GOPLS_SUMS: &[(&str, &str, &str)] = &[
    (
        "golang.org/x/tools/gopls",
        "v0.25.0",
        "h1:BF5h3/yaq+++w+mMRlp1Iggdt7sgCRrCIXoWAcgises=",
    ),
    (
        "github.com/BurntSushi/toml",
        "v1.6.0",
        "h1:dRaEfpa2VI55EwlIW72hMRHdWouJeRF7TPYhI+AUQjk=",
    ),
    (
        "github.com/fatih/camelcase",
        "v1.0.0",
        "h1:hxNvNX/xYBp0ovncs8WyWZrOrpBNub/JfaMvbURyft8=",
    ),
    (
        "github.com/fatih/gomodifytags",
        "v1.17.1-0.20250423142747-f3939df9aa3c",
        "h1:dDSgAjoOMp8da3egfz0t2S+t8RGOpEmEXZubcGuc0Bg=",
    ),
    (
        "github.com/fatih/structtag",
        "v1.2.0",
        "h1:/OdNE99OxoI/PqaW/SuSK9uxxT3f/tcSZgon/ssNSx4=",
    ),
    (
        "github.com/fsnotify/fsnotify",
        "v1.9.0",
        "h1:2Ml+OJNzbYCTzsxtv8vKSFD9PbJjmhYF14k/jKC7S9k=",
    ),
    (
        "github.com/google/jsonschema-go",
        "v0.4.3",
        "h1:/DBOLZTfDow7pe2GmaJNhltueGTtDKICi8V8p+DQPd0=",
    ),
    (
        "github.com/modelcontextprotocol/go-sdk",
        "v1.8.0",
        "h1:KIvahhYqwtbeniWVPs3TcXEA7b8jEtwfBpOTAI+Urx4=",
    ),
    (
        "github.com/segmentio/asm",
        "v1.2.1",
        "h1:DTNbBqs57ioxAD4PrArqftgypG4/qNpXoJx8TVXxPR0=",
    ),
    (
        "github.com/segmentio/encoding",
        "v0.5.4",
        "h1:OW1VRern8Nw6ITAtwSZ7Idrl3MXCFwXHPgqESYfvNt0=",
    ),
    (
        "github.com/yosida95/uritemplate/v3",
        "v3.0.2",
        "h1:Ed3Oyj9yrmi9087+NczuL5BwkIc4wvTb5zIM+UJPGz4=",
    ),
    (
        "golang.org/x/exp/typeparams",
        "v0.0.0-20261113113407-e3970619a1a4",
        "h1:R/Bi4Cu3qhe1hBBrVB5q08XcADEYn+UEHtBj4lFx/SI=",
    ),
    (
        "golang.org/x/mod",
        "v0.43.0",
        "h1:MFuq5J6s35W9D3IjkwyWc9vHh0nENOrt5K8Iof4ofmg=",
    ),
    (
        "golang.org/x/oauth2",
        "v0.38.0",
        "h1:uW7XQbcu1eoiQS7uMJvLOjPMl04bTbmY1VeRPxvbspI=",
    ),
    (
        "golang.org/x/sync",
        "v0.25.0",
        "h1:dJnifr0nMV8/SBnBvdo4eSGGnrc3O4FFx6IqvtLcmRs=",
    ),
    (
        "golang.org/x/sys",
        "v0.50.0",
        "h1:dkKZEFTEKaLr1sjhs0WiKqoi8Jj5nHbS3Njmx1UoMJs=",
    ),
    (
        "golang.org/x/telemetry",
        "v0.0.0-20261116191925-e77a43154acb",
        "h1:juaHO1dWannznOvpnfdTIjkqPDBsG9OcdkOBTBlcUCA=",
    ),
    (
        "golang.org/x/text",
        "v0.44.0",
        "h1:YItdp/mQNGnsmrgpcdA5yQ3bnRxCfo/Tj/iByGW9GGo=",
    ),
    (
        "golang.org/x/time",
        "v0.16.0",
        "h1:vMb6ptszcQMkcwiRTAuNNU50gom6++Q/6gY2hDM6VDE=",
    ),
    (
        "golang.org/x/tools",
        "v0.53.1-0.20261204192905-8cc1ff0a71e0",
        "h1:VQZ8tTmf4CG4OFYM3aPbcQHqgaHwO38GpbZnPxbXqzI=",
    ),
    (
        "golang.org/x/vuln",
        "v1.9.0",
        "h1:12VaqnI9kJfqwRoPptxoqsUhQtdfrSbdksT7X/KY/sc=",
    ),
    (
        "honnef.co/go/tools",
        "v0.8.2",
        "h1:+jPbCzuYxYrcoOvCecYUFDj+XJQRmzIhJmlbpps21Zk=",
    ),
    (
        "mvdan.cc/gofumpt",
        "v0.12.0",
        "h1:1Lbudkz2kpM9Cjz2pL4M19u7q+GaEhCTNf7N9mfpcho=",
    ),
    (
        "mvdan.cc/xurls/v2",
        "v2.6.0",
        "h1:3NTZpeTxYVWNSokW3MKeyVkz/j7uYXYiMtXRUfmjbgI=",
    ),
];

static INTELEPHENSE: Pin = Pin {
    program: "node_modules/.bin/intelephense",
    probe: &[],
    license: Some(License {
        text: include_str!("../locks/intelephense/LICENSE.txt"),
        url: "https://github.com/bmewburn/intelephense-docs/blob/master/LICENSE.txt",
        revision: 1,
    }),
    ..npm(
        "intelephense",
        "Intelephense",
        "1.18.5",
        "intelephense",
        include_str!("../locks/intelephense/package.json"),
        include_str!("../locks/intelephense/package-lock.json"),
        None,
    )
};

static JDK: Pin = Pin {
    id: "jdk",
    name: "Java (Temurin)",
    version: "25.0.5.1+2",
    program: "Contents/Home/bin/java",
    probe: &["--version"],
    origin: Origin::Archive {
        files: &[
            File {
                arch: Some("aarch64"),
                url: "https://github.com/adoptium/temurin25-binaries/releases/download/jdk-25.0.5.1%2B2/OpenJDK25U-jdk_aarch64_mac_hotspot_25.0.5.1_2.tar.gz",
                sha256: "248353ea41be39d5d2c1c67c7ce0ae4d1668966aacd0c5308464bc1be42f677b",
                top: Some("jdk-25.0.5.1+2"),
            },
            File {
                arch: Some("x86_64"),
                url: "https://github.com/adoptium/temurin25-binaries/releases/download/jdk-25.0.5.1%2B2/OpenJDK25U-jdk_x64_mac_hotspot_25.0.5.1_2.tar.gz",
                sha256: "b4b96fb7b9babd1b4faab1238e1835d0d7dd77b0690d220643c749a9ac00db36",
                top: Some("jdk-25.0.5.1+2"),
            },
        ],
        pack: Pack::TarGz,
    },
    upstream: Upstream::GitHub {
        repository: "adoptium/temurin25-binaries",
        prefix: "jdk-",
    },
    needs: None,
    toolchain: None,
    license: None,
};

static JDTLS: Pin = Pin {
    id: "jdtls",
    name: "jdtls",
    version: "1.64.0",
    program: "plugins/org.eclipse.equinox.launcher_1.8.0.v20260804-1928.jar",
    probe: &[],
    origin: Origin::Archive {
        files: &[File {
            arch: None,
            url: "https://download.eclipse.org/jdtls/milestones/1.64.0/jdt-language-server-1.64.0-202612071418.tar.gz",
            sha256: "3621cbc4649c676873676bfde8bcf07bf3ed08da19e04bd98ab8aff5debdf6fd",
            top: None,
        }],
        pack: Pack::TarGz,
    },
    upstream: Upstream::Eclipse,
    needs: Some(Tool::Jdk),
    toolchain: None,
    license: None,
};

static LUA_LANGUAGE_SERVER: Pin = Pin {
    id: "lua-language-server",
    name: "lua-language-server",
    version: "3.19.4",
    program: "bin/lua-language-server",
    probe: &["--version"],
    origin: Origin::Archive {
        files: &[
            File {
                arch: Some("aarch64"),
                url: "https://github.com/LuaLS/lua-language-server/releases/download/3.19.4/lua-language-server-3.19.4-darwin-arm64.tar.gz",
                sha256: "989887857042ee424e0685f2c75cf0081e4e939a56ffcbac4b4a393988066993",
                top: None,
            },
            File {
                arch: Some("x86_64"),
                url: "https://github.com/LuaLS/lua-language-server/releases/download/3.19.4/lua-language-server-3.19.4-darwin-x64.tar.gz",
                sha256: "3072a274b6b912a3b5c683d908f54d25be24b09df89a2f4eef39376766087bd4",
                top: None,
            },
        ],
        pack: Pack::TarGz,
    },
    upstream: Upstream::GitHub {
        repository: "LuaLS/lua-language-server",
        prefix: "",
    },
    needs: None,
    toolchain: None,
    license: None,
};

static MARKSMAN: Pin = Pin {
    id: "marksman",
    name: "Marksman",
    version: "2026-12-18",
    program: "marksman",
    probe: &["--version"],
    origin: Origin::Archive {
        files: &[File {
            arch: None,
            url: "https://github.com/artempyanykh/marksman/releases/download/2026-12-18/marksman-macos",
            sha256: "d4ac666180fa1489ac2a9018e0a767cea07805c0ffcb45890477abb4db66b7ab",
            top: None,
        }],
        pack: Pack::Program,
    },
    upstream: Upstream::GitHub {
        repository: "artempyanykh/marksman",
        prefix: "",
    },
    needs: None,
    toolchain: None,
    license: None,
};

static OXFMT: Pin = Pin {
    program: "node_modules/.bin/oxfmt",
    probe: &["--version"],
    license: None,
    ..npm(
        "oxfmt",
        "Oxfmt",
        "0.84.0",
        "oxfmt",
        include_str!("../locks/oxfmt/package.json"),
        include_str!("../locks/oxfmt/package-lock.json"),
        None,
    )
};

static OXLINT: Pin = Pin {
    program: "node_modules/.bin/oxlint",
    probe: &["--version"],
    license: None,
    ..npm(
        "oxlint",
        "Oxlint",
        "1.99.0",
        "oxlint",
        include_str!("../locks/oxlint/package.json"),
        include_str!("../locks/oxlint/package-lock.json"),
        None,
    )
};

static PRETTIER: Pin = Pin {
    program: "node_modules/.bin/prettier",
    probe: &["--version"],
    license: None,
    ..npm(
        "prettier",
        "Prettier",
        "3.10.3",
        "prettier",
        include_str!("../locks/prettier/package.json"),
        include_str!("../locks/prettier/package-lock.json"),
        None,
    )
};

static RUFF: Pin = Pin {
    id: "ruff",
    name: "Ruff",
    version: "0.17.8",
    program: "ruff",
    probe: &["--version"],
    origin: Origin::Archive {
        files: &[
            File {
                arch: Some("aarch64"),
                url: "https://github.com/astral-sh/ruff/releases/download/0.17.8/ruff-aarch64-apple-darwin.tar.gz",
                sha256: "4a03725c823daa642e533db3a50b8d76b11149626ec39b0bcc1ad4b356704f5b",
                top: Some("ruff-aarch64-apple-darwin"),
            },
            File {
                arch: Some("x86_64"),
                url: "https://github.com/astral-sh/ruff/releases/download/0.17.8/ruff-x86_64-apple-darwin.tar.gz",
                sha256: "5e195932481573e33ff329a081bf115d0f6aa551d81375810e6a23dcdedf6fb4",
                top: Some("ruff-x86_64-apple-darwin"),
            },
        ],
        pack: Pack::TarGz,
    },
    upstream: Upstream::GitHub {
        repository: "astral-sh/ruff",
        prefix: "",
    },
    needs: None,
    toolchain: None,
    license: None,
};

// The exception from "no install scripts": prism and rbs are extensions in C, which RubyGems compiles for the Ruby that
// runs them, as neither publishes a compiled gem for macOS.
static RUBY_LSP: Pin = Pin {
    id: "ruby-lsp",
    name: "ruby-lsp",
    version: "0.26.11",
    program: "bin/ruby-lsp",
    probe: &["--version"],
    origin: Origin::Gems(&[
        Gem {
            name: "logger",
            version: "1.7.0",
            sha256: "196edec7cc44b66cfb40f9755ce11b392f21f7967696af15d274dde7edff0203",
        },
        Gem {
            name: "tsort",
            version: "0.2.0",
            sha256: "9650a793f6859a43b6641671278f79cfead60ac714148aabe4e3f0060480089f",
        },
        Gem {
            name: "prism",
            version: "1.9.0",
            sha256: "7b530c6a9f92c24300014919c9dcbc055bf4cdf51ec30aed099b06cd6674ef85",
        },
        Gem {
            name: "language_server-protocol",
            version: "3.17.0.6",
            sha256: "5ef2c0c138f8267e1bc631d3328347d354f96724b0af22f2c79516120443b7f0",
        },
        Gem {
            name: "rbs",
            version: "4.4.0",
            sha256: "4e33e5fb6735a0a0bae8acc726c34f0cc404c47dd0895ec27c0b317f59b5463a",
        },
        Gem {
            name: "ruby-lsp",
            version: "0.26.11",
            sha256: "4cc8f1587237ff8c9031680b5491df901a82559eeaa1ae96863ffe700b32583d",
        },
    ]),
    upstream: Upstream::Registry,
    needs: None,
    toolchain: Some(Toolchain {
        program: "ruby",
        at_least: (3, 3),
        hint: "brew install ruby",
    }),
    license: None,
};

static RUST_ANALYZER: Pin = Pin {
    id: "rust-analyzer",
    name: "rust-analyzer",
    version: "2026-12-21",
    program: "rust-analyzer",
    probe: &["--version"],
    origin: Origin::Archive {
        files: &[
            File {
                arch: Some("aarch64"),
                url: "https://github.com/rust-lang/rust-analyzer/releases/download/2026-12-21/rust-analyzer-aarch64-apple-darwin.gz",
                sha256: "eb71f5344cb3ab3c91ebd392390388d829c82fe2629a421871cc7247534aad7d",
                top: None,
            },
            File {
                arch: Some("x86_64"),
                url: "https://github.com/rust-lang/rust-analyzer/releases/download/2026-12-21/rust-analyzer-x86_64-apple-darwin.gz",
                sha256: "fab6a5fbfcfd6acfd5367de920f25b2cc48a2be6fb20eb3e6a15afdd1db04bd1",
                top: None,
            },
        ],
        pack: Pack::Gzip,
    },
    upstream: Upstream::GitHub {
        repository: "rust-lang/rust-analyzer",
        prefix: "",
    },
    needs: None,
    toolchain: None,
    license: None,
};

static SHELLCHECK: Pin = Pin {
    id: "shellcheck",
    name: "ShellCheck",
    version: "0.12.0",
    program: "shellcheck",
    probe: &["--version"],
    origin: Origin::Archive {
        files: &[
            File {
                arch: Some("aarch64"),
                url: "https://github.com/koalaman/shellcheck/releases/download/v0.12.0/shellcheck-v0.12.0.darwin.aarch64.tar.gz",
                sha256: "c014f7e5f766d68c9ce6f2cd322f8c2b7e531dc7ad7f008b30ec76b6d606a307",
                top: Some("shellcheck-v0.12.0"),
            },
            File {
                arch: Some("x86_64"),
                url: "https://github.com/koalaman/shellcheck/releases/download/v0.12.0/shellcheck-v0.12.0.darwin.x86_64.tar.gz",
                sha256: "5d7d970bb3b1f4bbc085bb832931732628969873df9e13678cd0204ab540fc65",
                top: Some("shellcheck-v0.12.0"),
            },
        ],
        pack: Pack::TarGz,
    },
    upstream: Upstream::GitHub {
        repository: "koalaman/shellcheck",
        prefix: "v",
    },
    needs: None,
    toolchain: None,
    license: None,
};

static SHFMT: Pin = Pin {
    id: "shfmt",
    name: "shfmt",
    version: "3.15.0",
    program: "shfmt",
    probe: &["--version"],
    origin: Origin::Archive {
        files: &[
            File {
                arch: Some("aarch64"),
                url: "https://github.com/mvdan/sh/releases/download/v3.15.0/shfmt_v3.15.0_darwin_arm64",
                sha256: "f47c095e05b61181986ae2043ff5025b6b7232ac194a75f519ab3f8e364653a9",
                top: None,
            },
            File {
                arch: Some("x86_64"),
                url: "https://github.com/mvdan/sh/releases/download/v3.15.0/shfmt_v3.15.0_darwin_amd64",
                sha256: "443074cbeda9421d3733e33f2600f918f92a0e3386dfd012379a7c933f06e89d",
                top: None,
            },
        ],
        pack: Pack::Program,
    },
    upstream: Upstream::GitHub {
        repository: "mvdan/sh",
        prefix: "v",
    },
    needs: None,
    toolchain: None,
    license: None,
};

static TAPLO: Pin = Pin {
    id: "taplo",
    name: "Taplo",
    version: "0.10.0",
    program: "taplo",
    probe: &["--version"],
    origin: Origin::Archive {
        files: &[
            File {
                arch: Some("aarch64"),
                url: "https://github.com/tamasfe/taplo/releases/download/0.10.0/taplo-darwin-aarch64.gz",
                sha256: "713734314c3e71894b9e77513c5349835eefbd52908445a0d73b0c7dc469347d",
                top: None,
            },
            File {
                arch: Some("x86_64"),
                url: "https://github.com/tamasfe/taplo/releases/download/0.10.0/taplo-darwin-x86_64.gz",
                sha256: "898122cde3a0b1cd1cbc2d52d3624f23338218c91b5ddb71518236a4c2c10ef2",
                top: None,
            },
        ],
        pack: Pack::Gzip,
    },
    upstream: Upstream::GitHub {
        repository: "tamasfe/taplo",
        prefix: "",
    },
    needs: None,
    toolchain: None,
    license: None,
};

static VSCODE_SERVERS: Pin = Pin {
    program: "node_modules/.bin/vscode-json-language-server",
    probe: &[],
    license: None,
    ..npm(
        "vscode-langservers-extracted",
        "vscode-langservers-extracted",
        "4.10.0",
        "vscode-langservers-extracted",
        include_str!("../locks/vscode-langservers-extracted/package.json"),
        include_str!("../locks/vscode-langservers-extracted/package-lock.json"),
        None,
    )
};

static VTSLS: Pin = Pin {
    program: "node_modules/.bin/vtsls",
    probe: &[],
    license: None,
    ..npm(
        "vtsls",
        "vtsls",
        "0.3.0",
        "@vtsls/language-server",
        include_str!("../locks/vtsls/package.json"),
        include_str!("../locks/vtsls/package-lock.json"),
        None,
    )
};

static YAML_LANGUAGE_SERVER: Pin = Pin {
    program: "node_modules/.bin/yaml-language-server",
    probe: &[],
    license: None,
    ..npm(
        "yaml-language-server",
        "yaml-language-server",
        "2.0.0",
        "yaml-language-server",
        include_str!("../locks/yaml-language-server/package.json"),
        include_str!("../locks/yaml-language-server/package-lock.json"),
        None,
    )
};
