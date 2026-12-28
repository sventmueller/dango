//! The `agent-running` scenario: once the user allows it, an agent runs the project's tests in the Tests panel and reads
//! what failed, then debugs the project's program with the real `lldb-dap`: it stops at the agent's breakpoint, steps,
//! evaluates and ends. The agent also reads what the user has open.

use serde_json::json;
use splat_i18n::tf;

use super::agent::picture;
use super::agent_tools::steps::{self, Step, plain};
use super::agent_tools::{ALWAYS, Stage, answers, asker, begin, call};
use super::{check, finish, give_up, helpers};
use crate::window::Panel;

const NAME: &str = "agent-running";
const TESTS: &str = "package sample\n\nimport \"testing\"\n\nfunc TestPass(t *testing.T) {}\n\nfunc TestFail(t *testing.T) {\n\tt.Errorf(\"got %d, want 4\", 1+2)\n}\n";
const PROGRAM: &str = "fn main() {\n    let first = 20;\n    let second = first + 1;\n    let sum = first + second;\n    println!(\"sum {sum}\");\n}\n";

pub(crate) fn run() {
    let files = [
        ("go.mod", "module example.com/sample\n\ngo 1.22\n"),
        ("sample_test.go", TESTS),
        (
            "Cargo.toml",
            "[package]\nname = \"summing\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        ),
        ("src/main.rs", PROGRAM),
    ];
    begin(NAME, &files, is_allowed);
}

fn is_allowed(stage: Stage) {
    let Some(controller) = helpers::window_of(&stage.root) else {
        return give_up(NAME, "the window is open");
    };
    controller.tabs().open_file(&stage.root.join("src/main.rs"));
    let title = tf(
        "Darf „{}“ in „{}“ Tests und Programme ausführen?",
        &[&asker(&stage), NAME],
    );
    let asked = answers(&stage, title, ALWAYS, "agent-running-question");
    let next = stage.clone();
    call(
        &stage,
        "run_tests",
        json!({"path": "sample_test.go"}),
        move |fine, text| {
            check("running tests asks the user first", asked.get(), "");
            check(
                "it gets the counts and the failure with its place",
                fine && text.contains("got 3, want 4") && text.contains("sample_test.go:8"),
                &text,
            );
            steps::take(next, debugs(), |stage, _| shows(stage));
        },
    );
}

fn debugs() -> Vec<Step> {
    let set = json!({"action": "set", "path": "src/main.rs", "line": 4});
    vec![
        plain(
            "it lists the tests that failed",
            "tests",
            json!({"failed": true}),
            &["TestFail"],
        ),
        plain(
            "it sees what the user has open",
            "editor_state",
            json!({}),
            &["In front: src/main.rs"],
        ),
        plain("it sets a breakpoint", "debug_breakpoint", set, &["src/main.rs:4"]),
        plain(
            "the program stops there with its variables",
            "debug_start",
            json!({"program": "src/main.rs", "seconds": 300}),
            &["src/main.rs:4", "second", "21"],
        ),
        plain(
            "it evaluates an expression",
            "debug_evaluate",
            json!({"expression": "first + second"}),
            &["41"],
        ),
        plain(
            "it steps over a line",
            "debug_step",
            json!({"action": "over"}),
            &["src/main.rs:5"],
        ),
        plain(
            "it reads the state again",
            "debug_state",
            json!({}),
            &["yours", "[by an agent]"],
        ),
    ]
}

fn shows(stage: Stage) {
    let Some(controller) = helpers::window_of(&stage.root) else {
        return give_up(NAME, "the window is open");
    };
    controller.sidebar().activate_panel(Panel::Debug);
    helpers::when_drawn(stage.root.clone(), move |root| {
        if let Some(controller) = helpers::window_of(&root) {
            picture(&controller, NAME);
        }
        let remove = json!({"action": "remove", "path": "src/main.rs", "line": 4});
        let last = vec![
            plain(
                "the program runs to its end",
                "debug_step",
                json!({"action": "continue"}),
                &["ended"],
            ),
            plain("it takes its breakpoint back", "debug_breakpoint", remove, &[]),
            plain("nothing is left to stop", "debug_stop", json!({}), &[]).refused(),
        ];
        steps::take(stage, last, |_, _| finish(NAME));
    });
}
