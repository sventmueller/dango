//! The language servers the user sets up, as the tab reads them from its sheet and lists them.

use ide_lsp::CustomServer;

/// The server `name` for the extensions in `extensions`, separated by commas or spaces and with or without their
/// dot, started by `command`; `None` when one of the three is missing.
pub fn custom_server(name: &str, extensions: &str, command: &str) -> Option<CustomServer> {
    let extensions: Vec<String> = extensions
        .split([',', ' '])
        .map(|e| e.trim().trim_start_matches('.').to_string())
        .filter(|e| !e.is_empty())
        .collect();
    let (name, command) = (name.trim(), command.trim());
    if name.is_empty() || extensions.is_empty() || command.is_empty() {
        return None;
    }
    Some(CustomServer {
        name: name.to_string(),
        extensions,
        command: command.to_string(),
    })
}

/// `servers` with `server` in place of one of the same name, at the end.
pub fn with_server(servers: &[CustomServer], server: CustomServer) -> Vec<CustomServer> {
    let mut kept: Vec<CustomServer> = servers.iter().filter(|s| s.name != server.name).cloned().collect();
    kept.push(server);
    kept
}

/// The user's servers as their table shows them: name, extensions, command.
pub fn custom_rows(servers: &[CustomServer]) -> Vec<Vec<String>> {
    servers
        .iter()
        .map(|server| {
            vec![
                server.name.clone(),
                server.extensions.join(", "),
                server.command.clone(),
            ]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(name: &str, command: &str) -> CustomServer {
        custom_server(name, "ex", command).unwrap()
    }

    #[test]
    fn extensions_are_split_at_commas_and_spaces_and_lose_their_dot() {
        let server = custom_server(" Elixir ", ".ex, exs  .heex,", " elixir-ls --stdio ").unwrap();
        assert_eq!(server.name, "Elixir");
        assert_eq!(server.extensions, ["ex", "exs", "heex"]);
        assert_eq!(server.command, "elixir-ls --stdio");
    }

    #[test]
    fn a_server_needs_a_name_extensions_and_a_command() {
        assert_eq!(custom_server("", "ex", "elixir-ls"), None);
        assert_eq!(custom_server("Elixir", " , . ,", "elixir-ls"), None);
        assert_eq!(custom_server("Elixir", "ex", "  "), None);
        assert_eq!(custom_server("  ", "ex", "elixir-ls"), None);
    }

    #[test]
    fn a_server_of_the_same_name_is_replaced_and_moves_to_the_end() {
        let servers = vec![server("Elixir", "old"), server("Zig", "zls")];
        let servers = with_server(&servers, server("Elixir", "new"));
        let names: Vec<&str> = servers.iter().map(|s| s.command.as_str()).collect();
        assert_eq!(names, ["zls", "new"]);
        assert_eq!(with_server(&servers, server("Gleam", "gleam lsp")).len(), 3);
    }

    #[test]
    fn the_rows_join_the_extensions() {
        let rows = custom_rows(&[custom_server("Elixir", "ex exs", "elixir-ls").unwrap()]);
        assert_eq!(rows, [vec!["Elixir".to_string(), "ex, exs".into(), "elixir-ls".into()]]);
        assert!(custom_rows(&[]).is_empty());
    }
}
