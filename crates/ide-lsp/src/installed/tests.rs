use std::os::unix::fs::PermissionsExt;

use super::*;

/// Writes the executable `path` running `body`.
pub(crate) fn script(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Puts a stand-in for the pinned version of `tool` running `body` into `tools`; returns its program.
pub(crate) fn put(tools: &Path, tool: Tool, body: &str) -> PathBuf {
    let program = folder(tools, tool, None).join(tool.pin().program);
    script(&program, body);
    program
}

fn scratch(name: &str) -> ide_core::testing::Scratch {
    ide_core::testing::scratch(&format!("lsp-installed-{name}"))
}

#[test]
fn the_pinned_version_wins_over_an_earlier_one_and_that_over_an_unpinned_one() {
    let tools = scratch("order");
    assert_eq!(installed_program(&tools, Tool::Gopls), None);
    script(&tools.join("bin/gopls"), "");
    assert_eq!(installed_program(&tools, Tool::Gopls), Some(tools.join("bin/gopls")));
    assert_eq!(installation(&tools, Tool::Gopls).unwrap().version, None);
    let earlier = tools.join("gopls/v0.1.0/gopls");
    script(&earlier, "");
    assert_eq!(installed_program(&tools, Tool::Gopls), Some(earlier));
    assert_eq!(pinned(&tools, Tool::Gopls, None, None), None, "an update is due");
    assert_eq!(
        installation(&tools, Tool::Gopls).unwrap().version.as_deref(),
        Some("v0.1.0")
    );
    let current = put(&tools, Tool::Gopls, "");
    assert_eq!(installed_program(&tools, Tool::Gopls), Some(current));
    assert_eq!(
        installation(&tools, Tool::Gopls).unwrap().version.as_deref(),
        Some(Tool::Gopls.pin().version)
    );
}

#[test]
fn a_tool_built_for_a_toolchain_serves_only_that_one() {
    let tools = scratch("variant");
    let program = folder(&tools, Tool::RubyLsp, Some("4.0.0-arm64")).join("bin/ruby-lsp");
    script(&program, "");
    assert_eq!(
        super::program(&tools, Tool::RubyLsp, Some("4.0.0-arm64"), None),
        Some(program)
    );
    assert_eq!(super::program(&tools, Tool::RubyLsp, Some("3.4.0-arm64"), None), None);
}

#[test]
fn one_package_brings_the_programs_of_several_languages() {
    let tools = scratch("programs");
    let json = put(&tools, Tool::VscodeServers, "");
    let css = json.with_file_name("vscode-css-language-server");
    let find = || super::program(&tools, Tool::VscodeServers, None, Some("vscode-css-language-server"));
    assert_eq!(find(), None);
    script(&css, "");
    assert_eq!(find(), Some(css));
}

#[test]
fn the_launcher_of_jdtls_is_found_whatever_its_version() {
    let tools = scratch("jdtls");
    let plugins = tools.join("jdtls/1.0.0/plugins");
    fs::create_dir_all(&plugins).unwrap();
    fs::write(plugins.join("org.eclipse.equinox.launcher.cocoa.macosx_1.jar"), "").unwrap();
    assert_eq!(installed_program(&tools, Tool::Jdtls), None);
    let launcher = plugins.join("org.eclipse.equinox.launcher_9.9.jar");
    fs::write(&launcher, "").unwrap();
    assert_eq!(installed_program(&tools, Tool::Jdtls), Some(launcher));
}

#[test]
fn sweeping_removes_what_the_pinned_version_replaced_and_keeps_what_still_serves() {
    let tools = scratch("sweep");
    script(&tools.join("taplo/0.1.0/taplo"), "");
    script(&tools.join("marksman/2020-01-01/marksman"), "");
    put(&tools, Tool::Taplo, "");
    script(&tools.join("bin/gopls"), "");
    script(&tools.join("bin/own-server"), "");
    put(&tools, Tool::Gopls, "");
    script(&tools.join("node_modules/.bin/vtsls"), "");
    let fresh = Staging::new(&tools, "taplo").unwrap();
    sweep(&tools);
    assert!(!tools.join("taplo/0.1.0").exists() && pinned(&tools, Tool::Taplo, None, None).is_some());
    assert!(tools.join("marksman/2020-01-01").exists(), "nothing replaces it yet");
    assert!(!tools.join("bin/gopls").exists() && tools.join("bin/own-server").exists());
    assert!(tools.join("node_modules").exists(), "vtsls still runs from there");
    assert!(fresh.0.exists(), "an installation may run");
    put(&tools, Tool::Vtsls, "");
    sweep(&tools);
    assert!(!tools.join("node_modules").exists());
}

#[test]
fn removing_a_tool_takes_every_version_and_what_only_it_needs() {
    let tools = scratch("remove");
    fs::create_dir_all(tools.join("jdtls/1.0.0")).unwrap();
    put(&tools, Tool::Jdk, "");
    script(&tools.join("bin/gopls"), "");
    put(&tools, Tool::Gopls, "");
    remove(&tools, Tool::Jdtls).unwrap();
    remove(&tools, Tool::Gopls).unwrap();
    assert!(!tools.join("jdtls").exists() && !tools.join("jdk").exists());
    assert_eq!(installed_program(&tools, Tool::Gopls), None);
    remove(&tools, Tool::Gopls).unwrap();
}

#[test]
fn an_installation_tells_the_bytes_it_takes() {
    let tools = scratch("size");
    let program = put(&tools, Tool::Taplo, "");
    let bytes = fs::metadata(&program).unwrap().len();
    let installed = installation(&tools, Tool::Taplo).unwrap();
    assert_eq!(installed.size, Some(bytes));
    note_size(&folder(&tools, Tool::Taplo, None)).unwrap();
    assert_eq!(
        installation(&tools, Tool::Taplo),
        Some(installed),
        "as noted when it was made"
    );
}

#[test]
fn a_staging_folder_belongs_to_one_installation_and_goes_with_it() {
    let tools = scratch("staging");
    let (first, second) = (Staging::new(&tools, "x").unwrap(), Staging::new(&tools, "x").unwrap());
    assert_ne!(first.0, second.0);
    let path = first.dir("tool").unwrap();
    drop(first);
    assert!(!path.exists() && second.0.exists());
}
