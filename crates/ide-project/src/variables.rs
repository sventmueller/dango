//! The variables of launch configurations and tasks, written as VS Code writes them: `${file}`, `${lineNumber}`,
//! `${env:NAME}` and the like. A launch configuration and a `process` task get their values in place; a `shell` task
//! gets them only as environment variables its shell expands (E374), so that a file name, a selection or a branch is
//! never read as shell code.

use std::fmt;
use std::path::{Path, PathBuf};

/// What the variables stand for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Variables {
    /// `${workspaceFolder}`: the project root.
    pub workspace_folder: PathBuf,
    /// `${worktreeRoot}`: the worktree the task sets up, and runs in unless it names a folder; else the project root.
    pub worktree_root: Option<PathBuf>,
    /// `${file}`: the file in the editor, if one is open.
    pub file: Option<PathBuf>,
    /// `${lineNumber}`: the caret's line in it, from 1.
    pub line: Option<u32>,
    /// `${columnNumber}`: the caret's column in that line, in characters from 1.
    pub column: Option<u32>,
    /// `${selectedText}`.
    pub selected_text: Option<String>,
    /// `${symbol}`: the innermost symbol the caret is in, such as a function's name.
    pub symbol: Option<String>,
    /// `${gitSha}`: the commit checked out in the project's repository.
    pub git_sha: Option<String>,
    /// `${gitBranch}`: the branch checked out there.
    pub git_branch: Option<String>,
    /// `${env:NAME}`: the login shell's environment.
    pub env: Vec<(String, String)>,
}

impl Variables {
    /// The folder a task runs in unless it names one.
    pub fn folder(&self) -> &Path {
        self.worktree_root.as_deref().unwrap_or(&self.workspace_folder)
    }
}

/// Why a text's variables cannot be filled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VariableError {
    /// A `${` without its `}`, in this text.
    Unclosed(String),
    /// A variable that needs an open file, and none is.
    NeedsFile(String),
    /// A variable the app does not fill in.
    Unsupported(String),
}

impl fmt::Display for VariableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VariableError::Unclosed(text) => write!(f, "an unclosed variable in {text:?}"),
            VariableError::NeedsFile(name) => write!(f, "${{{name}}} needs an open file"),
            VariableError::Unsupported(name) => write!(f, "${{{name}}} is not supported"),
        }
    }
}

impl std::error::Error for VariableError {}

/// Each variable with the environment variable a shell task reads it from; the names name no product.
const NAMES: [(&str, &str); 20] = [
    ("workspaceFolder", "TASK_WORKSPACE_FOLDER"),
    ("workspaceRoot", "TASK_WORKSPACE_FOLDER"),
    ("cwd", "TASK_WORKSPACE_FOLDER"),
    ("workspaceFolderBasename", "TASK_WORKSPACE_FOLDER_BASENAME"),
    ("worktreeRoot", "TASK_WORKTREE_ROOT"),
    ("file", "TASK_FILE"),
    ("fileBasename", "TASK_FILE_BASENAME"),
    ("fileBasenameNoExtension", "TASK_FILE_STEM"),
    ("fileExtname", "TASK_FILE_EXTENSION"),
    ("fileDirname", "TASK_FILE_DIRNAME"),
    ("fileDirnameBasename", "TASK_FILE_DIRNAME_BASENAME"),
    ("relativeFile", "TASK_RELATIVE_FILE"),
    ("relativeFileDirname", "TASK_RELATIVE_FILE_DIRNAME"),
    ("lineNumber", "TASK_LINE"),
    ("columnNumber", "TASK_COLUMN"),
    ("selectedText", "TASK_SELECTED_TEXT"),
    ("symbol", "TASK_SYMBOL"),
    ("gitSha", "TASK_GIT_SHA"),
    ("gitBranch", "TASK_GIT_BRANCH"),
    ("userHome", "TASK_USER_HOME"),
];

/// The environment variable `name` stands for in a shell task, by its own name or by that environment variable's.
fn environment_name(name: &str) -> Option<(&'static str, &'static str)> {
    NAMES
        .iter()
        .find(|(variable, env)| *variable == name || *env == name)
        .copied()
}

/// `text` with its variables filled in.
pub fn expand(text: &str, variables: &Variables) -> Result<String, VariableError> {
    let mut out = String::with_capacity(text.len());
    each_variable(text, |part| {
        match part {
            Part::Text(literal) => out.push_str(literal),
            Part::Variable(name) => out.push_str(&value_of(name, variables)?),
        }
        Ok(())
    })?;
    Ok(out)
}

/// A shell's text with every variable of `text` turned into a reference to the environment variable that holds its
/// value, `${file}` into `${TASK_FILE}`, and the values those references need. `literal` writes the text between
/// variables as the shell should read it. A `${…}` that names no variable is the shell's own and stays as it is.
pub fn for_shell(
    text: &str,
    variables: &Variables,
    literal: &dyn Fn(&str) -> String,
) -> Result<(String, Vec<(String, String)>), VariableError> {
    let mut out = String::with_capacity(text.len());
    let mut env: Vec<(String, String)> = Vec::new();
    each_variable(text, |part| {
        match part {
            Part::Text(text) => out.push_str(&literal(text)),
            Part::Variable("pathSeparator" | "/") => out.push_str(&literal("/")),
            Part::Variable(name) => {
                if let Some(key) = name.strip_prefix("env:") {
                    out.push_str(&format!("${{{key}}}"));
                } else if let Some((variable, key)) = environment_name(name) {
                    if !env.iter().any(|(known, _)| known == key) {
                        env.push((key.to_string(), value_of(variable, variables)?));
                    }
                    out.push_str(&format!("${{{key}}}"));
                } else {
                    out.push_str(&format!("${{{name}}}"));
                }
            }
        }
        Ok(())
    })?;
    Ok((out, env))
}

enum Part<'a> {
    Text(&'a str),
    Variable(&'a str),
}

fn each_variable<'a>(
    text: &'a str,
    mut each: impl FnMut(Part<'a>) -> Result<(), VariableError>,
) -> Result<(), VariableError> {
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        each(Part::Text(&rest[..start]))?;
        let after = &rest[start + 2..];
        let end = after
            .find('}')
            .ok_or_else(|| VariableError::Unclosed(text.to_string()))?;
        each(Part::Variable(&after[..end]))?;
        rest = &after[end + 1..];
    }
    each(Part::Text(rest))
}

fn value_of(name: &str, variables: &Variables) -> Result<String, VariableError> {
    let root = &variables.workspace_folder;
    let file = || {
        variables
            .file
            .as_deref()
            .ok_or_else(|| VariableError::NeedsFile(name.to_string()))
    };
    let text = |path: &Path| path.display().to_string();
    let base = |path: &Path| {
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let number = |value: Option<u32>| {
        value
            .map(|n| n.to_string())
            .ok_or_else(|| VariableError::NeedsFile(name.to_string()))
    };
    Ok(match name {
        "workspaceFolder" | "workspaceRoot" | "cwd" => text(root),
        "workspaceFolderBasename" => base(root),
        "worktreeRoot" => text(variables.folder()),
        "file" => text(file()?),
        "fileBasename" => base(file()?),
        "fileBasenameNoExtension" => file()?
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        "fileExtname" => file()?
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default(),
        "fileDirname" => file()?.parent().map(text).unwrap_or_default(),
        "fileDirnameBasename" => file()?.parent().map(base).unwrap_or_default(),
        "relativeFile" => text(file()?.strip_prefix(root).unwrap_or(file()?)),
        "relativeFileDirname" => {
            let dir = file()?.parent().unwrap_or(root);
            text(dir.strip_prefix(root).unwrap_or(dir))
        }
        "lineNumber" => number(variables.line)?,
        "columnNumber" => number(variables.column)?,
        "selectedText" => variables.selected_text.clone().unwrap_or_default(),
        "symbol" => variables.symbol.clone().unwrap_or_default(),
        "gitSha" => variables.git_sha.clone().unwrap_or_default(),
        "gitBranch" => variables.git_branch.clone().unwrap_or_default(),
        "pathSeparator" | "/" => "/".into(),
        "userHome" => variables
            .env
            .iter()
            .find(|(k, _)| k == "HOME")
            .map_or_else(|| text(&ide_core::paths::home()), |(_, v)| v.clone()),
        _ => {
            if let Some(key) = name.strip_prefix("env:") {
                return Ok(variables
                    .env
                    .iter()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v.clone())
                    .unwrap_or_default());
            }
            return Err(VariableError::Unsupported(name.to_string()));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variables() -> Variables {
        Variables {
            workspace_folder: PathBuf::from("/work/app"),
            worktree_root: None,
            file: Some(PathBuf::from("/work/app/src/bin/tool.rs")),
            line: Some(12),
            column: Some(5),
            selected_text: Some("it's $(rm -rf /)".into()),
            symbol: Some("main".into()),
            git_sha: Some("0123abc".into()),
            git_branch: Some("feature/x".into()),
            env: vec![("HOME".into(), "/Users/me".into()), ("PORT".into(), "8080".into())],
        }
    }

    #[test]
    fn every_variable_has_its_value() {
        let expanded = expand(
            "${file}|${relativeFile}|${lineNumber}:${columnNumber}|${symbol}|${gitSha}|${gitBranch}|${workspaceFolder}|\
             ${env:PORT}|${userHome}|${fileBasenameNoExtension}${fileExtname}|${relativeFileDirname}",
            &variables(),
        )
        .unwrap();
        assert_eq!(
            expanded,
            "/work/app/src/bin/tool.rs|src/bin/tool.rs|12:5|main|0123abc|feature/x|/work/app|8080|/Users/me|tool.rs|src/bin"
        );
        assert_eq!(expand("${selectedText}", &variables()).unwrap(), "it's $(rm -rf /)");
    }

    #[test]
    fn variables_about_the_file_need_one_and_unknown_ones_are_refused() {
        let without = Variables {
            file: None,
            line: None,
            column: None,
            ..variables()
        };
        for name in ["file", "relativeFile", "lineNumber", "columnNumber"] {
            assert_eq!(
                expand(&format!("${{{name}}}"), &without),
                Err(VariableError::NeedsFile(name.into()))
            );
        }
        assert_eq!(
            expand("${input:x}", &without),
            Err(VariableError::Unsupported("input:x".into()))
        );
        assert!(matches!(expand("${open", &without), Err(VariableError::Unclosed(_))));
        let bare = Variables::default();
        assert_eq!(expand("[${symbol}${gitSha}${gitBranch}]", &bare).unwrap(), "[]");
    }

    #[test]
    fn a_shell_gets_references_to_the_environment_and_never_a_value() {
        let quoted = |text: &str| text.replace('"', "\\\"");
        let (text, env) = for_shell(
            "grep \"${selectedText}\" ${file} ${relativeFile} ${env:PORT} ${HOME} ${TASK_FILE}${/}",
            &variables(),
            &quoted,
        )
        .unwrap();
        assert_eq!(
            text,
            "grep \\\"${TASK_SELECTED_TEXT}\\\" ${TASK_FILE} ${TASK_RELATIVE_FILE} ${PORT} ${HOME} ${TASK_FILE}/"
        );
        assert!(!text.contains("rm -rf"));
        assert_eq!(
            env,
            [
                ("TASK_SELECTED_TEXT".to_string(), "it's $(rm -rf /)".to_string()),
                ("TASK_FILE".to_string(), "/work/app/src/bin/tool.rs".to_string()),
                ("TASK_RELATIVE_FILE".to_string(), "src/bin/tool.rs".to_string()),
            ]
        );
        let without = Variables {
            file: None,
            ..variables()
        };
        assert_eq!(
            for_shell("cat ${file}", &without, &quoted),
            Err(VariableError::NeedsFile("file".into()))
        );
    }
}
