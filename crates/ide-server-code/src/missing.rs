//! What an agent reads where a language's server is not installed: what to install on Linux, and where the user does it
//! in the app on the Mac.

use ide_lsp::{Language, NotFound};

pub(crate) fn words(missing: &NotFound) -> String {
    let linux = cfg!(target_os = "linux");
    words_on(linux, missing)
}

fn words_on(linux: bool, missing: &NotFound) -> String {
    let language = missing.language.name();
    let lacks = match missing.missing {
        Some(needed) => format!("`{}`, which needs `{needed}`", missing.program),
        None => format!("`{}`", missing.program),
    };
    let how = match (linux, command(&missing.language)) {
        (true, Some(command)) => {
            format!("Install it on the server with `{command}`, so that it is on the login shell's PATH.")
        }
        (true, None) => "Install it on the server, so that it is on the login shell's PATH.".to_owned(),
        (false, _) => "The user can install it in the app's settings.".to_owned(),
    };
    format!("The language server for {language} is missing on this server: {lacks}. {how} Search the text meanwhile.")
}

/// The usual command that installs the server of `language` on Linux.
fn command(language: &Language) -> Option<&'static str> {
    Some(match language {
        Language::Rust => "rustup component add rust-analyzer",
        Language::Go => "go install golang.org/x/tools/gopls@latest",
        Language::TypeScript => "npm install -g @vtsls/language-server",
        Language::Python => "npm install -g basedpyright",
        Language::Shell => "npm install -g bash-language-server",
        Language::Yaml => "npm install -g yaml-language-server",
        Language::Json | Language::Css | Language::Html => "npm install -g vscode-langservers-extracted",
        Language::Toml => "cargo install taplo-cli --locked --features lsp",
        Language::Php => "npm install -g intelephense",
        Language::Ruby => "gem install ruby-lsp",
        Language::CSharp => "dotnet tool install --global csharp-ls",
        Language::C => "apt install clangd",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_server_is_named_with_the_command_that_installs_it_on_linux() {
        let missing = NotFound {
            language: Language::Rust,
            program: "rust-analyzer".into(),
            install: None,
            missing: None,
            hint: None,
            in_copy: false,
        };
        let linux = words_on(true, &missing);
        assert!(linux.contains("`rustup component add rust-analyzer`"), "{linux}");
        let mac = words_on(false, &missing);
        assert!(mac.contains("settings") && !mac.contains("rustup"), "{mac}");
        let without = NotFound {
            language: Language::Go,
            program: "gopls".into(),
            missing: Some("go"),
            ..missing
        };
        assert!(words_on(true, &without).contains("which needs `go`"));
    }
}
