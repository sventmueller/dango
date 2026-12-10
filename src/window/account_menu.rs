//! The toolbar's agent accounts (E238), shown once the agents settings turn them on: a gauge of the five-hour window
//! of the accounts new sessions run with, and a menu that lists every account per agent with its usage, switches
//! between them and adds, renames and removes them.

use std::path::Path;
use std::rc::Rc;

use ide_session::accounts::{Account, Harness, Kind};
use ide_ui_agent::Agent;
use ide_ui_common::alert::{Alert, Role, first};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSControlStateValueOff, NSControlStateValueOn, NSMenu, NSMenuDelegate, NSMenuItem,
    NSMenuToolbarItem, NSSecureTextField, NSStackView, NSTextField, NSToolbarItem, NSUserInterfaceLayoutOrientation,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use splat_i18n::{t, tf};

use crate::agent_accounts;
use crate::context::AppContext;
use crate::util::{guarded, ns};

/// The toolbar item's identifier.
pub(crate) const ACCOUNT: &str = "ide.claudeAccount";

/// What the menu's target keeps: the app.
pub(crate) struct Ivars {
    cx: Rc<AppContext>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `AccountMenu` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEClaudeAccountMenu"]
    #[ivars = Ivars]
    pub(crate) struct AccountMenu;

    impl AccountMenu {
        #[unsafe(method(ideUseClaudeAccount:))]
        fn use_account(&self, item: &NSMenuItem) {
            guarded((), || self.pick(item, Pick::Use));
        }

        #[unsafe(method(ideRenameClaudeAccount:))]
        fn rename_account(&self, item: &NSMenuItem) {
            guarded((), || self.pick(item, Pick::Rename));
        }

        #[unsafe(method(ideRemoveClaudeAccount:))]
        fn remove_account(&self, item: &NSMenuItem) {
            guarded((), || self.pick(item, Pick::Remove));
        }

        #[unsafe(method(ideAddClaudeLogin:))]
        fn add_login(&self, item: &NSMenuItem) {
            guarded((), || {
                if let Some(harness) = harness_of(item) {
                    add_login(&self.ivars().cx, harness);
                }
            });
        }

        #[unsafe(method(ideAddClaudeKey:))]
        fn add_key(&self, item: &NSMenuItem) {
            guarded((), || {
                if let Some(harness) = harness_of(item) {
                    add_key(&self.ivars().cx, harness);
                }
            });
        }
    }

    unsafe impl NSObjectProtocol for AccountMenu {}

    unsafe impl NSMenuDelegate for AccountMenu {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            guarded((), || self.fill(menu));
        }
    }
);

/// What a click on an account's entry does.
#[derive(Clone, Copy)]
enum Pick {
    Use,
    Rename,
    Remove,
}

impl AccountMenu {
    pub(crate) fn new(cx: &Rc<AppContext>, mtm: MainThreadMarker) -> Retained<AccountMenu> {
        let this = Self::alloc(mtm).set_ivars(Ivars { cx: Rc::clone(cx) });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    fn pick(&self, item: &NSMenuItem, pick: Pick) {
        let Some((harness, id)) = represented(item).as_deref().and_then(split) else {
            return;
        };
        let cx = &self.ivars().cx;
        let Some(account) = agent_accounts::all(harness).into_iter().find(|a| a.id == id) else {
            return;
        };
        match pick {
            Pick::Use => agent_accounts::activate(harness, &id),
            Pick::Rename => {
                let title = tf("„{}“ umbenennen", &[&account.name]);
                if let Some(name) = ask_text(self.mtm(), &title, &account.name) {
                    agent_accounts::rename(harness, &id, &name);
                }
            }
            Pick::Remove => {
                let answer = Alert::new(self.mtm(), &tf("Konto „{}“ entfernen?", &[&account.name]))
                    .informative(t("Eine Anmeldung kommt in den Papierkorb, ein API-Schlüssel wird aus dem Schlüsselbund gelöscht."))
                    .button(t("Entfernen"), Role::Destructive)
                    .button(t("Abbrechen"), Role::CancelOnEscape)
                    .run_modal();
                if first(answer) {
                    agent_accounts::remove(cx, harness, &id);
                }
            }
        }
        refresh_items(cx);
    }

    /// Fills `menu` as it opens, a group per agent, and reads the usage of the logins whose report is old.
    fn fill(&self, menu: &NSMenu) {
        let mtm = self.mtm();
        menu.removeAllItems();
        // A toolbar menu item opens its menu as a pull-down, which never shows the first item.
        let title = NSMenuItem::new(mtm);
        title.setHidden(true);
        menu.addItem(&title);
        for (n, harness) in shown(&self.ivars().cx).into_iter().enumerate() {
            if n > 0 {
                menu.addItem(&NSMenuItem::separatorItem(mtm));
            }
            self.fill_group(menu, harness);
        }
    }

    /// Adds the accounts of `harness` to `menu`, with what adds, renames and removes them.
    fn fill_group(&self, menu: &NSMenu, harness: Harness) {
        let mtm = self.mtm();
        let all = agent_accounts::all(harness);
        let active = agent_accounts::active(harness);
        menu.addItem(&NSMenuItem::sectionHeaderWithTitle(
            &ns(agent_accounts::agent_name(harness)),
            mtm,
        ));
        for account in &all {
            let item = self.item(&account.name, sel!(ideUseClaudeAccount:), Some(&represent(account)));
            item.setSubtitle(Some(&ns(&usage_line(self.ivars().cx.agent(), account))));
            item.setState(if account.id == active.id {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            menu.addItem(&item);
        }
        let (login, key) = (add_login_title(harness), t("API-Schlüssel hinzufügen …"));
        menu.addItem(&self.item(login, sel!(ideAddClaudeLogin:), Some(harness.id())));
        menu.addItem(&self.item(key, sel!(ideAddClaudeKey:), Some(harness.id())));
        let everyone: Vec<&Account> = all.iter().collect();
        menu.addItem(&self.submenu(t("Umbenennen"), &everyone, sel!(ideRenameClaudeAccount:)));
        let others: Vec<&Account> = all.iter().filter(|a| !a.is_own()).collect();
        if !others.is_empty() {
            menu.addItem(&self.submenu(t("Entfernen"), &others, sel!(ideRemoveClaudeAccount:)));
        }
        for account in all.iter().filter(|a| a.kind == Kind::Login) {
            self.read_usage(account);
        }
    }

    fn item(&self, title: &str, action: objc2::runtime::Sel, represented: Option<&str>) -> Retained<NSMenuItem> {
        // SAFETY: the action is one of this class's methods, which take the item.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(self.mtm()),
                &ns(title),
                Some(action),
                &ns(""),
            )
        };
        let target: &AnyObject = self;
        // SAFETY: the target answers the action and lives as long as the window controller that holds it.
        unsafe { item.setTarget(Some(target)) };
        if let Some(represented) = represented {
            // SAFETY: an NSString, which the action reads back.
            unsafe { item.setRepresentedObject(Some(&ns(represented))) };
        }
        item
    }

    fn submenu(&self, title: &str, accounts: &[&Account], action: objc2::runtime::Sel) -> Retained<NSMenuItem> {
        let item = NSMenuItem::new(self.mtm());
        item.setTitle(&ns(title));
        let menu = NSMenu::new(self.mtm());
        for account in accounts {
            menu.addItem(&self.item(&account.name, action, Some(&represent(account))));
        }
        item.setSubmenu(Some(&menu));
        item
    }

    /// Asks the agent for `account`'s usage without a prompt when its report is old; the answer redraws the toolbar.
    fn read_usage(&self, account: &Account) {
        let usage = account.usage_key();
        if !ide_ui_agent::ask_usage(self.ivars().cx.agent(), &usage) {
            return;
        }
        let chosen = agent_accounts::chosen_for(&*self.ivars().cx.secrets().store(), account);
        let (harness, asked) = (account.harness, usage.clone());
        let spawned = ide_ui_common::util::spawn("account-usage", move || {
            let mut env = ide_ui_common::workspace_host::environment(std::time::Duration::from_secs(15));
            if let Some(chosen) = &chosen {
                let _ = chosen.prepare(&mut env);
            }
            let home = ide_core::home();
            let report = match harness {
                Harness::Claude => ide_session::prepare::find_claude(&env)
                    .and_then(|exe| ide_session::accounts::usage_of(&exe, env, &home)),
                Harness::Codex => ide_session::accounts::codex_usage_of(env, &home),
            };
            ide_ui_agent::learn_usage_soon(usage, report);
        });
        if spawned.is_err() {
            ide_ui_agent::learn_usage(self.ivars().cx.agent(), &asked, None);
        }
    }
}

/// The agents whose accounts the menu lists: Claude, and Codex once it is installed or has accounts of its own.
fn shown(cx: &AppContext) -> Vec<Harness> {
    let choices = super::agent_choices::now(cx);
    let codex = choices
        .installed_presets
        .iter()
        .any(|(_, name)| name == Agent::Codex.name())
        || agent_accounts::all(Harness::Codex).len() > 1;
    let mut shown = vec![Harness::Claude];
    shown.extend(codex.then_some(Harness::Codex));
    shown
}

/// What adds a subscription of `harness`.
fn add_login_title(harness: Harness) -> &'static str {
    match harness {
        Harness::Claude => t("Claude-Abo anmelden …"),
        Harness::Codex => t("ChatGPT-Abo anmelden …"),
    }
}

/// How a menu entry names `account`: its agent and its id.
fn represent(account: &Account) -> String {
    format!("{}:{}", account.harness.id(), account.id)
}

/// The agent and the account id an entry names.
fn split(text: &str) -> Option<(Harness, String)> {
    let (harness, id) = text.split_once(':')?;
    Some((harness_named(harness)?, id.to_string()))
}

fn harness_named(id: &str) -> Option<Harness> {
    Harness::ALL.into_iter().find(|harness| harness.id() == id)
}

fn represented(item: &NSMenuItem) -> Option<String> {
    item.representedObject()
        .and_then(|o| o.downcast::<NSString>().ok())
        .map(|text| text.to_string())
}

fn harness_of(item: &NSMenuItem) -> Option<Harness> {
    represented(item).as_deref().and_then(harness_named)
}

/// What the menu says under an account: the plan's windows of a login, else that it bills by token.
fn usage_line(agents: &ide_ui_agent::State, account: &Account) -> String {
    if account.kind == Kind::ApiKey {
        return t("API-Schlüssel, Abrechnung nach Tokens").to_string();
    }
    match ide_ui_agent::account_usage(agents, &account.usage_key()) {
        Some((_, windows)) if !windows.is_empty() => windows
            .iter()
            .map(|w| {
                format!(
                    "{} {}",
                    ide_ui_agent::window_name(&w.name),
                    ide_ui_agent::percent(w.used)
                )
            })
            .collect::<Vec<_>>()
            .join(" · "),
        _ => t("Verbrauch wird gelesen …").to_string(),
    }
}

/// The toolbar item of the accounts, whose menu `target` fills.
pub(crate) fn toolbar_item(target: &AccountMenu, mtm: MainThreadMarker) -> Retained<NSToolbarItem> {
    let item = NSMenuToolbarItem::initWithItemIdentifier(NSMenuToolbarItem::alloc(mtm), &ns(ACCOUNT));
    item.setLabel(&ns(t("Konten")));
    item.setShowsIndicator(false);
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    // AppKit never opens an empty menu, so it would never ask the delegate to fill it.
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    menu.setDelegate(Some(ProtocolObject::from_ref(target)));
    item.setMenu(&menu);
    let item = Retained::into_super(item);
    show(&target.ivars().cx, &item);
    item
}

/// Gives `item` the gauge of the fullest five-hour window among the active accounts, and a tooltip naming each.
fn show(cx: &AppContext, item: &NSToolbarItem) {
    let mut five: Option<f64> = None;
    let mut lines = Vec::new();
    for harness in shown(cx) {
        let account = agent_accounts::active(harness);
        if account.kind == Kind::Login
            && let Some((_, windows)) = ide_ui_agent::account_usage(cx.agent(), &account.usage_key())
            && let Some(used) = windows.iter().find(|w| w.name == "five_hour").map(|w| w.used)
        {
            five = Some(five.map_or(used, |known| known.max(used)));
        }
        lines.push(format!(
            "{}: {} – {}",
            agent_accounts::agent_name(harness),
            account.name,
            usage_line(cx.agent(), &account)
        ));
    }
    let tip = lines.join("\n");
    item.setImage(crate::util::symbol(gauge(five), &tip).as_deref());
    item.setToolTip(Some(&ns(&tip)));
}

/// The symbol of a five-hour window used to `share` from 0 to 1, the nearest of the gauge's steps; a person without
/// a known share.
fn gauge(share: Option<f64>) -> &'static str {
    match share {
        None => "person.crop.circle",
        Some(used) if used < 0.17 => "gauge.with.dots.needle.0percent",
        Some(used) if used < 0.42 => "gauge.with.dots.needle.33percent",
        Some(used) if used < 0.59 => "gauge.with.dots.needle.50percent",
        Some(used) if used < 0.84 => "gauge.with.dots.needle.67percent",
        Some(_) => "gauge.with.dots.needle.100percent",
    }
}

/// Redraws the account item in the toolbar of every window, after a switch or a new usage report.
pub(crate) fn refresh_items(cx: &AppContext) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    for window in NSApplication::sharedApplication(mtm).windows().iter() {
        let Some(toolbar) = window.toolbar() else { continue };
        for item in toolbar.items().iter() {
            if item.itemIdentifier().to_string() == ACCOUNT {
                show(cx, &item);
            }
        }
    }
}

/// Puts the account item into every window's toolbar after the activity, or takes it out, as the setting now says.
pub(crate) fn sync_toolbars(cx: &AppContext) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let on = agent_accounts::enabled();
    for window in NSApplication::sharedApplication(mtm).windows().iter() {
        let Some(toolbar) = window.toolbar() else { continue };
        let ids: Vec<String> = toolbar.items().iter().map(|i| i.itemIdentifier().to_string()).collect();
        let at = ids.iter().position(|id| id == ACCOUNT);
        match (on, at) {
            (true, None) => {
                let after = ids
                    .iter()
                    .position(|id| id == super::toolbar::ACTIVITY)
                    .map_or(ids.len(), |a| a + 1);
                toolbar.insertItemWithItemIdentifier_atIndex(&ns(ACCOUNT), isize::try_from(after).unwrap_or(0));
            }
            (false, Some(at)) => toolbar.removeItemAtIndex(isize::try_from(at).unwrap_or(0)),
            _ => {}
        }
    }
    refresh_items(cx);
}

/// Asks for a name in an alert with `title`, showing `current`.
fn ask_text(mtm: MainThreadMarker, title: &str, current: &str) -> Option<String> {
    let field = NSTextField::textFieldWithString(&ns(current), mtm);
    field.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(300.0, 24.0)));
    let answer = Alert::new(mtm, title)
        .button(t("OK"), Role::Plain)
        .button(t("Abbrechen"), Role::CancelOnEscape)
        .accessory(&field)
        .focus(&field)
        .run_modal();
    let text = field.stringValue().to_string().trim().to_string();
    (first(answer) && !text.is_empty()).then_some(text)
}

/// Adds a subscription of `harness`: asks for a name, then has the agent sign in in a terminal tab of the window in
/// front, with the new account's configuration folder; the app never sees the login (E21).
fn add_login(cx: &Rc<AppContext>, harness: Harness) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let title = match harness {
        Harness::Claude => t("Name des Claude-Abos"),
        Harness::Codex => t("Name des ChatGPT-Abos"),
    };
    let Some(name) = ask_text(mtm, title, "") else {
        return;
    };
    let account = match agent_accounts::add(cx, harness, &name, Kind::Login, None) {
        Ok(account) => account,
        Err(why) => return failed(mtm, &why.0),
    };
    let Some(folder) = account.folder(&agent_accounts::folder(harness)) else {
        return;
    };
    if let Some(env) = crate::environment::get() {
        return sign_in(cx, mtm, &account, &folder, env);
    }
    let back = cx.back();
    let waited = crate::util::spawn("account-login-env", move || {
        let env = crate::environment::wait(std::time::Duration::from_secs(15)).unwrap_or_default();
        crate::util::main_soon(move || {
            back.with(|cx| {
                if let Some(mtm) = MainThreadMarker::new() {
                    sign_in(cx, mtm, &account, &folder, env);
                }
            });
        });
    });
    if let Err(why) = waited {
        failed(mtm, &why.to_string());
    }
}

/// Shares the agent's settings with the new login `account`, whose configuration folder is `folder`, and has it sign
/// in in a terminal tab of the window in front, with the login shell's environment `env`.
fn sign_in(cx: &Rc<AppContext>, mtm: MainThreadMarker, account: &Account, folder: &Path, env: &[(String, String)]) {
    let harness = account.harness;
    let base = harness.user_folder(env);
    if let Err(why) = ide_session::accounts::share(harness, folder, &base, &ide_core::home()) {
        return failed(mtm, &why.to_string());
    }
    agent_accounts::activate(harness, &account.id);
    refresh_items(cx);
    let Some(controller) = crate::window::frontmost_in(cx, mtm) else {
        return;
    };
    let folder = quoted(&folder.to_string_lossy());
    let line = match harness {
        Harness::Claude => format!("CLAUDE_CONFIG_DIR={folder} claude auth login --claudeai"),
        Harness::Codex => format!("CODEX_HOME={folder} codex login"),
    };
    crate::terminal::open_passing(
        &controller,
        &ide_core::home(),
        &tf("Anmeldung: {}", &[&account.name]),
        line,
    );
}

/// Adds an API key account of `harness`: asks for a name and the key, which goes to the keychain.
fn add_key(cx: &Rc<AppContext>, harness: Harness) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let name = NSTextField::textFieldWithString(&ns(""), mtm);
    name.setPlaceholderString(Some(&ns(t("Name"))));
    let key = NSSecureTextField::new(mtm);
    key.setPlaceholderString(Some(&ns(t("API-Schlüssel"))));
    let fields = NSStackView::new(mtm);
    fields.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    fields.setSpacing(ide_ui_common::style::space::M);
    fields.addArrangedSubview(&name);
    fields.addArrangedSubview(&key);
    fields.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(300.0, 56.0)));
    name.setFrameSize(NSSize::new(300.0, 24.0));
    key.setFrameSize(NSSize::new(300.0, 24.0));
    let note = match harness {
        Harness::Claude => t("Der Schlüssel aus der Claude Console bleibt im Schlüsselbund dieses Macs."),
        Harness::Codex => t(
            "Der Schlüssel von platform.openai.com bleibt im Schlüsselbund dieses Macs, und Codex bekommt eine Kopie im Ordner dieses Kontos.",
        ),
    };
    let answer = Alert::new(mtm, t("API-Schlüssel hinzufügen"))
        .informative(note)
        .button(t("Hinzufügen"), Role::Plain)
        .button(t("Abbrechen"), Role::CancelOnEscape)
        .accessory(&fields)
        .focus(&name)
        .run_modal();
    let (name, key) = (name.stringValue().to_string(), key.stringValue().to_string());
    if !first(answer) || key.trim().is_empty() {
        return;
    }
    let name = if name.trim().is_empty() {
        t("API-Schlüssel").to_string()
    } else {
        name
    };
    match agent_accounts::add(cx, harness, &name, Kind::ApiKey, Some(&key)) {
        Ok(account) => agent_accounts::activate(harness, &account.id),
        Err(why) => failed(mtm, &why.0),
    }
    refresh_items(cx);
}

fn failed(mtm: MainThreadMarker, why: &str) {
    Alert::new(mtm, t("Das Konto ließ sich nicht anlegen."))
        .informative(why)
        .button(t("OK"), Role::Plain)
        .run_modal();
}

/// `text` in single quotes for the shell.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(kind: Kind, harness: Harness) -> Account {
        Account {
            id: "k".into(),
            name: "Work".into(),
            kind,
            harness,
        }
    }

    #[test]
    fn the_gauge_takes_the_nearest_step_and_a_person_without_a_share() {
        assert_eq!(gauge(None), "person.crop.circle");
        assert_eq!(gauge(Some(0.0)), "gauge.with.dots.needle.0percent");
        assert_eq!(gauge(Some(0.3)), "gauge.with.dots.needle.33percent");
        assert_eq!(gauge(Some(0.5)), "gauge.with.dots.needle.50percent");
        assert_eq!(gauge(Some(0.7)), "gauge.with.dots.needle.67percent");
        assert_eq!(gauge(Some(0.95)), "gauge.with.dots.needle.100percent");
        assert_eq!(gauge(Some(1.2)), "gauge.with.dots.needle.100percent");
    }

    #[test]
    fn a_folder_with_a_quote_stays_one_word_for_the_shell() {
        assert_eq!(quoted("/a b/c"), "'/a b/c'");
        assert_eq!(quoted("/it's"), r"'/it'\''s'");
    }

    #[test]
    fn an_api_key_account_says_it_bills_by_token() {
        let agents = ide_ui_agent::State::default();
        assert_eq!(
            usage_line(&agents, &account(Kind::ApiKey, Harness::Claude)),
            t("API-Schlüssel, Abrechnung nach Tokens")
        );
        assert_eq!(
            usage_line(&agents, &account(Kind::Login, Harness::Codex)),
            t("Verbrauch wird gelesen …")
        );
    }

    #[test]
    fn an_entry_names_its_agent_and_account() {
        let codex = account(Kind::Login, Harness::Codex);
        assert_eq!(represent(&codex), "codex:k");
        assert_eq!(split("codex:k"), Some((Harness::Codex, "k".to_string())));
        assert_eq!(split("claude:own"), Some((Harness::Claude, "own".to_string())));
        assert_eq!(split("gemini:k"), None);
        assert_eq!(split("own"), None);
    }
}
