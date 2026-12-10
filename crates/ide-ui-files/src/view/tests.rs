use objc2_app_kit::NSEventModifierFlags as Flags;

use super::*;

const COMMANDS: [Command; 12] = [
    Command::OpenBeside,
    Command::OpenBelow,
    Command::OpenAsPreview,
    Command::OpenInBrowserTab,
    Command::NewFile,
    Command::NewFolder,
    Command::Reveal,
    Command::CopyPath,
    Command::CopyRelativePath,
    Command::Rename,
    Command::Trash,
    Command::Delete,
];

#[test]
fn option_opens_beside_and_option_with_shift_lets_the_user_choose_the_pane() {
    assert_eq!(pane_choice(Flags::Option), Some(false));
    assert_eq!(pane_choice(Flags::Option | Flags::Shift), Some(true));
}

#[test]
fn option_with_command_or_control_or_no_option_opens_no_pane() {
    for flags in [
        Flags::empty(),
        Flags::Shift,
        Flags::Option | Flags::Command,
        Flags::Option | Flags::Control,
        Flags::Option | Flags::Shift | Flags::Command,
    ] {
        assert_eq!(pane_choice(flags), None, "{flags:?}");
    }
}

#[test]
fn caps_lock_and_function_keys_do_not_change_what_a_pane_click_does() {
    assert_eq!(pane_choice(Flags::Option | Flags::CapsLock), Some(false));
    assert_eq!(
        pane_choice(Flags::Option | Flags::Shift | Flags::Function | Flags::NumericPad),
        Some(true)
    );
}

#[test]
fn shift_or_command_adds_to_the_selection_and_option_alone_does_not() {
    assert!(adds_to_selection(Flags::Shift));
    assert!(adds_to_selection(Flags::Command));
    assert!(adds_to_selection(Flags::Option | Flags::Shift));
    assert!(!adds_to_selection(Flags::Option));
    assert!(!adds_to_selection(Flags::Control | Flags::CapsLock));
    assert!(!adds_to_selection(Flags::empty()));
}

#[test]
fn only_the_pane_entries_open_beside_the_document_in_front() {
    let entry = |command| MenuEntry::Item {
        title: "",
        command,
        enabled: true,
    };
    let beside: Vec<Command> = COMMANDS.into_iter().filter(|c| opens_beside(&entry(*c))).collect();
    assert_eq!(beside, [Command::OpenBeside, Command::OpenBelow]);
    assert!(!opens_beside(&MenuEntry::Separator));
    assert!(opens_beside(&MenuEntry::Item {
        title: "",
        command: Command::OpenBelow,
        enabled: false,
    }));
}

#[test]
fn each_command_has_an_action_of_its_own() {
    let actions: Vec<Sel> = COMMANDS.into_iter().map(action).collect();
    for (n, one) in actions.iter().enumerate() {
        assert!(actions[n + 1..].iter().all(|other| other != one), "{one:?}");
    }
    assert_eq!(action(Command::OpenBeside), sel!(ideOpenBesideClicked:));
}

#[test]
fn a_row_shows_the_last_part_of_its_path() {
    assert_eq!(row_name(Path::new("/p/src/main.rs")), "main.rs");
    assert_eq!(row_name(Path::new("/p/.gitignore")), ".gitignore");
    assert_eq!(row_name(Path::new("/p/folder/")), "folder");
    assert_eq!(row_name(Path::new("/")), "");
    assert_eq!(row_name(Path::new("/p/..")), "");
}
