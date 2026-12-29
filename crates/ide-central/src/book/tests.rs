use ide_core::testing::Scratch;

use super::*;

fn projects() -> Vec<(String, PathBuf)> {
    vec![("a".into(), "/w/a".into()), ("b".into(), "/w/b".into())]
}

fn open(dir: &Scratch) -> std::io::Result<Book> {
    Book::open(dir.path().join("server-central.json"), || "new".into())
}

#[test]
fn the_id_the_switch_and_the_choice_outlive_a_restart() {
    let dir = Scratch::new("central-book");
    let mut book = Book::open(dir.path().join("server-central.json"), || "first".into()).unwrap();
    assert!(book.is_on() && book.sees("a", Path::new("/w/a")) && book.sees("later", Path::new("/w/later")));
    book.switch(false).unwrap();
    book.choose(
        VisibleProjects::All {
            except: vec!["a".into()],
        },
        &projects(),
    )
    .unwrap();
    let book = open(&dir).unwrap();
    assert_eq!((book.central(), book.is_on()), ("first", false));
    assert!(!book.sees("a", Path::new("/w/a")) && book.sees("b", Path::new("/w/b")));
    assert_eq!(
        book.visible(&projects()),
        VisibleProjects::All {
            except: vec!["a".into()]
        }
    );
}

#[test]
fn only_the_chosen_projects_count_and_no_later_one() {
    let dir = Scratch::new("central-only");
    let mut book = open(&dir).unwrap();
    book.choose(
        VisibleProjects::Only {
            projects: vec!["b".into(), "gone".into()],
        },
        &projects(),
    )
    .unwrap();
    assert!(book.sees("b", Path::new("/w/b")));
    assert!(!book.sees("a", Path::new("/w/a")) && !book.sees("later", Path::new("/w/later")));
    assert_eq!(
        book.visible(&projects()),
        VisibleProjects::Only {
            projects: vec!["b".into()]
        }
    );
}

#[test]
fn a_project_taken_out_stays_out_when_it_comes_back_under_a_new_id() {
    let dir = Scratch::new("central-again");
    let mut book = open(&dir).unwrap();
    book.choose(
        VisibleProjects::All {
            except: vec!["a".into()],
        },
        &projects(),
    )
    .unwrap();
    assert!(!book.sees("a2", Path::new("/w/a")));
    let without = &projects()[1..];
    book.choose(
        VisibleProjects::All {
            except: vec!["b".into()],
        },
        without,
    )
    .unwrap();
    assert!(
        !book.sees("a2", Path::new("/w/a")),
        "also after a choice while it was away"
    );
    book.choose(VisibleProjects::All { except: Vec::new() }, &projects())
        .unwrap();
    assert!(book.sees("a", Path::new("/w/a")), "until the user takes it back");
}

#[test]
fn folders_with_credentials_are_never_visible() {
    let dir = Scratch::new("central-keys");
    let mut book = open(&dir).unwrap();
    let keys = vec![("k".to_owned(), PathBuf::from("/Users/me/.ssh"))];
    book.choose(
        VisibleProjects::Only {
            projects: vec!["k".into()],
        },
        &keys,
    )
    .unwrap();
    assert!(!book.sees("k", Path::new("/Users/me/.ssh")));
    let held = [
        "/Users/me/.SSH/old",
        "/Users/me/.aws",
        "/home/me/.config/gcloud/logs",
        "/Users/me/Library/Keychains",
    ];
    for folder in held {
        assert!(holds_credentials(Path::new(folder)), "{folder}");
    }
    for folder in [
        "/Users/me",
        "/Users/me/.config",
        "/Users/me/ssh",
        "/Users/me/credentials-service",
    ] {
        assert!(!holds_credentials(Path::new(folder)), "{folder}");
    }
}

#[test]
fn a_damaged_file_is_made_up_for_by_its_copy_and_never_by_a_new_one() {
    let dir = Scratch::new("central-damaged");
    let file = dir.path().join("server-central.json");
    let mut book = Book::open(file.clone(), || "first".into()).unwrap();
    book.choose(VisibleProjects::Only { projects: Vec::new() }, &projects())
        .unwrap();
    for damaged in ["{", ""] {
        std::fs::write(&file, damaged).unwrap();
        let book = open(&dir).unwrap();
        assert_eq!(book.central(), "first");
        assert!(!book.sees("a", Path::new("/w/a")));
    }
    std::fs::write(&file, "{").unwrap();
    std::fs::write(copy_of(&file), "{").unwrap();
    assert!(open(&dir).is_err());
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "{",
        "it stays for a version that reads it"
    );
}

#[test]
fn one_that_moved_here_sees_what_the_user_chose_for_it_here() {
    let folder = ide_core::testing::scratch("central-moved-in");
    let file = folder.path().join("central.json");
    let mut book = Book::open(file.clone(), || "own".into()).unwrap();
    let projects = [("a".to_owned(), "/a".into()), ("b".to_owned(), "/b".into())];
    let settings = Settings {
        central: "moved".into(),
        on: true,
        quiet: None,
    };
    book.move_in(&settings, &["b".into()], &projects).unwrap();
    let mut book = Book::open(file, || "own".into()).unwrap();
    assert_eq!(book.central(), "moved");
    assert!(book.sees("b", Path::new("/b")) && !book.sees("a", Path::new("/a")));
    book.begin_anew("new".into()).unwrap();
    assert!(!book.sees("b", Path::new("/b")) && book.is_on());
}
