//! `/mcp`: the agent's MCP servers with their state, switched on and off, connected again, signed in and out,
//! added and removed. Every agent shows the same rows and form; what its backend cannot do stays greyed with
//! the reason.

use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSView, NSWorkspace};
use objc2_foundation::NSURL;
use splat_i18n::{t, tf};

use super::manage::{self, Manage};
use super::model::{McpCaps, McpDraft, McpServer, McpState, Scope, Transport};
use super::{Open, answer, rows};
use crate::tab::AgentTab;
use crate::ui;
use ide_core::explain::Explained;
use ide_ui_common::paint;
use ide_ui_common::util::ns;

pub(super) fn fill(tab: &AgentTab, open: &Open, backend: &dyn Manage) {
    if !super::needs_session(tab, open, backend) {
        return;
    }
    open.frame.set_waiting();
    let caps = backend.mcp_caps();
    backend.mcp_servers(Box::new(answer(
        tab.mtm,
        open,
        move |tab, open, result: Result<Vec<McpServer>, Explained>| match result {
            Ok(servers) => show(tab, open, &servers, &caps),
            Err(why) => rows::failed(tab, open, &why.0),
        },
    )));
}

/// What a server's state is called and its dot's colour.
fn state(server: &McpServer) -> (&'static str, objc2::rc::Retained<NSColor>) {
    match server.state {
        McpState::Connected => (t("Verbunden"), paint::green()),
        McpState::Pending => (t("Verbindet …"), paint::orange()),
        McpState::Failed => (t("Fehlgeschlagen"), paint::red()),
        McpState::NeedsSignIn => (t("Anmeldung nötig"), paint::orange()),
        McpState::Disabled => (t("Ausgeschaltet"), paint::text_faint()),
        McpState::Unknown => (t("Unbekannt"), paint::text_faint()),
    }
}

/// The line under a server's name: its state, how it is reached, where it lives, its tools or why it failed.
fn detail(server: &McpServer) -> String {
    let mut parts = vec![state(server).0.to_string()];
    parts.extend(match server.connected_on() {
        Some(_) => Some("claude.ai".to_string()),
        None => server.transport.clone(),
    });
    if let Some(scope) = server.scope {
        parts.push(scope_name(scope).to_string());
    }
    if let Some(tools) = server.tools {
        parts.push(tf("{} Werkzeuge", &[&tools.to_string()]));
    }
    let mut line = parts.join(" · ");
    if let Some(why) = &server.detail {
        line = format!("{line}\n{why}");
    }
    line
}

fn scope_name(scope: Scope) -> &'static str {
    match scope {
        Scope::Local => t("Nur dieses Projekt, nur für mich"),
        Scope::Project => t("Projekt (.mcp.json)"),
        Scope::User => t("Alle meine Projekte"),
    }
}

fn show(tab: &AgentTab, open: &Open, servers: &[McpServer], caps: &McpCaps) {
    let mtm = tab.mtm;
    open.clear_fields();
    open.frame.set_notice(caps.live.or(caps.add));
    let mut views: Vec<Retained<NSView>> = Vec::new();
    if servers.is_empty() {
        views.push(rows::text(mtm, t("Keine MCP-Server eingerichtet.")));
    }
    for server in servers {
        views.push(server_row(tab, open, server, caps));
    }
    open.frame.set_rows(&views);
    let caps_for_form = caps.clone();
    let add = rows::button(mtm, open, t("Hinzufügen …"), move |tab| {
        if let Some(open) = tab.overlays.current() {
            show_form(tab, &open, &caps_for_form);
        }
    });
    rows::block(&add, caps.add);
    let restart = rows::button(mtm, open, t("Sitzung neu starten"), |tab| tab.restart_session());
    rows::block(&restart, caps.restart);
    open.frame.set_buttons(&[&restart, &add]);
}

fn server_row(tab: &AgentTab, open: &Open, server: &McpServer, caps: &McpCaps) -> Retained<NSView> {
    let mtm = tab.mtm;
    let (said, colour) = state(server);
    let name = ui::label(
        mtm,
        &server.name,
        &crate::style::bold(crate::style::chat(13.0)),
        &paint::text(),
    );
    let named = server.name.clone();
    let switch = rows::switch(
        mtm,
        open,
        server.state != McpState::Disabled,
        &tf("{} eingeschaltet", &[&server.name]),
        caps.toggle,
        move |tab, on| super::change(tab, |backend, done| backend.mcp_toggle(&named, on, done)),
    );
    let dot = rows::dot(mtm, &colour, said);
    let spacer = ui::spacer(mtm);
    let head = ui::row(mtm, 8.0, &[&dot, &name, &spacer, &switch]);
    let detail = ui::wrapping(
        mtm,
        &detail(server),
        &crate::style::chat_small(),
        &paint::text_muted(),
        crate::style::chat(rows::TEXT_WIDTH),
    );
    let named = server.name.clone();
    let reconnect = rows::button(mtm, open, t("Neu verbinden"), move |tab| {
        super::change(tab, |backend, done| backend.mcp_reconnect(&named, done));
    });
    rows::block(&reconnect, caps.reconnect);
    let mut controls: Vec<Retained<NSView>> = vec![reconnect.into_super().into_super()];
    if let Some(page) = server.connected_on() {
        controls.extend((server.state != McpState::Connected).then(|| connect_button(tab, open, page)));
    } else if server.remote {
        controls.push(sign_button(tab, open, server, caps));
    }
    if let Some(scope) = server.scope {
        let named = server.name.clone();
        let remove = rows::button(mtm, open, t("Entfernen"), move |tab| {
            let (question, named) = (tf("MCP-Server „{}“ entfernen?", &[&named]), named.clone());
            crate::confirm::confirm(tab, &question, t("Entfernen"), move |tab| {
                super::change(tab, |backend, done| backend.mcp_remove(&named, scope, done));
            });
        });
        let foreign = (!caps.scopes.contains(&scope)).then(|| t("Dieser Agent kann das hier nicht."));
        rows::block(&remove, caps.remove.or(foreign));
        controls.push(remove.into_super().into_super());
    }
    let buttons: Vec<&NSView> = controls.iter().map(|c| &**c).collect();
    let actions = ui::row(mtm, 6.0, &buttons);
    let column = ui::column(mtm, 4.0, &[&head, &detail, &actions]);
    column.setEdgeInsets(ui::chat_insets(ui::insets(4.0, 0.0, 6.0, 0.0)));
    column.into_super()
}

/// Opens `page`, where the user connects a server of their claude.ai account; the session takes it with "Neu verbinden".
fn connect_button(tab: &AgentTab, open: &Open, page: &'static str) -> Retained<NSView> {
    let button = rows::button(tab.mtm, open, t("Auf claude.ai verbinden"), move |tab| {
        if let Some(url) = NSURL::URLWithString(&ns(page)) {
            NSWorkspace::sharedWorkspace().openURL(&url);
        }
        if let Some(open) = tab.overlays.current() {
            open.frame.set_notice(Some(t(
                "Verbinde den Server im Browser und klicke danach hier auf „Neu verbinden“.",
            )));
        }
    });
    button.into_super().into_super()
}

/// "Anmelden" for a server that waits for it, else "Abmelden".
fn sign_button(tab: &AgentTab, open: &Open, server: &McpServer, caps: &McpCaps) -> Retained<NSView> {
    let named = server.name.clone();
    let button = if server.state == McpState::NeedsSignIn || server.state == McpState::Failed {
        rows::button(tab.mtm, open, t("Anmelden"), move |tab| sign_in(tab, &named))
    } else {
        rows::button(tab.mtm, open, t("Abmelden"), move |tab| {
            super::change(tab, |backend, done| backend.mcp_sign_out(&named, done));
        })
    };
    rows::block(&button, caps.sign_in);
    button.into_super().into_super()
}

/// Starts the sign-in to the server `name`: the browser opens at the agent's address, and a field takes the address
/// it lands on when the agent cannot catch it itself.
fn sign_in(tab: &AgentTab, name: &str) {
    let Some(open) = tab.overlays.current() else {
        return;
    };
    let named = name.to_string();
    let done = answer(
        tab.mtm,
        &open,
        move |tab, open, result: Result<Option<String>, Explained>| match result {
            Ok(Some(url)) => {
                if let Some(url) = NSURL::URLWithString(&ns(&url)) {
                    NSWorkspace::sharedWorkspace().openURL(&url);
                }
                show_callback(tab, open, &named);
            }
            Ok(None) => tab.overlays.refill(tab),
            Err(why) => open.frame.set_problem(&why.0),
        },
    );
    manage::of(tab).mcp_sign_in(name, Box::new(done));
}

fn show_callback(tab: &AgentTab, open: &Open, name: &str) {
    let mtm = tab.mtm;
    open.clear_fields();
    open.frame.set_notice(Some(t("Melde dich im Browser an. Landet der Browser danach auf einer Seite, die nicht lädt, füge ihre Adresse hier ein.")));
    let field = rows::field(mtm, open, "callback", t("Adresse nach der Anmeldung"));
    open.frame.set_form(&[rows::labelled(mtm, t("Adresse"), &field)]);
    let named = name.to_string();
    let take = rows::button(mtm, open, t("Übernehmen"), move |tab| {
        let Some(open) = tab.overlays.current() else {
            return;
        };
        let url = open.text("callback");
        let named = named.clone();
        super::change(tab, move |backend, done| backend.mcp_sign_in_answer(&named, &url, done));
    });
    let done = rows::button(mtm, open, t("Fertig"), |tab| tab.overlays.refill(tab));
    open.frame.set_buttons(&[&done, &take]);
}

fn show_form(tab: &AgentTab, open: &Open, caps: &McpCaps) {
    let mtm = tab.mtm;
    open.clear_fields();
    open.frame.set_notice(Some(if caps.scopes.contains(&Scope::Project) {
        t("Ein Server im Projekt landet in .mcp.json, wie eingegeben, und mit Git bei allen, die das Projekt haben.")
    } else {
        t("Ein eigener Server gilt für jede Sitzung dieser Agenten; Umgebung und Header liegen im Schlüsselbund.")
    }));
    let refuse = |allowed: bool| (!allowed).then(|| t("Dieser Agent kann das hier nicht."));
    let transports: Vec<(&str, super::model::Blocked)> = Transport::ALL
        .iter()
        .map(|transport| (transport_name(*transport), refuse(caps.transports.contains(transport))))
        .collect();
    let scopes: Vec<(&str, super::model::Blocked)> = Scope::ALL
        .iter()
        .map(|scope| (scope_name(*scope), refuse(caps.scopes.contains(scope))))
        .collect();
    let scope = rows::choice(mtm, open, "scope", t("Gilt für"), &scopes);
    let first = Scope::ALL.iter().position(|s| caps.scopes.contains(s));
    if let Some(first) = first {
        rows::select(&scope, first);
    }
    let transport = rows::choice(mtm, open, "transport", t("Verbindung"), &transports);
    let field = |key, name, example| rows::labelled(mtm, name, &rows::field(mtm, open, key, example));
    let name = field("name", t("Name"), "docs");
    let command = field("command", t("Befehl"), "npx -y docs-mcp");
    let env = field("env", t("Umgebung"), "NAME=Wert, NAME2=Wert");
    let url = field("url", t("Adresse"), "https://example.com/mcp");
    let headers = field("headers", t("Header"), "Authorization: Bearer …");
    open.frame.set_form(&[
        name,
        rows::labelled(mtm, t("Verbindung"), &transport),
        command.clone(),
        url.clone(),
        env.clone(),
        headers.clone(),
        rows::labelled(mtm, t("Gilt für"), &scope),
    ]);
    let fields = Transport::ALL
        .iter()
        .map(|transport| match transport {
            Transport::Stdio => vec![command.clone(), env.clone()],
            Transport::Http | Transport::Sse => vec![url.clone(), headers.clone()],
        })
        .collect();
    rows::show_chosen(open, &transport, fields);
    open.focus("name");
    let cancel = rows::button(mtm, open, t("Abbrechen"), |tab| tab.overlays.refill(tab));
    let add = rows::button(mtm, open, t("Hinzufügen"), |tab| {
        let Some(open) = tab.overlays.current() else {
            return;
        };
        match draft(&open) {
            Ok(draft) => super::change(tab, move |backend, done| backend.mcp_add(draft, done)),
            Err(why) => open.frame.set_problem(why),
        }
    });
    rows::confirms(&add);
    open.frame.set_buttons(&[&cancel, &add]);
}

fn transport_name(transport: Transport) -> &'static str {
    match transport {
        Transport::Stdio => t("Programm auf diesem Mac"),
        Transport::Http => "HTTP",
        Transport::Sse => "SSE",
    }
}

/// The form's server, or what is missing.
fn draft(open: &Open) -> Result<McpDraft, &'static str> {
    let name = open.text("name");
    if name.is_empty() {
        return Err(t("Der Server braucht einen Namen."));
    }
    let transport = Transport::ALL[open.chosen("transport").unwrap_or(0).min(2)];
    let command = command_words(&open.text("command"));
    let url = open.text("url");
    let command = match (transport, command) {
        (Transport::Stdio, None) => return Err(t("Im Befehl fehlt ein schließendes Anführungszeichen.")),
        (_, command) => command.unwrap_or_default(),
    };
    match transport {
        Transport::Stdio if command.is_empty() => return Err(t("Ein Programm braucht einen Befehl.")),
        Transport::Http | Transport::Sse if url.is_empty() => {
            return Err(t("Ein Server im Netz braucht eine Adresse."));
        }
        _ => {}
    }
    Ok(McpDraft {
        name,
        transport,
        command,
        url,
        env: pairs(&open.text("env"), '='),
        headers: pairs(&open.text("headers"), ':'),
        scope: Scope::ALL[open.chosen("scope").unwrap_or(0).min(2)],
    })
}

/// The words of `text` as a shell splits them, with quotes and backslashes; `None` where a quote is not closed or
/// nothing follows a backslash.
fn command_words(text: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (Some('"'), '\\') => {
                let next = chars.next()?;
                let word = word.get_or_insert_default();
                if !matches!(next, '"' | '\\' | '$' | '`') {
                    word.push('\\');
                }
                word.push(next);
            }
            (None, '\\') => word.get_or_insert_default().push(chars.next()?),
            (None, '"' | '\'') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None, c) if c.is_whitespace() => words.extend(word.take()),
            (_, c) => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    quote.is_none().then_some(words)
}

/// `NAME=value, NAME2=value` (or with `:`) as pairs.
fn pairs(text: &str, separator: char) -> Vec<(String, String)> {
    text.split(',')
        .filter_map(|pair| {
            let (name, value) = pair.split_once(separator)?;
            let name = name.trim();
            (!name.is_empty()).then(|| (name.to_string(), value.trim().to_string()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{command_words, pairs};

    #[test]
    fn a_quoted_argument_keeps_its_space() {
        let words = command_words(r#"npx -y  server "/tmp/My Folder""#).unwrap();
        assert_eq!(words, ["npx", "-y", "server", "/tmp/My Folder"]);
        assert_eq!(
            command_words(r#"a\ b --at='c "d"' "" "e\"f\n""#).unwrap(),
            ["a b", r#"--at=c "d""#, "", r#"e"f\n"#]
        );
        assert_eq!(command_words(r#"server "open"#), None);
        assert_eq!(command_words("server \\"), None);
        assert_eq!(command_words("  "), Some(Vec::new()));
    }

    #[test]
    fn pairs_read_names_and_values() {
        assert_eq!(
            pairs("A=1, B = two ,=x, C", '='),
            [("A".to_string(), "1".to_string()), ("B".to_string(), "two".to_string())]
        );
        assert_eq!(
            pairs("Authorization: Bearer t", ':'),
            [("Authorization".to_string(), "Bearer t".to_string())]
        );
    }
}
