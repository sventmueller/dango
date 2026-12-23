use objc2_app_kit::NSEventModifierFlags as Flags;

use super::*;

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
fn a_row_shows_the_last_part_of_its_path() {
    assert_eq!(row_name(Path::new("/p/src/main.rs")), "main.rs");
    assert_eq!(row_name(Path::new("/p/.gitignore")), ".gitignore");
    assert_eq!(row_name(Path::new("/p/folder/")), "folder");
    assert_eq!(row_name(Path::new("/")), "");
    assert_eq!(row_name(Path::new("/p/..")), "");
}
