//! The system's bash and the parser agree on what a command line runs. The command lines are made of three harmless
//! functions alone, and `PATH` leads nowhere, so that bash can run no program at all.

use std::process::{Command, Stdio};

use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};

use super::*;

/// The functions the command lines call: each writes its name, the number of its arguments and these to descriptor 9 in
/// one piece, as several may run at once; `z` fails.
const FUNCTIONS: &str = r#"
note() { local IFS=$'\037'; printf '%s\036' "$*" >&9; }
x() { note x $# "$@"; }
y() { note y $# "$@"; }
z() { note z $# "$@"; return 1; }
exec 9>&1 1>/dev/null
"#;

/// What bash runs for `command`, as the names and arguments of the functions called, and what it complained about.
fn run(command: &str) -> (Vec<Vec<String>>, String) {
    let output = Command::new("/bin/bash")
        .args(["--noprofile", "--norc", "-c"])
        .arg(format!("{FUNCTIONS}{command}\nwait"))
        .env_clear()
        .env("PATH", "/nonexistent")
        .current_dir("/")
        .stdin(Stdio::null())
        .output()
        .expect("bash runs");
    let calls = String::from_utf8_lossy(&output.stdout)
        .split_terminator('\u{1e}')
        .map(|call| {
            let mut fields: Vec<String> = call.split('\u{1f}').map(str::to_string).collect();
            let count = fields.remove(1);
            assert_eq!(count, (fields.len() - 1).to_string(), "{call:?}");
            fields
        })
        .collect();
    (calls, String::from_utf8_lossy(&output.stderr).into_owned())
}

fn word() -> impl Strategy<Value = &'static str> + Clone {
    prop::sample::select(vec![
        "a",
        "a#b",
        "'b  c'",
        "\"d e\"",
        "f\\ g",
        "\\#",
        "\\'",
        "\"it's\"",
        "'#'",
        "$'h\\ti\\''",
        "\"j\\\"k\\\\\"",
        "l\\\nm",
        "\"n\\\no\"",
        "''",
        "do",
        "}",
        "p=q",
        "\"$(y in)\"",
        "\"`y back`\"",
        "$((1 + (2 * 3)))",
        "${none:-r}",
        "\"${none:-\"$(y nested)\"}\"",
        "$(y one; (y two))",
        ">/dev/null",
        "2>&1",
        "</dev/null",
        "<<< 's t'",
        "<<< \"$(y string)\"",
    ])
}

/// A command line of one or more commands, each with the separator behind it.
fn commands() -> impl Strategy<Value = String> {
    let name = prop::sample::select(vec!["x", "y", "z", "\\x", "'y'", "A=1 x", "x\\\n"]);
    let simple = (name, prop::collection::vec(word(), 0..4)).prop_map(|(name, words)| {
        let mut command = name.to_string();
        for word in words {
            command.push(' ');
            command.push_str(word);
        }
        command
    });
    let end = prop::sample::select(vec![
        "; ",
        "\n",
        " & ",
        " # don't; y \"\n",
        " <<'EOF'\nit's $(y quoted)\ny text\nEOF\n",
        " <<EOF\nit's $(y here) \\$(y escaped)\nEOF\n",
        " <<-EOF && y after\n\tone\n\tEOF\n",
    ]);
    let line = (simple.clone(), end).prop_map(|(command, end)| format!("{command}{end}"));
    line.prop_recursive(4, 24, 3, move |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 1..4).prop_map(|lines| lines.concat()),
            (
                simple.clone(),
                prop::sample::select(vec![" && ", " || ", " | ", " &&\n", " |\n"]),
                inner.clone()
            )
                .prop_map(|(command, joint, line)| format!("{command}{joint}{line}")),
            inner.clone().prop_map(|line| format!("( {line} )\n")),
            inner.clone().prop_map(|line| format!("{{ ! {line} }}\n")),
            inner.clone().prop_map(|line| format!("{{ {line} }} 2>&1; ")),
            (inner.clone(), inner.clone(), inner.clone())
                .prop_map(|(a, b, c)| format!("if {a} then {b} else {c} fi; ")),
            inner
                .clone()
                .prop_map(|line| format!("for i in 1 '2 3'; do {line} done\n")),
            (inner.clone(), inner).prop_map(|(a, b)| format!("case a in b) {a} ;; (a|c) {b} esac\n")),
        ]
    })
}

/// Whether the call with these words may be the one bash made with `ran`: every known word before the first unknown one
/// is the same, and without an unknown one all are.
fn may_be(call: &Call, ran: &[String]) -> bool {
    let words: Vec<Option<String>> = call.words.iter().map(Word::value).collect();
    let known = words.iter().take_while(|word| word.is_some()).count();
    let same = words.iter().flatten().take(known).eq(ran.iter().take(known));
    same && (known < words.len() || words.len() == ran.len())
}

proptest! {
    #![proptest_config(Config { cases: 128, rng_seed: RngSeed::Fixed(0x00ba_5509), ..Config::default() })]

    #[test]
    fn everything_bash_runs_is_among_the_commands_read(command in commands()) {
        let (ran, complaints) = run(&command);
        prop_assert!(!complaints.contains("syntax error"), "{complaints}");
        prop_assert!(!ran.is_empty());
        let reading = Reading::of(&command);
        prop_assert!(reading.is_understood());
        for call in &ran {
            prop_assert!(reading.calls().any(|read| may_be(read, call)), "bash ran {call:?}");
        }
    }
}

#[test]
fn bash_runs_what_the_parser_reads_where_the_two_once_differed() {
    for (command, expected) in [
        ("x # don't\ny b", vec![vec!["x"], vec!["y", "b"]]),
        ("x <<'EOF'\nit's\nEOF\ny b", vec![vec!["x"], vec!["y", "b"]]),
        ("x \\\na\\\nb", vec![vec!["x", "ab"]]),
        ("x a#b $'c\\'d' \"e\\\"f\"", vec![vec!["x", "a#b", "c'd", "e\"f"]]),
    ] {
        let read: Vec<Vec<String>> = Reading::of(command).calls().map(Call::texts).collect();
        assert_eq!(read, expected, "{command}");
        assert_eq!(run(command).0, expected, "{command}");
    }
}
