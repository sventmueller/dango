//! The `agent-code` scenario: an agent asks the real rust-analyzer about a small project, has one file formatted and
//! another moved, whose imports follow on disk. Without rust-analyzer on this Mac it reports itself skipped.

use ide_process::tool;
use serde_json::json;

use super::agent_tools::Stage;
use super::agent_tools::begin;
use super::agent_tools::steps::{self, Step, plain};
use super::{check, finish, skip};

const NAME: &str = "agent-code";
const MAIN: &str = "mod messy;\nmod util;\n\nuse util::{Area, Square};\n\nfn main() {\n    let shape = Square { side: 3 };\n    println!(\"{} {}\", shape.area(), messy::two());\n}\n";
const UTIL: &str = "/// Something with an area.\npub trait Area {\n    fn area(&self) -> u32;\n}\n\npub struct Square {\n    pub side: u32,\n}\n\nimpl Area for Square {\n    fn area(&self) -> u32 {\n        self.side * self.side\n    }\n}\n";
const MESSY: &str = "pub fn  two( )->u32{2}\n";

pub(crate) fn run() {
    let env = crate::environment::get().unwrap_or_default();
    if tool::which("rust-analyzer", tool::var(env, "PATH")).is_none() {
        return skip(NAME, "rust-analyzer", "it is not installed on this Mac");
    }
    let files = [
        (
            "Cargo.toml",
            "[package]\nname = \"shapes\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        ),
        ("src/main.rs", MAIN),
        ("src/util.rs", UTIL),
        ("src/messy.rs", MESSY),
    ];
    begin(NAME, &files, |stage| {
        steps::take(stage, asks(), |stage, _| changes(stage))
    });
}

fn asks() -> Vec<Step> {
    vec![
        plain(
            "it reads a symbol's type and documentation",
            "hover",
            json!({"path": "src/main.rs", "line": 4, "symbol": "Area"}),
            &["Something with an area."],
        ),
        plain(
            "it finds where a symbol is defined",
            "definition",
            json!({"path": "src/main.rs", "line": 4, "symbol": "Square"}),
            &["src/util.rs:6"],
        ),
        plain(
            "it finds where a symbol is used",
            "references",
            json!({"path": "src/util.rs", "line": 6, "symbol": "Square"}),
            &["src/main.rs:7"],
        ),
        plain(
            "it finds what implements a trait",
            "implementations",
            json!({"path": "src/util.rs", "line": 2, "symbol": "Area"}),
            &["src/util.rs:10"],
        ),
        plain(
            "it finds the type of a variable",
            "type_definition",
            json!({"path": "src/main.rs", "line": 7, "symbol": "shape"}),
            &["src/util.rs:6"],
        ),
        plain(
            "it lists what a file holds",
            "outline",
            json!({"path": "src/util.rs"}),
            &["Area", "Square", "side"],
        ),
        plain(
            "it hears that this server knows no type hierarchy",
            "type_hierarchy",
            json!({"path": "src/util.rs", "line": 2, "symbol": "Area"}),
            &[],
        )
        .refused(),
    ]
}

fn changes(stage: Stage) {
    let format = plain(
        "it has a file formatted",
        "format_file",
        json!({"path": "src/messy.rs"}),
        &["src/messy.rs"],
    );
    let renames = plain(
        "it renames a symbol everywhere",
        "rename_symbol",
        json!({"path": "src/messy.rs", "line": 1, "symbol": "two", "new_name": "pair"}),
        &["src/main.rs", "src/messy.rs"],
    );
    let moves = plain(
        "it moves a file",
        "move_file",
        json!({"path": "src/util.rs", "to": "src/forms.rs"}),
        &["src/forms.rs"],
    );
    let taken = plain(
        "a move overwrites nothing",
        "move_file",
        json!({"path": "src/forms.rs", "to": "src/messy.rs"}),
        &[],
    );
    steps::take(stage, vec![format, renames, moves, taken.refused()], |stage, _| {
        let read = |file: &str| std::fs::read_to_string(stage.root.join(file)).unwrap_or_default();
        let messy = read("src/messy.rs");
        check(
            "the formatted file with the new name is on disk",
            messy == "pub fn pair() -> u32 {\n    2\n}\n",
            &messy,
        );
        let main = read("src/main.rs");
        check(
            "the imports follow the moved file, and the call has the new name",
            main.contains("messy::pair()")
                && main.contains("mod forms;")
                && main.contains("use forms::{Area, Square};"),
            &main,
        );
        check(
            "the moved file is only at its new place",
            read("src/forms.rs") == UTIL && !stage.root.join("src/util.rs").exists(),
            "",
        );
        finish(NAME);
    });
}
