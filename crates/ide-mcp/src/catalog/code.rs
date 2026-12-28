//! The language servers.

use super::{Group, Kind, LINE, OCCURRENCE, PATH, SYMBOL, Tool, needs, takes, tool};

pub(super) const TOOLS: &[Tool] = &[
    tool(
        "diagnostics",
        Group::Code,
        "List the errors and warnings the language servers report, for one file or the project. Quicker than a build \
         after an edit.",
        &[takes("path", Kind::Text, "The file; the whole project by default.")],
    ),
    tool(
        "definition",
        Group::Code,
        "Find where a symbol is defined, with the language server. Returns path:line:column: text.",
        &[PATH, LINE, SYMBOL, OCCURRENCE],
    ),
    tool(
        "references",
        Group::Code,
        "Find every use of a symbol, its declaration included, with the language server. More reliable than a text \
         search.",
        &[PATH, LINE, SYMBOL, OCCURRENCE],
    ),
    tool(
        "callers",
        Group::Code,
        "Find the functions that call a function, or with `outgoing` those it calls.",
        &[
            PATH,
            LINE,
            SYMBOL,
            OCCURRENCE,
            takes("outgoing", Kind::Flag, "List what it calls instead."),
        ],
    ),
    tool(
        "hover",
        Group::Code,
        "Read the type, signature and documentation of a symbol, as the language server knows them.",
        &[PATH, LINE, SYMBOL, OCCURRENCE],
    ),
    tool(
        "implementations",
        Group::Code,
        "Find what implements an interface, trait or abstract method. Returns path:line:column: text.",
        &[PATH, LINE, SYMBOL, OCCURRENCE],
    ),
    tool(
        "type_definition",
        Group::Code,
        "Find where the type of a variable, field or expression is defined. Returns path:line:column: text.",
        &[PATH, LINE, SYMBOL, OCCURRENCE],
    ),
    tool(
        "type_hierarchy",
        Group::Code,
        "List the direct supertypes of a class, interface or trait, or with `subtypes` those that extend it. Not every \
         language server knows them.",
        &[
            PATH,
            LINE,
            SYMBOL,
            OCCURRENCE,
            takes("subtypes", Kind::Flag, "List its subtypes instead."),
        ],
    ),
    tool(
        "outline",
        Group::Code,
        "List the functions, types and other symbols of one file with their lines, nested as in the code. Quicker than \
         reading a long file.",
        &[PATH],
    ),
    tool(
        "symbols",
        Group::Code,
        "Find functions, types and other symbols of the project by a part of their name.",
        &[needs("query", Kind::Text, "A part of the name.")],
    ),
    tool(
        "code_actions",
        Group::Code,
        "List the quick fixes and refactorings the language servers offer at a line, each with an id for \
         `apply_code_action`; a new listing replaces the ids.",
        &[
            PATH,
            LINE,
            takes("symbol", Kind::Text, "Narrows them to this name on the line."),
            OCCURRENCE,
        ],
    ),
    tool(
        "rename_symbol",
        Group::CodeChanges,
        "Rename a symbol in every file of the project with the language server, as one undoable step.",
        &[
            PATH,
            LINE,
            SYMBOL,
            OCCURRENCE,
            needs("new_name", Kind::Text, "The new name."),
        ],
    ),
    tool(
        "apply_code_action",
        Group::CodeChanges,
        "Apply a code action `code_actions` listed. One that needs a server command is refused.",
        &[needs("id", Kind::Number, "Its id.")],
    ),
    tool(
        "format_file",
        Group::CodeChanges,
        "Format a file with the formatter the user's settings pick for it, as one undoable step.",
        &[PATH],
    ),
    tool(
        "move_file",
        Group::CodeChanges,
        "Rename or move a file or folder of the project; the language servers update the imports that name it. Never \
         overwrites anything and makes missing folders.",
        &[
            needs(
                "path",
                Kind::Text,
                "The file or folder, absolute or from your working folder.",
            ),
            needs(
                "to",
                Kind::Text,
                "Its whole new path, not only the folder to put it in.",
            ),
        ],
    ),
];

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn what_only_looks_is_told_apart_from_what_changes_files() {
        let changing: Vec<&str> = (TOOLS.iter())
            .filter(|tool| !tool.group.is_read_only())
            .map(|tool| tool.name)
            .collect();
        assert_eq!(
            changing,
            ["rename_symbol", "apply_code_action", "format_file", "move_file"]
        );
        assert!(
            TOOLS
                .iter()
                .all(|t| matches!(t.group, Group::Code | Group::CodeChanges))
        );
    }

    #[test]
    fn a_move_names_both_paths_and_an_outline_only_its_file() {
        let find = |name: &str| TOOLS.iter().find(|tool| tool.name == name).unwrap();
        assert_eq!(
            find("move_file").misfit(&json!({"path": "a.rs"})).unwrap(),
            "`to` is missing"
        );
        assert_eq!(find("outline").misfit(&json!({"path": "a.rs"})), None);
    }
}
