use super::*;

fn found(path: &str, line: u32, column: Option<u32>, severity: Severity, message: &str) -> Problem {
    Problem {
        path: path.into(),
        line,
        column,
        severity,
        message: message.into(),
    }
}

#[test]
fn rustc_errors_and_warnings_take_the_place_below_their_header() {
    let output = "\
   Compiling demo v0.1.0 (/tmp/demo)
warning: unused variable: `x`
 --> src/lib.rs:2:9
  |
2 |     let x = 1;
  |         ^ help: if this is intentional, prefix it with an underscore: `_x`

error[E0308]: mismatched types
  --> src/main.rs:4:18
   |
note: function defined here
  --> src/other.rs:1:4
error: could not compile `demo` (bin \"demo\") due to 1 previous error
";
    assert_eq!(
        scan(output),
        [
            found("src/lib.rs", 2, Some(9), Severity::Warning, "unused variable: `x`"),
            found("src/main.rs", 4, Some(18), Severity::Error, "mismatched types [E0308]"),
        ]
    );
}

#[test]
fn a_rust_panic_names_its_place() {
    let output = "thread 'main' panicked at src/main.rs:7:5:\nboom";
    assert_eq!(
        scan(output),
        [found("src/main.rs", 7, Some(5), Severity::Error, "panicked")]
    );
}

#[test]
fn tsc_in_both_of_its_formats() {
    let output = "\
src/app.ts(12,5): error TS2322: Type 'string' is not assignable to type 'number'.
src/view.ts:3:1 - warning TS6133: 'x' is declared but its value is never read.
";
    assert_eq!(
        scan(output),
        [
            found(
                "src/app.ts",
                12,
                Some(5),
                Severity::Error,
                "TS2322: Type 'string' is not assignable to type 'number'."
            ),
            found(
                "src/view.ts",
                3,
                Some(1),
                Severity::Warning,
                "TS6133: 'x' is declared but its value is never read."
            ),
        ]
    );
}

#[test]
fn go_build_and_vet() {
    let output = "\
# example.com/demo
./main.go:12:5: undefined: missing
./util.go:3: unreachable code
";
    assert_eq!(
        scan(output),
        [
            found("./main.go", 12, Some(5), Severity::Error, "undefined: missing"),
            found("./util.go", 3, None, Severity::Error, "unreachable code"),
        ]
    );
}

#[test]
fn eslint_stylish_lists_rows_below_the_file_and_unix_names_the_severity_at_the_end() {
    let output = "
/home/me/app/src/a.js
   1:10  error    'x' is defined but never used  no-unused-vars
  20:3   warning  Unexpected console statement   no-console

✖ 2 problems (1 error, 1 warning)
/home/me/app/src/b.js:4:2: Missing semicolon. [Warning/semi]
";
    assert_eq!(
        scan(output),
        [
            found(
                "/home/me/app/src/a.js",
                1,
                Some(10),
                Severity::Error,
                "'x' is defined but never used (no-unused-vars)"
            ),
            found(
                "/home/me/app/src/a.js",
                20,
                Some(3),
                Severity::Warning,
                "Unexpected console statement (no-console)"
            ),
            found(
                "/home/me/app/src/b.js",
                4,
                Some(2),
                Severity::Warning,
                "Missing semicolon. [Warning/semi]"
            ),
        ]
    );
}

#[test]
fn gcc_and_clang_leave_out_notes() {
    let output = "\
In file included from main.c:1:
util.h:3:5: warning: no previous prototype for 'f' [-Wmissing-prototypes]
main.c:7:12: error: expected ';' after expression
main.c:2:1: note: declared here
main.c:9:1: fatal error: 'x.h' file not found
";
    assert_eq!(
        scan(output),
        [
            found(
                "util.h",
                3,
                Some(5),
                Severity::Warning,
                "no previous prototype for 'f' [-Wmissing-prototypes]"
            ),
            found("main.c", 7, Some(12), Severity::Error, "expected ';' after expression"),
            found("main.c", 9, Some(1), Severity::Error, "'x.h' file not found"),
        ]
    );
}

#[test]
fn a_python_traceback_marks_the_innermost_frame_of_the_users_code() {
    let output = "\
Traceback (most recent call last):
  File \"/home/me/app/main.py\", line 12, in <module>
    run()
  File \"/home/me/app/lib.py\", line 3, in run
    json.loads(text)
  File \"/usr/lib/python3.12/json/__init__.py\", line 346, in loads
    return _default_decoder.decode(s)
json.decoder.JSONDecodeError: Expecting value: line 1 column 1 (char 0)
";
    assert_eq!(
        scan(output),
        [found(
            "/home/me/app/lib.py",
            3,
            None,
            Severity::Error,
            "json.decoder.JSONDecodeError: Expecting value: line 1 column 1 (char 0)"
        )]
    );
    let syntax = "  File \"tool.py\", line 4\n    if x\n        ^\nSyntaxError: expected ':'\n";
    assert_eq!(
        scan(syntax),
        [found("tool.py", 4, None, Severity::Error, "SyntaxError: expected ':'")]
    );
}

#[test]
fn addresses_times_and_words_are_no_places() {
    let output = "\
Listening on http://localhost:3000/
Started at 12:30:45: ready
Makefile:12: *** missing separator.  Stop.
error: could not compile
warning: 3 warnings emitted
";
    assert_eq!(scan(output), []);
}

#[test]
fn only_the_end_of_a_long_output_is_read_and_each_problem_comes_once() {
    let mut output = String::from("early.rs:1:1: error: too early\n");
    for _ in 0..MOST_LINES {
        output.push_str("late.rs:2:3: error: again\n");
    }
    assert_eq!(scan(&output), [found("late.rs", 2, Some(3), Severity::Error, "again")]);
}
