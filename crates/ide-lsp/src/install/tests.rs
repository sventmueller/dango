use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::sync::Mutex;

use flate2::Compression;
use flate2::write::GzEncoder;
use ide_net::Download;
use ide_process::Ending;
use ide_tools::{File, Gem, Pack};
use sha2::{Digest, Sha256};

use super::*;
use crate::installed::tests::script;

/// Serves fixed bytes for fixed URLs and records what was asked.
#[derive(Default)]
struct Canned {
    files: HashMap<String, Vec<u8>>,
    asked: Mutex<Vec<String>>,
}

impl Net for Canned {
    fn get(&self, url: &str, _: &str) -> io::Result<Download> {
        self.asked.lock().unwrap().push(url.to_string());
        let bytes = self
            .files
            .get(url)
            .cloned()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "404"))?;
        Ok(Download {
            length: Some(bytes.len() as u64),
            body: Box::new(io::Cursor::new(bytes)),
        })
    }
}

fn sha256(bytes: &[u8]) -> &'static str {
    let hex: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    hex.leak()
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

const URL: &str = "https://example.invalid/file";

/// Taplo's pin with a download of `bytes`, packed as `pack`, which is to have the SHA-256 `sha256`.
fn taplo(pack: Pack, sha256: &'static str) -> Pin {
    let file = File {
        arch: None,
        url: URL,
        sha256,
        top: Some("top"),
    };
    Pin {
        origin: Origin::Archive {
            files: vec![file].leak(),
            pack,
        },
        ..*Tool::Taplo.pin()
    }
}

struct Bench {
    dir: ide_core::testing::Scratch,
    net: Arc<Canned>,
    installer: Installer,
}

/// An installer whose PATH has the scripts `programs` and whose net serves `files`.
fn bench(name: &str, programs: &[(&str, &str)], files: &[(&str, &[u8])]) -> Bench {
    let dir = ide_core::testing::scratch(&format!("lsp-install-{name}"));
    for (program, body) in programs {
        script(&dir.join("path").join(program), body);
    }
    let net = Arc::new(Canned {
        files: files
            .iter()
            .map(|(url, bytes)| ((*url).to_string(), bytes.to_vec()))
            .collect(),
        asked: Mutex::default(),
    });
    let env = vec![(
        "PATH".to_string(),
        format!("{}:/usr/bin:/bin", dir.join("path").display()),
    )];
    let installer = Installer::new(&Supervisor::new(), env, dir.join("tools"), net.clone());
    Bench { dir, net, installer }
}

impl Bench {
    fn run(&self, tool: Tool, pin: &Pin) -> (Result<PathBuf, InstallError>, Vec<Progress>) {
        let mut seen = vec![];
        let result = self.installer.tool(
            tool,
            pin,
            &mut Run {
                cancel: &Cancel::new(),
                progress: &mut |p| seen.push(p),
            },
        );
        (result, seen)
    }

    /// What lies in the tools folder.
    fn left(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.dir.join("tools"))
            .into_iter()
            .flatten()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

const WORKING: &[u8] = b"#!/bin/sh\necho 1.0\n";

#[test]
fn a_release_is_downloaded_checked_unpacked_started_and_then_moved_into_place() {
    let packed = gzip(WORKING);
    for (pack, bytes) in [(Pack::Gzip, &*packed), (Pack::Program, WORKING)] {
        let bench = bench("ok", &[], &[(URL, bytes)]);
        let pin = taplo(pack, sha256(bytes));
        let (path, seen) = bench.run(Tool::Taplo, &pin);
        let path = path.unwrap();
        assert_eq!(path, bench.dir.join("tools/taplo").join(pin.version).join("taplo"));
        assert!(ide_process::tool::is_executable(&path));
        let steps: Vec<_> = seen
            .iter()
            .filter(|progress| matches!(progress, Progress::Step(_)))
            .collect();
        assert_eq!(
            steps,
            [
                &Progress::Step(Step::Downloading),
                &Progress::Step(Step::Verifying),
                &Progress::Step(Step::Unpacking)
            ]
        );
        assert_eq!(bench.left(), ["taplo"], "nothing of the installation stays behind");
        bench.run(Tool::Taplo, &pin).0.unwrap();
        assert_eq!(bench.net.asked.lock().unwrap().len(), 1, "it is there already");
    }
}

#[test]
fn an_archive_with_a_folder_of_files_is_unpacked_without_that_folder() {
    let dir = ide_core::testing::scratch("lsp-install-tar");
    script(&dir.join("top/taplo"), "echo 1.0");
    let packed = dir.join("packed.tar.gz");
    let status = std::process::Command::new("/usr/bin/tar")
        .args(["-czf", &packed.display().to_string(), "-C", &dir.display().to_string()])
        .arg("top")
        .env("COPYFILE_DISABLE", "1")
        .status()
        .unwrap();
    assert!(status.success());
    let bytes = fs::read(packed).unwrap();
    let bench = bench("tar", &[], &[(URL, &bytes)]);
    let path = bench.run(Tool::Taplo, &taplo(Pack::TarGz, sha256(&bytes))).0.unwrap();
    assert!(path.is_file());
}

#[test]
fn a_download_that_does_not_match_its_digest_or_does_not_start_leaves_what_was_there() {
    let broken: &[u8] = b"#!/bin/sh\necho 'dyld: missing symbol' >&2\nexit 3\n";
    let bench = bench("bad", &[], &[(URL, broken)]);
    let earlier = bench.dir.join("tools/taplo/0.0.1/taplo");
    script(&earlier, "");
    let wrong = taplo(Pack::Program, sha256(b"something else"));
    let result = bench.run(Tool::Taplo, &wrong).0;
    assert!(matches!(result, Err(InstallError::Checksum { .. })), "{result:?}");
    let result = bench.run(Tool::Taplo, &taplo(Pack::Program, sha256(broken))).0;
    let Err(InstallError::Unusable(why)) = result else {
        panic!("a broken download is unusable: {result:?}");
    };
    assert_eq!(why.trim(), "dyld: missing symbol");
    assert_eq!(bench.left(), ["taplo"]);
    assert_eq!(
        installed::installed_program(&bench.dir.join("tools"), Tool::Taplo),
        Some(earlier)
    );
}

#[test]
fn a_cancelled_installation_stops_and_leaves_nothing() {
    let bench = bench("cancel", &[], &[(URL, WORKING)]);
    let cancel = Cancel::new();
    let result = bench.installer.tool(
        Tool::Taplo,
        &taplo(Pack::Program, sha256(WORKING)),
        &mut Run {
            cancel: &cancel,
            progress: &mut |p| {
                if p == Progress::Step(Step::Unpacking) {
                    cancel.cancel();
                }
            },
        },
    );
    assert!(matches!(result, Err(InstallError::Cancelled)), "{result:?}");
    assert_eq!(bench.left(), Vec::<String>::new());
}

#[test]
fn the_pinned_address_is_the_only_one_asked() {
    let bench = bench("pinned", &[], &[]);
    let run = |tool| {
        bench
            .installer
            .install(Install::Tool(tool), &Cancel::new(), &mut |_| {})
    };
    for tool in [Tool::RustAnalyzer, Tool::Ruff, Tool::Jdtls] {
        assert!(matches!(run(tool), Err(InstallError::Network(why)) if why == "404"));
    }
    let url = |tool: Tool| tool.pin().origin.file(std::env::consts::ARCH).unwrap().url;
    assert_eq!(
        *bench.net.asked.lock().unwrap(),
        [url(Tool::RustAnalyzer), url(Tool::Ruff), url(Tool::Jdk)],
        "jdtls gets its Java first"
    );
}

#[test]
fn intelephense_waits_for_the_users_consent_to_its_license() {
    let bench = bench("license", &[("node", "echo v22.0.0"), ("npm", "exit 1")], &[]);
    let what = Install::Tool(Tool::Intelephense);
    let refused = bench.installer.install(what, &Cancel::new(), &mut |_| {});
    assert!(matches!(refused, Err(InstallError::Unlicensed("Intelephense"))));
    let agreed = bench.installer.with_consents(vec!["intelephense@1".into()]);
    let tried = agreed.install(what, &Cancel::new(), &mut |_| {});
    assert!(matches!(tried, Err(InstallError::Failed { .. })), "{tried:?}");
}

#[test]
fn missing_toolchains_are_reported_by_name() {
    let bench = bench("missing", &[], &[]);
    let installer = Installer::new(
        &Supervisor::new(),
        vec![("PATH".into(), "/nonexistent".into())],
        bench.dir.join("tools"),
        bench.net.clone(),
    );
    for (tool, program) in [
        (Tool::Gopls, "go"),
        (Tool::Vtsls, "node"),
        (Tool::RubyLsp, "ruby"),
        (Tool::CsharpLs, "dotnet"),
    ] {
        let result = installer.install(Install::Tool(tool), &Cancel::new(), &mut |_| {});
        assert!(
            matches!(result, Err(InstallError::Missing(name)) if name == program),
            "{result:?}"
        );
    }
    let nonpm = super::tests::bench("nonpm", &[("node", "echo v22.0.0")], &[]);
    let result = nonpm.run(Tool::Vtsls, Tool::Vtsls.pin()).0;
    assert!(matches!(result, Err(InstallError::Missing("npm"))), "{result:?}");
}

#[test]
fn without_node_the_pinned_one_is_downloaded_first_where_that_is_allowed() {
    let bench = bench("loadnode", &[], &[]);
    let installer = Installer::new(
        &Supervisor::new(),
        vec![("PATH".into(), "/nonexistent".into())],
        bench.dir.join("tools"),
        bench.net.clone(),
    )
    .loading_node();
    let result = installer.install(VTSLS, &Cancel::new(), &mut |_| {});
    assert!(matches!(result, Err(InstallError::Network(_))), "{result:?}");
    let asked = bench.net.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    assert!(
        asked[0].starts_with(&format!("https://nodejs.org/dist/{}/", ide_net::node::VERSION)),
        "{asked:?}"
    );
}

/// An `npm` that installs a program `name` as the lock file in its folder says, and notes how it was called.
fn npm(name: &str) -> String {
    format!(
        "grep -q '\"integrity\"' package-lock.json || exit 1\nmkdir -p node_modules/.bin\necho \"$@\" > args\n\
         printf '#!/bin/sh\\n' > node_modules/.bin/{name}\nchmod 755 node_modules/.bin/{name}\necho added >&2"
    )
}

#[test]
fn npm_installs_what_the_lock_file_names_without_running_scripts() {
    let npm = npm("vtsls");
    let bench = bench("npm", &[("node", "echo v22.0.0"), ("npm", &npm)], &[]);
    let (path, seen) = bench.run(Tool::Vtsls, Tool::Vtsls.pin());
    let folder = bench.dir.join("tools/vtsls").join(Tool::Vtsls.pin().version);
    assert_eq!(path.unwrap(), folder.join("node_modules/.bin/vtsls"));
    assert_eq!(
        fs::read_to_string(folder.join("args")).unwrap().trim(),
        "ci --ignore-scripts --no-fund --no-audit"
    );
    assert!(seen.contains(&Progress::Output("added".into())));
}

#[test]
fn optional_packages_are_left_out_where_node_runs_the_tool_without_them() {
    let npm = npm("copilot-language-server");
    for (version, left_out) in [("v24.1.0", true), ("v22.0.0", false)] {
        let node = format!("echo {version}");
        let bench = bench("optional", &[("node", &node), ("npm", &npm)], &[]);
        bench.run(Tool::Copilot, Tool::Copilot.pin()).0.unwrap();
        let folder = installed::folder(&bench.dir.join("tools"), Tool::Copilot, None);
        let args = fs::read_to_string(folder.join("args")).unwrap();
        assert_eq!(args.contains("--omit=optional"), left_out, "{version}: {args}");
    }
}

#[test]
fn a_failing_or_empty_install_command_says_what_went_wrong() {
    let programs = [("node", "echo v22.0.0"), ("npm", "echo 'E404 not found' >&2\nexit 1")];
    let failing = bench("npmfail", &programs, &[]);
    let failed = failing.run(Tool::Vtsls, Tool::Vtsls.pin()).0;
    let Err(InstallError::Failed {
        program,
        ending,
        output,
    }) = failed
    else {
        panic!("npm failed: {failed:?}");
    };
    assert!(program.ends_with("/npm"));
    assert_eq!((ending, output.trim()), (Some(Ending::Code(1)), "E404 not found"));
    let empty = bench("npmempty", &[("node", "echo v22.0.0"), ("npm", "exit 0")], &[]);
    let result = empty.run(Tool::Vtsls, Tool::Vtsls.pin()).0;
    assert!(
        matches!(&result, Err(InstallError::Unusable(why)) if why.contains("vtsls")),
        "{result:?}"
    );
    assert_eq!(empty.left(), Vec::<String>::new());
}

#[test]
fn gopls_is_built_in_its_pinned_version_and_kept_only_with_the_pinned_modules() {
    let go = |sum: &str| {
        format!(
            "case \"$1\" in\n\
             install) [ \"$2\" = golang.org/x/tools/gopls@v9.9.9 ] || exit 1\n\
             printf '#!/bin/sh\\n' > \"$GOBIN/gopls\"; chmod 755 \"$GOBIN/gopls\";;\n\
             version) printf '\\tmod\\tgolang.org/x/tools/gopls\\tv9.9.9\\t{sum}\\n';;\nesac"
        )
    };
    let pin = Pin {
        version: "v9.9.9",
        origin: Origin::Go {
            module: "golang.org/x/tools/gopls",
            sums: &[("golang.org/x/tools/gopls", "v9.9.9", "h1:good=")],
        },
        ..*Tool::Gopls.pin()
    };
    let good = bench("gopls", &[("go", &go("h1:good="))], &[]);
    good.run(Tool::Gopls, &pin).0.unwrap();
    let forged = bench("gopls-forged", &[("go", &go("h1:other="))], &[]);
    let result = forged.run(Tool::Gopls, &pin).0;
    assert!(matches!(result, Err(InstallError::Checksum { .. })), "{result:?}");
    assert_eq!(forged.left(), Vec::<String>::new());
}

#[test]
fn ruby_lsp_is_installed_from_checked_gems_for_the_ruby_of_the_project() {
    let ruby = "if [ \"$1\" = -e ] && [ $# = 2 ]; then printf '3.4.1 3.4.0-test'; exit; fi\n\
                while [ \"$1\" != --install-dir ]; do shift; done\n\
                mkdir -p \"$2/bin\"; shift 4\n\
                for gem in \"$@\"; do [ -f \"$gem\" ] || exit 1; done\n\
                bin=\"${GEM_PATH%%:*}/bin/ruby-lsp\"; printf '#!/bin/sh\\n' > \"$bin\"; chmod 755 \"$bin\"";
    let gem = Gem {
        name: "ruby-lsp",
        version: "0.0.1",
        sha256: sha256(b"gem"),
    };
    let pin = |gem: Gem| Pin {
        origin: Origin::Gems(vec![gem].leak()),
        ..*Tool::RubyLsp.pin()
    };
    let bench = bench("ruby", &[("ruby", ruby)], &[(&gem.url(), b"gem")]);
    let path = bench.run(Tool::RubyLsp, &pin(gem)).0.unwrap();
    let folder = installed::folder(&bench.dir.join("tools"), Tool::RubyLsp, Some("3.4.0-test"));
    assert_eq!(path, folder.join("bin/ruby-lsp"));
    assert!(folder.join("Gemfile").is_file());
    installed::remove(&bench.dir.join("tools"), Tool::RubyLsp).unwrap();
    let forged = Gem {
        sha256: sha256(b"other"),
        ..gem
    };
    let result = bench.run(Tool::RubyLsp, &pin(forged)).0;
    assert!(matches!(result, Err(InstallError::Checksum { .. })), "{result:?}");
}

#[test]
fn csharp_ls_is_installed_by_dotnet_from_the_checked_package_alone() {
    let dotnet = "if [ \"$1\" = --list-runtimes ]; then echo 'Microsoft.NETCore.App 11.0.0 [/x]'; exit; fi\n\
                  [ \"$3\" = csharp-ls ] || exit 1\ngrep -q '<clear />' \"$9\" || exit 1\n\
                  [ -f feed/csharp-ls.0.30.0.nupkg ] || { echo 'no package'; exit 1; }\n\
                  printf '#!/bin/sh\\n' > \"$7/csharp-ls\"; chmod 755 \"$7/csharp-ls\"";
    let url = "https://api.nuget.org/v3-flatcontainer/csharp-ls/0.30.0/csharp-ls.0.30.0.nupkg";
    let bench = bench("dotnet", &[("dotnet", dotnet)], &[(url, b"nupkg")]);
    let pin = Pin {
        version: "0.30.0",
        origin: Origin::Nuget {
            package: "csharp-ls",
            sha256: sha256(b"nupkg"),
        },
        ..*Tool::CsharpLs.pin()
    };
    bench.run(Tool::CsharpLs, &pin).0.unwrap();
    assert_eq!(bench.left(), ["csharp-ls"]);
}
