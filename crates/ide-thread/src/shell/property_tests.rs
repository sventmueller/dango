//! Reading ends without a panic whatever the text, and a command that could not be understood always asks.

use std::path::Path;

use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};

use super::*;

fn config() -> Config {
    Config {
        cases: 512,
        rng_seed: RngSeed::Fixed(0x005e_1150),
        ..Config::default()
    }
}

/// Text made of the pieces shell syntax is made of, in any order.
fn soup() -> impl Strategy<Value = String> {
    let piece = prop::sample::select(vec![
        "a",
        "b=",
        "ä",
        " ",
        " ",
        "\t",
        "\n",
        "\r",
        "\\",
        "\\\n",
        "'",
        "\"",
        "`",
        "$",
        "$(",
        "((",
        "$((",
        "${",
        "$'",
        "(",
        ")",
        "))",
        "{",
        "}",
        "{a,b}",
        "[",
        "]",
        "[[ ",
        " ]]",
        "=~ ",
        ";",
        ";;",
        "&",
        "&&",
        "|",
        "||",
        "<",
        ">",
        "<<",
        "<<-",
        "<<<",
        "<<EOF\n",
        "<<'EOF'\n",
        "\nEOF\n",
        "<(",
        ">&",
        "2>",
        "#",
        "!",
        "=",
        "~",
        "*",
        "@",
        ":-",
        "%",
        "/",
        "if ",
        "then ",
        "else ",
        "elif ",
        "fi ",
        "for ",
        "in ",
        "do ",
        "done ",
        "while ",
        "case ",
        "esac ",
        "function ",
        "time ",
        "eval ",
        "bash -c ",
        "env -S ",
        "sudo ",
        "-nu ",
        "nice -5 ",
        "xargs ",
        "git ",
        "reset ",
        "--hard ",
        "clean ",
        "-fe ",
        "-- ",
        "x() ",
    ]);
    prop::collection::vec(piece, 0..60).prop_map(|pieces| pieces.concat())
}

fn check(command: &str) -> Result<(), TestCaseError> {
    let reading = Reading::of(command);
    prop_assert!(reading.is_understood() || reading.always_asks().is_some());
    prop_assert!(reading.is_understood() || !reading.is_known());
    let entered = reading.steps().iter().filter(|step| **step == Step::Enter).count();
    let left = reading.steps().iter().filter(|step| **step == Step::Leave).count();
    prop_assert_eq!(entered, left);
    output_files(command, Path::new("/repo"));
    Ok(())
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn pieces_of_shell_syntax_in_any_order_are_read_to_an_end(command in soup()) {
        check(&command)?;
    }

    #[test]
    fn any_text_is_read_to_an_end(command in "\\PC{0,200}") {
        check(&command)?;
    }

    #[test]
    fn quoted_arguments_come_out_as_they_went_in(arguments in prop::collection::vec("[^\0]{0,20}", 1..5)) {
        let line: Vec<String> = arguments.iter().map(|text| ide_core::shell_quote::quote(text)).collect();
        let reading = Reading::of(&format!("run {}", line.join(" ")));
        prop_assert!(reading.is_understood());
        let read: Vec<String> = reading.calls().flat_map(Call::texts).skip(1).take(arguments.len()).collect();
        prop_assert_eq!(read, arguments);
    }
}

#[test]
fn deep_nesting_ends_and_is_not_understood() {
    for (open, close) in [
        ("$(", ")"),
        ("( ", ")"),
        ("{ ", "; }"),
        ("\"${x:-", "}\""),
        ("\"$(", ")\""),
        ("if a; then ", "; fi"),
        ("f() { ", "; }"),
        ("eval ", ""),
        ("<(", ")"),
    ] {
        let command = format!("{}a{}", open.repeat(5000), close.repeat(5000));
        assert!(!Reading::of(&command).is_understood(), "{open}");
    }
}
