//! The tools that read a project's files and nothing else, for a program of its own that has no other use.

use std::path::Path;

use ide_process::Supervisor;
use serde_json::Value;

use crate::chat::{Cancel, ToolSpec};
use crate::http::Http;
use crate::policy::{Action, Profile};
use crate::tools::{self, Context, Reads};
use crate::workspace::Workspace;

const NAMES: [&str; 3] = ["read_file", "grep", "glob"];

pub struct ProjectFiles {
    workspace: Workspace,
    reads: Reads,
}

impl ProjectFiles {
    /// The files of the project at `root`.
    pub fn open(root: &Path) -> std::io::Result<ProjectFiles> {
        Ok(ProjectFiles {
            workspace: Workspace::new(root, Vec::new(), Supervisor::new(), Http::new())?,
            reads: Reads::default(),
        })
    }

    /// What a model is told of the tools.
    pub fn tools() -> Vec<ToolSpec> {
        let mut tools = tools::specs(Profile::Ask);
        tools.retain(|tool| NAMES.contains(&tool.name.as_str()));
        tools
    }

    /// What tool `name` finds with `input`, and whether it failed. Nothing outside the project is read.
    pub fn run(&self, name: &str, input: &Value) -> (String, bool) {
        let judged = if NAMES.contains(&name) {
            tools::action(name, input, &self.workspace)
        } else {
            return (format!("There is no tool `{name}`."), true);
        };
        match judged {
            Ok(Action::Read { inside: true, .. }) => {}
            Ok(_) => return ("Only files of the project can be read here.".to_owned(), true),
            Err(why) => return (why.for_model(), true),
        }
        let context = Context {
            workspace: &self.workspace,
            sandbox: true,
            cancel: &Cancel::new(),
            checked: None,
            grant: None,
            reads: &self.reads,
        };
        let outcome = tools::run(name, input, &context);
        (outcome.content, outcome.is_error)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn it_reads_the_project_and_nothing_beside_it() {
        let dir = ide_core::testing::scratch("agent-reading");
        std::fs::create_dir_all(dir.join("project")).unwrap();
        std::fs::write(dir.join("project/a.txt"), "hello\n").unwrap();
        std::fs::write(dir.join("other.txt"), "hush\n").unwrap();
        std::os::unix::fs::symlink(dir.join("other.txt"), dir.join("project/link")).unwrap();
        let files = ProjectFiles::open(&dir.join("project")).unwrap();
        let (text, failed) = files.run("read_file", &json!({"path": "a.txt"}));
        assert!(text.contains("hello") && !failed, "{text}");
        assert!(files.run("grep", &json!({"pattern": "hell"})).0.contains("a.txt"));
        for path in ["../other.txt", "link", "/etc/passwd"] {
            let (text, failed) = files.run("read_file", &json!({"path": path}));
            assert!(failed && !text.contains("hush"), "{path}: {text}");
        }
        for tool in ["write_file", "run_command", "web_fetch"] {
            assert!(
                files
                    .run(tool, &json!({"path": "b", "content": "x", "command": "ls"}))
                    .1
            );
        }
        let named: Vec<String> = ProjectFiles::tools().into_iter().map(|tool| tool.name).collect();
        assert_eq!(named, NAMES);
    }
}
