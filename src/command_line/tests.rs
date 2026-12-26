//! The installed command: what the app writes over and what it leaves alone.

use std::fs::Permissions;

use ide_core::testing::scratch;

use super::*;

/// The command as the versions before `--wait` wrote it.
fn first_form(bundle_id: &str) -> String {
    format!(
        "#!/bin/sh\n# Installed by {}; opens folders and files in it.\n[ \"$#\" -eq 0 ] && set -- .\n\
         for target in \"$@\"; do\n  case \"$target\" in /*) ;; *) target=\"$PWD/$target\" ;; esac\n  \
         open -b {bundle_id} \"$target\" || exit $?\ndone\n",
        ide_product::NAME
    )
}

/// Programs of the user's that open files in the app and look like its command.
fn foreign() -> [String; 3] {
    let opens = "open -b local.example \"$1\"\n";
    [
        format!("#!/bin/sh\n{opens}"),
        format!("#!/bin/sh\n# Installed by Homebrew\n{opens}"),
        format!("#!/bin/sh\n# In place of this one:\n{}\n{opens}", header()),
    ]
}

#[test]
fn the_script_is_valid_shell_and_names_the_bundle() {
    let dir = scratch("syntax");
    let path = dir.join("cmd");
    std::fs::write(&path, script("local.example")).unwrap();
    let status = std::process::Command::new("/bin/sh")
        .arg("-n")
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    assert!(script("local.example").contains("open -b local.example"));
}

#[test]
fn a_command_of_an_earlier_version_is_brought_up_to_date() {
    let dir = scratch("renewed");
    let path = dir.join("cmd");
    assert!(!renew(&path, "local.example").unwrap());
    std::fs::write(&path, first_form("local.example")).unwrap();
    std::fs::set_permissions(&path, Permissions::from_mode(0o755)).unwrap();
    assert!(!renew(&path, "local").unwrap());
    assert!(renew(&path, "local.example").unwrap());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), script("local.example"));
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o755);
    assert!(!renew(&path, "local.example").unwrap());
}

#[test]
fn a_command_of_another_build_or_of_the_users_is_not_brought_up_to_date() {
    let dir = scratch("kept");
    let path = dir.join("cmd");
    for kept in foreign().into_iter().chain([script("local.example.debug")]) {
        std::fs::write(&path, &kept).unwrap();
        assert!(!renew(&path, "local.example").unwrap());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), kept);
    }
}

#[test]
fn a_command_the_user_wrote_is_never_replaced() {
    let dir = scratch("foreign");
    let path = dir.join("bin/cmd");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    for mine in foreign() {
        std::fs::write(&path, &mine).unwrap();
        assert!(matches!(
            write_command(&path, "local.example"),
            Err(Refusal::Foreign(_))
        ));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), mine);
    }
    std::fs::write(&path, first_form("local.other")).unwrap();
    write_command(&path, "local.example").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), script("local.example"));
}

#[test]
fn a_program_that_is_no_text_or_cannot_be_read_is_never_replaced() {
    let dir = scratch("binary");
    let path = dir.join("cmd");
    std::fs::write(&path, [0xCF, 0xFA, 0xED, 0xFE]).unwrap();
    assert!(matches!(
        write_command(&path, "local.example"),
        Err(Refusal::Foreign(_))
    ));
    assert_eq!(std::fs::read(&path).unwrap(), [0xCF, 0xFA, 0xED, 0xFE]);
    assert!(matches!(write_command(&dir, "local.example"), Err(Refusal::Io(_))));
}

#[test]
fn our_own_command_is_written_executable_and_replaced_on_reinstall() {
    let dir = scratch("own");
    let path = dir.join("bin/cmd");
    write_command(&path, "local.one").unwrap();
    write_command(&path, "local.two").unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("local.two") && !text.contains("local.one"));
    let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&path).unwrap().permissions());
    assert_eq!(mode & 0o777, 0o755);
}

#[test]
fn a_link_stays_a_link_and_the_program_behind_it_keeps_who_may_use_it() {
    let dir = scratch("linked");
    let (link, program) = (dir.join("cmd"), dir.join("dotfiles-cmd"));
    std::fs::write(&program, script("local.one")).unwrap();
    std::fs::set_permissions(&program, Permissions::from_mode(0o700)).unwrap();
    std::os::unix::fs::symlink("dotfiles-cmd", &link).unwrap();
    write_command(&link, "local.two").unwrap();
    assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
    assert!(std::fs::read_to_string(&program).unwrap().contains("local.two"));
    let mode = || std::fs::metadata(&program).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(), 0o700);
    std::fs::remove_file(&program).unwrap();
    assert!(matches!(write_command(&link, "local.three"), Err(Refusal::Io(_))));
    assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
    assert!(!program.exists());
}

#[test]
fn a_failed_write_leaves_the_command_as_it_was() {
    let dir = scratch("whole");
    let path = dir.join("cmd");
    write_command(&path, "local.one").unwrap();
    std::fs::set_permissions(dir.path(), Permissions::from_mode(0o500)).unwrap();
    let outcome = write_command(&path, "local.two");
    std::fs::set_permissions(dir.path(), Permissions::from_mode(0o700)).unwrap();
    assert!(matches!(outcome, Err(Refusal::Io(_))));
    assert!(std::fs::read_to_string(&path).unwrap().contains("local.one"));
}

mod calls;
