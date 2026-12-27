//! The toolbar's agent accounts (E238), shown once the agents settings turn them on: a person whose tooltip names
//! the accounts new sessions run with, and a menu that lists every account per agent with its usage, switches
//! between them and adds, renames and removes them.

use std::path::Path;
use std::rc::Rc;

use ide_core::main_thread::main_soon;
use ide_session::accounts::{Account, Harness, Kind};
use ide_ui_agent::Agent;
use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::build;
use ide_ui_common::scale;
use ide_ui_common::ui_size::scaled;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSControlStateValueOff, NSControlStateValueOn, NSLayoutAttribute, NSMenu, NSMenuDelegate,
    NSMenuItem, NSMenuToolbarItem, NSSecureTextField, NSTextField, NSToolbarItem,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use splat_i18n::{t, tf};

use crate::agent_accounts;
use crate::util::{guarded, ns};
use crate::window::AppContext;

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

        #[unsafe(method(ideSwitchAccountsAtLimit:))]
        fn switch_at_limit(&self, _item: &NSMenuItem) {
            guarded((), || toggle_switching(self.mtm()));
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
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        let switching = self.item(
            t("Abo am Limit automatisch wechseln"),
            sel!(ideSwitchAccountsAtLimit:),
            None,
        );
        switching.setState(if agent_accounts::switches() {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        menu.addItem(&switching);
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
        for row in rows(self.ivars().cx.agent(), &all, &active) {
            let item = self.item(&row.title, sel!(ideUseClaudeAccount:), Some(&row.represented));
            item.setSubtitle(Some(&ns(&row.subtitle)));
            item.setState(if row.on {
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
        let others = removable(&all);
        if !others.is_empty() {
            menu.addItem(&self.submenu(t("Entfernen"), &others, sel!(ideRemoveClaudeAccount:)));
        }
        for account in all.iter().filter(|a| a.kind == Kind::Login) {
            read_usage(&self.ivars().cx, account);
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
}

/// Turns the switch at a limit off, or on once the user read what the providers' terms say of it.
fn toggle_switching(mtm: MainThreadMarker) {
    if agent_accounts::switches() {
        return agent_accounts::set_switches(false);
    }
    let answer = ide_ui_agent::about_switching(mtm).run_modal();
    if first(answer) {
        agent_accounts::set_switches(true);
    }
}

/// Asks the agent for `account`'s usage without a prompt when its report is old; the answer redraws the toolbar.
pub(crate) fn read_usage(cx: &AppContext, account: &Account) {
    let usage = account.usage_key();
    if !ide_ui_agent::ask_usage(cx.agent(), &usage) {
        return;
    }
    let (harness, asked) = (account.harness, usage.clone());
    let (secrets, account, back) = (cx.secrets().store(), account.clone(), cx.back());
    let spawned = ide_ui_common::util::spawn("account-usage", move || {
        let chosen = agent_accounts::chosen_for(&*secrets, &account);
        let mut env = ide_ui_common::workspace_host::environment(std::time::Duration::from_secs(15));
        if let Some(chosen) = &chosen
            && let Err(why) = chosen.prepare(&mut env)
        {
            crate::diag::report("preparing the folder of an agent's account", why);
        }
        let home = ide_core::home();
        let report = match harness {
            Harness::Claude => ide_session::prepare::find_claude(&env)
                .and_then(|exe| ide_session::accounts::usage_of(&exe, env, &home)),
            Harness::Codex => ide_session::accounts::codex_usage_of(env, &home),
        };
        main_soon(move || {
            back.with(|cx| ide_ui_agent::learn_usage(cx.agent(), &usage, report));
        });
    });
    if spawned.is_err() {
        ide_ui_agent::learn_usage(cx.agent(), &asked, None);
    }
}

/// The accounts of every agent the menu lists, as the iPhone switches them.
pub(crate) fn kept(cx: &AppContext) -> Vec<ide_ui_companion::KeptAccounts> {
    (shown(cx).into_iter())
        .map(|harness| ide_ui_companion::KeptAccounts {
            harness,
            name: agent_accounts::agent_name(harness).to_owned(),
            all: agent_accounts::all(harness),
            active: agent_accounts::active(harness).id,
        })
        .collect()
}

/// The agents whose accounts the menu lists: Claude, and Codex once it is installed or has accounts of its own.
fn shown(cx: &AppContext) -> Vec<Harness> {
    let choices = super::agent_choices::now(cx);
    let installed = choices
        .installed_presets
        .iter()
        .any(|(_, name)| name == Agent::Codex.name());
    listed(installed, || agent_accounts::all(Harness::Codex).len())
}

/// The agents the menu lists given whether Codex is `installed` and how many accounts it has, the own one included.
fn listed(installed: bool, codex_accounts: impl FnOnce() -> usize) -> Vec<Harness> {
    let mut shown = vec![Harness::Claude];
    shown.extend((installed || codex_accounts() > 1).then_some(Harness::Codex));
    shown
}

struct Row {
    title: String,
    subtitle: String,
    on: bool,
    represented: String,
}

/// The entries of the accounts `all` of an agent, `active` the one new sessions run with.
fn rows(agents: &ide_ui_agent::State, all: &[Account], active: &Account) -> Vec<Row> {
    all.iter()
        .map(|account| Row {
            title: account.name.clone(),
            subtitle: usage_line(agents, account),
            on: account.id == active.id,
            represented: represent(account),
        })
        .collect()
}

/// The accounts of `all` the user can remove: every one but the agent's own.
fn removable(all: &[Account]) -> Vec<&Account> {
    all.iter().filter(|a| !a.is_own()).collect()
}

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

/// Gives `item` the person symbol and a tooltip naming each agent's active account with its usage.
fn show(cx: &AppContext, item: &NSToolbarItem) {
    let active: Vec<Account> = shown(cx).into_iter().map(agent_accounts::active).collect();
    let tip = summary(cx.agent(), &active);
    item.setImage(crate::util::symbol("person.crop.circle", &tip).as_deref());
    item.setToolTip(Some(&ns(&tip)));
}

/// A line per `active` account, one per agent, naming it with its usage.
fn summary(agents: &ide_ui_agent::State, active: &[Account]) -> String {
    active
        .iter()
        .map(|account| {
            format!(
                "{}: {} – {}",
                agent_accounts::agent_name(account.harness),
                account.name,
                usage_line(agents, account)
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Redraws the account item in the toolbar of every window and renews what the iPhone shows, after a switch or a new
/// usage report.
pub(crate) fn refresh_items(cx: &AppContext) {
    ide_ui_companion::changed(cx.companion());
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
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
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let on = agent_accounts::enabled();
    for window in NSApplication::sharedApplication(mtm).windows().iter() {
        let Some(toolbar) = window.toolbar() else { continue };
        let ids: Vec<String> = toolbar.items().iter().map(|i| i.itemIdentifier().to_string()).collect();
        match change(on, &ids) {
            Some(Change::Insert(at)) => {
                toolbar.insertItemWithItemIdentifier_atIndex(&ns(ACCOUNT), isize::try_from(at).unwrap_or(0));
            }
            Some(Change::Remove(at)) => toolbar.removeItemAtIndex(isize::try_from(at).unwrap_or(0)),
            None => {}
        }
    }
    refresh_items(cx);
}

/// What a toolbar does with the account item.
#[derive(Debug, PartialEq, Eq)]
enum Change {
    Insert(usize),
    Remove(usize),
}

/// What brings a toolbar of the items `ids` to the setting `on`: the account item after the activity, or out.
fn change(on: bool, ids: &[String]) -> Option<Change> {
    match (on, ids.iter().position(|id| id == ACCOUNT)) {
        (true, None) => {
            let after = ids
                .iter()
                .position(|id| id == super::toolbar::ACTIVITY)
                .map_or(ids.len(), |a| a + 1);
            Some(Change::Insert(after))
        }
        (false, Some(at)) => Some(Change::Remove(at)),
        _ => None,
    }
}

fn ask_text(mtm: MainThreadMarker, title: &str, current: &str) -> Option<String> {
    let field = NSTextField::textFieldWithString(&ns(current), mtm);
    scale::follow(&field);
    field.setFrame(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(scaled(300.0), scaled(24.0)),
    ));
    let answer = Alert::new(mtm, title)
        .button(t("OK"), Role::Plain)
        .button(t("Abbrechen"), Role::CancelOnEscape)
        .accessory(&field)
        .focus(&field)
        .run_modal();
    entered(first(answer), &field.stringValue().to_string())
}

/// The name typed into a dialog the user `confirmed`, without the spaces around it; none when cancelled or empty.
fn entered(confirmed: bool, text: &str) -> Option<String> {
    let text = text.trim();
    (confirmed && !text.is_empty()).then(|| text.to_string())
}

/// Adds a subscription of `harness`: asks for a name, then has the agent sign in in a terminal tab of the window in
/// front, with the new account's configuration folder; the app never sees the login.
fn add_login(cx: &Rc<AppContext>, harness: Harness) {
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let Some(name) = ask_text(mtm, login_name_title(harness), "") else {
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
        crate::util::main_on_run_loop(move || {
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

fn login_name_title(harness: Harness) -> &'static str {
    match harness {
        Harness::Claude => t("Name des Claude-Abos"),
        Harness::Codex => t("Name des ChatGPT-Abos"),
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
    cx.beyond().terminals.open_passing(
        &controller,
        &ide_core::home(),
        &tf("Anmeldung: {}", &[&account.name]),
        ide_accounts::sign_in_line(harness, folder),
    );
}

/// Adds an API key account of `harness`: asks for a name and the key, which goes to the keychain.
fn add_key(cx: &Rc<AppContext>, harness: Harness) {
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let name = NSTextField::textFieldWithString(&ns(""), mtm);
    name.setPlaceholderString(Some(&ns(t("Name"))));
    let key = NSSecureTextField::new(mtm);
    key.setPlaceholderString(Some(&ns(t("API-Schlüssel"))));
    let fields = build::column(mtm, ide_ui_common::style::space::M, &[&name, &key]);
    fields.setAlignment(NSLayoutAttribute::CenterX);
    // The alert places its accessory by the frame set below.
    fields.setTranslatesAutoresizingMaskIntoConstraints(true);
    scale::follow(&fields);
    fields.setFrame(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(scaled(300.0), scaled(56.0)),
    ));
    name.setFrameSize(NSSize::new(scaled(300.0), scaled(24.0)));
    key.setFrameSize(NSSize::new(scaled(300.0), scaled(24.0)));
    let answer = Alert::new(mtm, t("API-Schlüssel hinzufügen"))
        .informative(key_note(harness))
        .button(t("Hinzufügen"), Role::Plain)
        .button(t("Abbrechen"), Role::CancelOnEscape)
        .accessory(&fields)
        .focus(&name)
        .run_modal();
    let (name, key) = (name.stringValue().to_string(), key.stringValue().to_string());
    let Some(name) = key_account_name(first(answer), name, &key) else {
        return;
    };
    match agent_accounts::add(cx, harness, &name, Kind::ApiKey, Some(&key)) {
        Ok(account) => agent_accounts::activate(harness, &account.id),
        Err(why) => failed(mtm, &why.0),
    }
    refresh_items(cx);
}

fn key_note(harness: Harness) -> &'static str {
    match harness {
        Harness::Claude => t("Der Schlüssel aus der Claude Console bleibt im Schlüsselbund dieses Macs."),
        Harness::Codex => t(
            "Der Schlüssel von platform.openai.com bleibt im Schlüsselbund dieses Macs, und Codex bekommt eine Kopie im Ordner dieses Kontos.",
        ),
    }
}

/// The name of the API key account a dialog the user `confirmed` with `name` and `key` adds; none when it adds none.
fn key_account_name(confirmed: bool, name: String, key: &str) -> Option<String> {
    if !confirmed || key.trim().is_empty() {
        return None;
    }
    Some(if name.trim().is_empty() {
        t("API-Schlüssel").to_string()
    } else {
        name
    })
}

fn failed(mtm: MainThreadMarker, why: &str) {
    Alert::new(mtm, t("Das Konto ließ sich nicht anlegen."))
        .informative(why)
        .button(t("OK"), Role::Plain)
        .run_modal();
}

#[cfg(test)]
mod tests;

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
