//! The toolbar's Claude account (E238): a gauge of the five-hour window of the account new sessions run with, and a
//! menu that lists every account with its usage, switches between them and adds, renames and removes them.

use std::rc::Rc;

use ide_session::accounts::{Account, Kind};
use ide_ui_common::alert::{Alert, Role, first};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSControlStateValueOff, NSControlStateValueOn, NSMenu, NSMenuDelegate, NSMenuItem,
    NSMenuToolbarItem, NSSecureTextField, NSStackView, NSTextField, NSToolbarItem, NSUserInterfaceLayoutOrientation,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use crate::claude_accounts;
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
        fn add_login(&self, _item: &NSMenuItem) {
            guarded((), || add_login(&self.ivars().cx));
        }

        #[unsafe(method(ideAddClaudeKey:))]
        fn add_key(&self, _item: &NSMenuItem) {
            guarded((), || add_key(&self.ivars().cx));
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
        let Some(id) = item
            .representedObject()
            .and_then(|o| o.downcast::<objc2_foundation::NSString>().ok())
        else {
            return;
        };
        let id = id.to_string();
        let cx = &self.ivars().cx;
        match pick {
            Pick::Use => claude_accounts::activate(&id),
            Pick::Rename => {
                let Some(account) = claude_accounts::all().into_iter().find(|a| a.id == id) else {
                    return;
                };
                let title = tf("„{}“ umbenennen", &[&account.name]);
                if let Some(name) = ask_text(self.mtm(), &title, &account.name) {
                    claude_accounts::rename(&id, &name);
                }
            }
            Pick::Remove => {
                let Some(account) = claude_accounts::all().into_iter().find(|a| a.id == id) else {
                    return;
                };
                let answer = Alert::new(self.mtm(), &tf("Konto „{}“ entfernen?", &[&account.name]))
                    .informative(t("Eine Anmeldung kommt in den Papierkorb, ein API-Schlüssel wird aus dem Schlüsselbund gelöscht."))
                    .button(t("Entfernen"), Role::Destructive)
                    .button(t("Abbrechen"), Role::CancelOnEscape)
                    .run_modal();
                if first(answer) {
                    claude_accounts::remove(cx, &id);
                }
            }
        }
        refresh_items(cx);
    }

    /// Fills `menu` as it opens, and reads the usage of the login accounts whose report is old.
    fn fill(&self, menu: &NSMenu) {
        let mtm = self.mtm();
        menu.removeAllItems();
        let all = claude_accounts::all();
        let active = claude_accounts::active();
        let header = NSMenuItem::sectionHeaderWithTitle(&ns(t("Claude-Konto")), mtm);
        menu.addItem(&header);
        for account in &all {
            let item = self.item(&account.name, sel!(ideUseClaudeAccount:), Some(&account.id));
            item.setSubtitle(Some(&ns(&usage_line(self.ivars().cx.agent(), account))));
            let on = account.id == active.id;
            item.setState(if on {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            menu.addItem(&item);
        }
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&self.item(t("Claude-Abo anmelden …"), sel!(ideAddClaudeLogin:), None));
        menu.addItem(&self.item(t("API-Schlüssel hinzufügen …"), sel!(ideAddClaudeKey:), None));
        let others: Vec<&Account> = all.iter().filter(|a| !a.is_own()).collect();
        if !others.is_empty() {
            menu.addItem(&self.submenu(
                t("Umbenennen"),
                &all.iter().collect::<Vec<_>>(),
                sel!(ideRenameClaudeAccount:),
            ));
            menu.addItem(&self.submenu(t("Entfernen"), &others, sel!(ideRemoveClaudeAccount:)));
        }
        for account in all.iter().filter(|a| a.kind == Kind::Login) {
            self.read_usage(account);
        }
    }

    fn item(&self, title: &str, action: objc2::runtime::Sel, id: Option<&str>) -> Retained<NSMenuItem> {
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
        if let Some(id) = id {
            // SAFETY: an NSString, which the action reads back.
            unsafe { item.setRepresentedObject(Some(&ns(id))) };
        }
        item
    }

    fn submenu(&self, title: &str, accounts: &[&Account], action: objc2::runtime::Sel) -> Retained<NSMenuItem> {
        let item = NSMenuItem::new(self.mtm());
        item.setTitle(&ns(title));
        let menu = NSMenu::new(self.mtm());
        for account in accounts {
            menu.addItem(&self.item(&account.name, action, Some(&account.id)));
        }
        item.setSubmenu(Some(&menu));
        item
    }

    /// Asks `claude` for `account`'s usage without a prompt when its report is old; the answer redraws the toolbar.
    fn read_usage(&self, account: &Account) {
        if !ide_ui_agent::ask_usage(self.ivars().cx.agent(), &account.id) {
            return;
        }
        let chosen = claude_accounts::chosen_for(&*self.ivars().cx.secrets().store(), account);
        let id = account.id.clone();
        let asked = id.clone();
        let spawned = ide_ui_common::util::spawn("claude-usage", move || {
            let mut env = ide_ui_common::workspace_host::environment(std::time::Duration::from_secs(15));
            if let Some(chosen) = &chosen {
                let _ = chosen.prepare(&mut env);
            }
            let home = ide_core::home();
            let report = ide_session::prepare::find_claude(&env)
                .and_then(|exe| ide_session::accounts::usage_of(&exe, env, &home));
            ide_ui_agent::learn_usage_soon(id, report);
        });
        if spawned.is_err() {
            ide_ui_agent::learn_usage(self.ivars().cx.agent(), &asked, None);
        }
    }
}

/// What the menu says under an account: the plan's windows of a login, else that it bills by token.
fn usage_line(agents: &ide_ui_agent::State, account: &Account) -> String {
    if account.kind == Kind::ApiKey {
        return t("API-Schlüssel, Abrechnung nach Tokens").to_string();
    }
    match ide_ui_agent::account_usage(agents, &account.id) {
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

/// The toolbar item of the Claude account, whose menu `target` fills.
pub(crate) fn toolbar_item(target: &AccountMenu, mtm: MainThreadMarker) -> Retained<NSToolbarItem> {
    let item = NSMenuToolbarItem::initWithItemIdentifier(NSMenuToolbarItem::alloc(mtm), &ns(ACCOUNT));
    item.setLabel(&ns(t("Claude-Konto")));
    item.setShowsIndicator(false);
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    // AppKit never opens an empty menu, so it would never ask the delegate to fill it.
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    menu.setDelegate(Some(ProtocolObject::from_ref(target)));
    item.setMenu(&menu);
    let item = Retained::into_super(item);
    show(target.ivars().cx.agent(), &item);
    item
}

/// Gives `item` the gauge and tooltip of the active account.
fn show(agents: &ide_ui_agent::State, item: &NSToolbarItem) {
    let account = claude_accounts::active();
    let windows = (account.kind == Kind::Login)
        .then(|| ide_ui_agent::account_usage(agents, &account.id))
        .flatten()
        .map(|(_, windows)| windows)
        .unwrap_or_default();
    let five = windows.iter().find(|w| w.name == "five_hour").map(|w| w.used);
    let gauge = gauge(five);
    let tip = format!("{}\n{}", account.name, usage_line(agents, &account));
    item.setImage(crate::util::symbol(gauge, &tip).as_deref());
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
                show(cx.agent(), &item);
            }
        }
    }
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

/// Adds a claude.ai login: asks for a name, then has `claude` sign in in a terminal tab of the window in front, with
/// the new account's configuration folder; the app never sees the login (E21).
fn add_login(cx: &Rc<AppContext>) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(name) = ask_text(mtm, t("Name des Claude-Abos"), "") else {
        return;
    };
    let account = match claude_accounts::add(cx, &name, Kind::Login, None) {
        Ok(account) => account,
        Err(why) => return failed(mtm, &why.0),
    };
    let Some(folder) = account.folder(&claude_accounts::folder()) else {
        return;
    };
    let env = ide_ui_common::workspace_host::environment(std::time::Duration::from_secs(15));
    if let Err(why) = ide_session::accounts::share(&folder, &ide_session::history::config_dir(&env), &ide_core::home())
    {
        return failed(mtm, &why.to_string());
    }
    claude_accounts::activate(&account.id);
    refresh_items(cx);
    let Some(controller) = crate::window::frontmost_in(cx, mtm) else {
        return;
    };
    let line = format!(
        "CLAUDE_CONFIG_DIR={} claude auth login --claudeai",
        quoted(&folder.to_string_lossy())
    );
    crate::terminal::open_passing(
        &controller,
        &ide_core::home(),
        &tf("Anmeldung: {}", &[&account.name]),
        line,
    );
}

/// Adds an API key account: asks for a name and the key, which goes to the keychain.
fn add_key(cx: &Rc<AppContext>) {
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
    let answer = Alert::new(mtm, t("API-Schlüssel hinzufügen"))
        .informative(t(
            "Der Schlüssel aus der Claude Console bleibt im Schlüsselbund dieses Macs.",
        ))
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
    match claude_accounts::add(cx, &name, Kind::ApiKey, Some(&key)) {
        Ok(account) => claude_accounts::activate(&account.id),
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
        let account = Account {
            id: "k".into(),
            name: "Work".into(),
            kind: Kind::ApiKey,
        };
        let agents = ide_ui_agent::State::default();
        assert_eq!(
            usage_line(&agents, &account),
            t("API-Schlüssel, Abrechnung nach Tokens")
        );
        let login = Account {
            kind: Kind::Login,
            ..account
        };
        assert_eq!(usage_line(&agents, &login), t("Verbrauch wird gelesen …"));
    }
}
