use super::*;
use crate::rights::{Decision, Request};
use ide_core::testing::{Scratch, scratch, script};
use ide_extension_wire::{FileCall, FileError, Status};
use ide_net::{Download, Reply};
use serde_json::{Value, json};
use std::io;

struct User(Access, String);

impl App for User {
    fn access(&self, _: &Path) -> Access {
        self.0
    }

    fn environment(&self) -> Vec<(String, String)> {
        vec![("PATH".into(), self.1.clone()), ("MY_TOKEN".into(), "x".into())]
    }

    fn settings(&self, _: &Path, query: &SettingsQuery) -> Value {
        if query.key.as_deref() == Some("birch-server") {
            json!({"settings": {"a": 1}})
        } else {
            Value::Null
        }
    }

    fn status(&self, _: &ExtensionId, _: &str, _: &Status) {}

    fn ask(&self, _: Request) {}

    fn stop(&self, _: &ExtensionId) {}
}

/// A host that sends the same file for every address.
struct Same(Vec<u8>);

impl Net for Same {
    fn get(&self, _: &str, _: &str) -> io::Result<Download> {
        Err(io::Error::other("only single requests"))
    }

    fn once(&self, _: &ide_net::Request) -> io::Result<Reply> {
        Ok(Reply {
            status: 200,
            headers: Vec::new(),
            length: None,
            body: Box::new(io::Cursor::new(self.0.clone())),
        })
    }
}

struct Stage {
    dir: Scratch,
    tools: Tools,
    folder: Folder,
    extension: ExtensionId,
}

impl Stage {
    fn new(access: Access, page: &[u8], rights: &[(Right, Decision)]) -> Stage {
        let dir = scratch("calls");
        for name in ["bin", "project"] {
            std::fs::create_dir(dir.join(name)).unwrap();
        }
        let extension = ExtensionId::new("birch").unwrap();
        let kept = Rights::open(dir.join("rights.json"), Box::new(|_| {})).unwrap();
        kept.decide(&extension, rights).unwrap();
        let supervisor = Supervisor::new();
        let tools = Tools {
            app: Arc::new(User(access, dir.join("bin").display().to_string())),
            net: Box::new(Same(page.to_vec())),
            rights: kept,
            node: Resolver::new(&supervisor, dir.join("tools")),
            supervisor,
            root: dir.join("extensions"),
        };
        let folder = Folder::new(&dir.join("extensions/work/birch")).unwrap();
        Stage {
            dir,
            tools,
            folder,
            extension,
        }
    }

    fn answer(&self, wanted: HostCall) -> Answered {
        let caller = Caller {
            tools: &self.tools,
            extension: &self.extension,
            folder: &self.folder,
            workspace: &self.dir.join("project"),
            cancel: &Cancel::new(),
        };
        caller.answer(wanted, Vec::new())
    }

    /// Why `wanted` failed.
    fn refused(&self, wanted: HostCall) -> String {
        match self.answer(wanted).0 {
            HostAnswer::Failed(why) => why,
            other => panic!("not refused: {other:?}"),
        }
    }
}

fn download(path: &str, archive: Archive) -> HostCall {
    HostCall::Download {
        url: "https://a.example/file".into(),
        path: path.into(),
        archive,
    }
}

fn run(program: &str) -> HostCall {
    HostCall::Run(ide_extension_wire::Command {
        program: program.into(),
        args: vec!["there".into()],
        env: vec![("GREETING".into(), "hello".into())],
    })
}

fn host() -> (Right, Decision) {
    (Right::Host("a.example".into()), Decision::Allowed)
}

#[test]
fn nothing_runs_for_a_folder_that_is_not_trusted() {
    for access in [Access::Untrusted, Access::Remote] {
        let stage = Stage::new(access, b"", &[host()]);
        assert!(stage.refused(download("a", Archive::Plain)).contains("not trusted"));
        assert!(stage.refused(run("tool")).contains("not trusted"));
        assert!(
            stage
                .refused(HostCall::ReadProject { path: "a".into() })
                .contains("not trusted")
        );
    }
}

#[test]
fn a_download_lands_in_the_work_folder_and_nowhere_else() {
    let zip = crate::zip::testing::zip(&[("bin/tool", 0o100_755, b"#!/bin/sh\necho \"$GREETING $1$MY_TOKEN\"\n")]);
    let stage = Stage::new(
        Access::Trusted,
        &zip,
        &[host(), (Right::OwnPrograms, Decision::Allowed)],
    );
    assert_eq!(stage.answer(download("new/tool", Archive::Zip)).0, HostAnswer::Done);
    let (answer, printed) = stage.answer(run("new/tool/bin/tool"));
    assert!(matches!(answer, HostAnswer::Ran { status: Some(0), .. }), "{answer:?}");
    assert_eq!(printed, b"hello there\n", "without the token");
    for path in ["../out", "/tmp/out", "new/../../out"] {
        stage.refused(download(path, Archive::Zip));
    }
    assert!(!stage.dir.join("extensions/work/out").exists());
    let kept = std::fs::read_dir(stage.dir.join("extensions/downloads/birch")).unwrap();
    assert_eq!(kept.count(), 0, "nothing is left over");
}

#[test]
fn what_the_user_refused_does_not_happen() {
    let refused = [
        (Right::Host("a.example".into()), Decision::Refused),
        (Right::Program("tool".into()), Decision::Refused),
        (Right::Npm("birch-server".into()), Decision::Refused),
    ];
    let stage = Stage::new(Access::Trusted, b"x", &refused);
    script(&stage.dir.join("bin"), "tool", "touch \"$0.ran\"");
    assert!(stage.refused(download("a", Archive::Plain)).contains("a.example"));
    assert!(stage.refused(run("tool")).contains("did not allow"));
    assert!(!stage.dir.join("bin/tool.ran").exists());
    assert_eq!(
        stage.answer(HostCall::Which { name: "tool".into() }).0,
        HostAnswer::Maybe(None)
    );
    let install = HostCall::NpmInstall {
        package: "birch-server".into(),
        version: "1.0.0".into(),
    };
    assert!(stage.refused(install).contains("birch-server"));
}

#[test]
fn an_npm_package_is_installed_outside_and_copied_in() {
    let allowed = [(Right::Npm("birch-server".into()), Decision::Allowed)];
    let stage = Stage::new(Access::Trusted, b"", &allowed);
    let bin = stage.dir.join("bin");
    script(&bin, "node", "echo v22.0.0");
    script(
        &bin,
        "npm",
        "for a; do case $a in --ignore-scripts) ok=1;; esac; done\n[ \"$ok\" ] || exit 1\n/bin/mkdir -p \
         node_modules/birch-server\necho '{\"version\":\"1.0.0\"}' > node_modules/birch-server/package.json",
    );
    let package = || "birch-server".to_string();
    assert_eq!(
        stage.answer(HostCall::NpmInstalled { package: package() }).0,
        HostAnswer::Maybe(None)
    );
    let install = HostCall::NpmInstall {
        package: package(),
        version: "1.0.0".into(),
    };
    assert_eq!(stage.answer(install).0, HostAnswer::Done);
    let installed = stage.answer(HostCall::NpmInstalled { package: package() }).0;
    assert_eq!(installed, HostAnswer::Maybe(Some("1.0.0".into())));
}

#[test]
fn the_project_is_read_and_settings_have_defaults() {
    let stage = Stage::new(Access::Trusted, b"", &[]);
    std::fs::write(stage.dir.join("project/a.toml"), "x = 1").unwrap();
    std::fs::write(stage.dir.join("secret"), "x").unwrap();
    std::os::unix::fs::symlink("../secret", stage.dir.join("project/link")).unwrap();
    let read = |path: &str| stage.answer(HostCall::ReadProject { path: path.into() });
    assert_eq!(read("a.toml"), (HostAnswer::Bytes, b"x = 1".to_vec()));
    for path in ["../secret", "link", "/etc/hosts"] {
        assert!(matches!(read(path).0, HostAnswer::Failed(_)), "{path}");
    }
    let settings = |category: &str, key: &str| {
        let wanted = HostCall::Settings {
            category: category.into(),
            key: Some(key.into()),
            place: None,
        };
        stage.answer(wanted).0
    };
    assert_eq!(
        settings("lsp", "birch-server"),
        HostAnswer::Text(r#"{"settings":{"a":1}}"#.into())
    );
    assert_eq!(settings("lsp", "other"), HostAnswer::Text("{}".into()));
    assert_eq!(
        settings("language", "Birch"),
        HostAnswer::Text(r#"{"tab_size":4}"#.into())
    );
    let away = FileCall::Stat {
        path: "../../..".into(),
        follow: true,
    };
    assert_eq!(
        stage.answer(HostCall::File(away)).0,
        HostAnswer::File(Err(FileError::Refused))
    );
}
