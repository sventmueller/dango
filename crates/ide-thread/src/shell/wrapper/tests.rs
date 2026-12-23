//! What stands behind a wrapper is found as the wrappers of this system find it.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use proptest::prelude::*;
use proptest::sample::Index;
use proptest::test_runner::{Config, RngSeed};

use super::*;
use crate::shell::{AlwaysAsk, Reading, always_asks};

/// The program of the only command in `command`, whose wrappers must be understood.
fn behind(command: &str) -> Vec<String> {
    let reading = Reading::of(command);
    assert!(reading.is_understood(), "{command}");
    let programs: Vec<Vec<String>> = reading.calls().map(crate::shell::Call::program).collect();
    assert_eq!(programs.len(), 1, "{command}");
    programs.concat()
}

#[test]
fn options_in_one_word_and_attached_values_do_not_hide_the_program() {
    for command in [
        "sudo -nu root rm x",
        "sudo -nuroot rm x",
        "sudo -Eu root -g wheel rm x",
        "sudo --user=root --non-inter rm x",
        "sudo --user root --preserve-env=PATH rm x",
        "sudo --preserve-env rm x",
        "sudo -h host rm x",
        "sudo A=1 -u root B=2 rm x",
        "doas -nu root rm x",
        "env -iu HOME rm x",
        "env -iuHOME A=1 rm x",
        "env --unset=HOME --ignore-signal rm x",
        "env - A=1 rm x",
        "env -iS 'A=1 rm x'",
        "env -S'-u HOME rm' x",
        "env --split-string='rm x'",
        "genv -C / rm x",
        "exec -cla name rm x",
        "nice -5 rm x",
        "nice --5 rm x",
        "nice -n5 rm x",
        "nice --adjustment=5 rm x",
        "timeout -vk 5 --signal=KILL 10 rm x",
        "timeout --foreground 5 nice rm x",
        "xargs -0n 1 -P4 rm x",
        "xargs -0I{} rm x",
        "xargs --max-lines rm x",
        "xargs --max-args 3 --null rm x",
        "stdbuf -oL -e 0 rm x",
        "stdbuf --output=L rm x",
        "setsid -fw rm x",
        "caffeinate -dit 10 rm x",
        "caffeinate -disu -w 7 rm x",
        "/usr/bin/time -lo log rm x",
        "time -p rm x",
        "command -p rm x",
        "nohup -- rm x",
    ] {
        assert_eq!(behind(command), ["rm", "x"], "{command}");
    }
}

#[test]
fn an_option_a_wrapper_does_not_take_makes_the_command_ask() {
    for command in [
        "sudo --unheard-of rm x",
        "sudo -nZ rm x",
        "sudo --pre rm x",
        "sudo --login=x rm x",
        "sudo \"-$OPTION\" root rm x",
        "doas --user root rm x",
        "env -q rm x",
        "env -S 'rm\\_-rf\\_x'",
        "nice -x 5 rm x",
        "timeout --after 5 rm x",
        "xargs -Z 1 rm x",
        "stdbuf -x L rm x",
        "caffeinate --time 5 rm x",
        "time -Z rm x",
        "builtin -x cd",
        "bash -c 'sudo -Z rm x'",
    ] {
        assert_eq!(always_asks(command), Some(AlwaysAsk::NotUnderstood), "{command}");
        assert!(!Reading::of(command).is_known(), "{command}");
    }
}

/// Wrappers that need no rights and leave nothing behind; those that ask on the terminal lack these options below.
const HARMLESS: [&str; 12] = [
    "env", "genv", "nice", "gnice", "timeout", "gtimeout", "xargs", "gxargs", "stdbuf", "nohup", "setsid", "time",
];
const ON_THE_TERMINAL: [&str; 2] = ["-p --interactive", "-o --open-tty"];

fn installed() -> Vec<(PathBuf, &'static Wrapper)> {
    let folders = ["/usr/bin", "/bin", "/opt/homebrew/bin", "/usr/local/bin"];
    (HARMLESS.iter())
        .filter_map(|name| {
            let wrapper = WRAPPERS.iter().find(|wrapper| wrapper.names.contains(name))?;
            Some((*name, wrapper))
        })
        .flat_map(|(name, wrapper)| folders.map(|folder| (Path::new(folder).join(name), wrapper)))
        .filter(|(path, _)| path.is_file())
        .collect()
}

/// One word in front of the program, before it is known which wrapper gets it.
#[derive(Debug, Clone)]
enum Piece {
    /// Letters of its options in one word, with a value behind them or not.
    Letters(Vec<Index>, bool),
    /// A long option, cut to a part of its name, with a value behind it or not.
    Long(Index, Index, bool),
    Word(&'static str),
}

fn piece() -> impl Strategy<Value = Piece> {
    prop_oneof![
        3 => (prop::collection::vec(any::<Index>(), 1..4), any::<bool>())
            .prop_map(|(letters, value)| Piece::Letters(letters, value)),
        2 => (any::<Index>(), any::<Index>(), any::<bool>())
            .prop_map(|(name, length, value)| Piece::Long(name, length, value)),
        3 => prop::sample::select(vec!["5", "5", "5", "X", "A=1", "-5", "--", "-", "--unheard-of"]).prop_map(Piece::Word),
    ]
}

impl Piece {
    fn word(&self, wrapper: &Wrapper) -> String {
        let options = &wrapper.options;
        let names: Vec<&str> = [options.flags, options.attached, options.valued]
            .concat()
            .into_iter()
            .filter(|names| !ON_THE_TERMINAL.contains(names))
            .flat_map(|names| names.split(' '))
            .collect();
        let (long, short): (Vec<&str>, Vec<&str>) = names.into_iter().partition(|name| name.starts_with("--"));
        match self {
            Piece::Letters(letters, value) if !short.is_empty() => {
                let letters: String = letters.iter().map(|letter| &letter.get(&short)[1..]).collect();
                format!("-{letters}{}", if *value { "5" } else { "" })
            }
            Piece::Long(name, length, value) if !long.is_empty() => {
                let name = name.get(&long);
                let length = 3 + length.index(name.len() - 2);
                format!("{}{}", &name[..length], if *value { "=5" } else { "" })
            }
            Piece::Word(word) => (*word).to_string(),
            _ => "5".to_string(),
        }
    }
}

proptest! {
    #![proptest_config(Config { cases: 256, rng_seed: RngSeed::Fixed(0x003a_9912), ..Config::default() })]

    #[test]
    fn the_program_a_wrapper_of_this_system_runs_is_the_one_read(
        wrapper in any::<Index>(),
        pieces in prop::collection::vec(piece(), 0..5),
    ) {
        let installed = installed();
        prop_assume!(!installed.is_empty());
        let (path, wrapper) = wrapper.get(&installed);
        let program = ["/bin/echo", "ran", "it"];
        let mut words: Vec<String> = pieces.iter().map(|piece| piece.word(wrapper)).collect();
        words.extend(program.map(str::to_string));

        let dir = ide_core::testing::scratch("wrappers");
        std::fs::write(dir.join("input"), "in\n")?;
        let output = Command::new(path)
            .args(&words)
            .env_clear()
            .env("PATH", "/nonexistent")
            .current_dir(dir.path())
            .stdin(File::open(dir.join("input"))?)
            .stderr(Stdio::null())
            .output()?;
        let ran = String::from_utf8_lossy(&output.stdout).lines().any(|line| line.starts_with("ran it"));

        let path = path.to_string_lossy();
        let reading = Reading::of_arguments(std::iter::once(&*path).chain(words.iter().map(String::as_str)));
        let read = reading.calls().any(|call| call.program() == program);
        prop_assert!(!ran || !reading.is_understood() || read, "{path} {words:?}");
    }
}
