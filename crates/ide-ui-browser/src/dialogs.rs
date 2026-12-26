//! The panels a page may ask for: `alert`, `confirm`, `prompt`, a login and choosing files to upload, each as a
//! sheet on the tab's window and naming the site that asks, as WebKit asks of a browser; and the panel that takes a
//! login from macOS AutoFill for the page's form.

use block2::{DynBlock, RcBlock};
use ide_ui_common::alert::{Alert, Role, first};
use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2_app_kit::{
    NSModalResponse, NSModalResponseOK, NSOpenPanel, NSSecureTextField, NSTextContent, NSTextField, NSView, NSWindow,
};
use objc2_foundation::{
    NSArray, NSPoint, NSRect, NSSize, NSString, NSURL, NSURLAuthenticationChallenge, NSURLCredential,
    NSURLCredentialPersistence, NSURLSessionAuthChallengeDisposition,
};
use objc2_web_kit::{WKFrameInfo, WKOpenPanelParameters};
use splat_i18n::{t, tf};

use ide_ui_common::constant;
use ide_ui_common::ui_size::scaled;
use ide_ui_common::util::{guarded, ns};
#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::Dialogs;

/// Where a panel with text fields shows.
pub(crate) struct Place {
    /// The tab's window, unless it is gone.
    pub(crate) window: Option<Retained<NSWindow>>,
    /// Who hears of the panel while it shows.
    #[cfg(feature = "selftest")]
    pub(crate) dialogs: std::rc::Rc<Dialogs>,
}

/// How WebKit takes the answer to a login.
pub(crate) type LoginAnswer = RcBlock<dyn Fn(NSURLSessionAuthChallengeDisposition, *mut NSURLCredential)>;

const FIELD_WIDTH: f64 = 260.0;
const FIELD_HEIGHT: f64 = 24.0;

/// The host of the frame that asks, which the panel names so a page cannot pass itself off as the app.
fn asker(frame: &WKFrameInfo) -> String {
    // SAFETY: The frame and its request are valid while WebKit asks.
    let url = unsafe { frame.request() }.URL();
    url.and_then(|u| u.host()).map_or_else(String::new, |h| h.to_string())
}

/// A panel naming the site whose page shows `message`; `question` for one the page wants an answer to.
fn page_alert(window: &NSWindow, message: &NSString, frame: &WKFrameInfo, question: bool) -> Alert {
    let host = asker(frame);
    let heading = match (host.is_empty(), question) {
        (true, false) => t("Die Seite meldet:").to_string(),
        (true, true) => t("Die Seite fragt:").to_string(),
        (false, false) => tf("Die Seite „{}“ meldet:", &[&host]),
        (false, true) => tf("Die Seite „{}“ fragt:", &[&host]),
    };
    Alert::new(window.mtm(), &heading).informative(&message.to_string())
}

/// A text field of a panel, holding `value`, or a password field.
fn text_field(window: &NSWindow, value: &str, placeholder: &str, secret: bool) -> Retained<NSTextField> {
    let frame = NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(scaled(FIELD_WIDTH), scaled(FIELD_HEIGHT)),
    );
    let field: Retained<NSTextField> = if secret {
        NSSecureTextField::initWithFrame(NSSecureTextField::alloc(window.mtm()), frame).into_super()
    } else {
        NSTextField::initWithFrame(NSTextField::alloc(window.mtm()), frame)
    };
    ide_ui_common::scale::follow(&field);
    field.setStringValue(&ns(value));
    field.setPlaceholderString(Some(&ns(placeholder)));
    ide_ui_common::util::set_label(&field, Some(placeholder));
    field
}

/// A user name field holding `user` and a password field, marked so macOS AutoFill offers the Passwords app's logins.
fn credential_fields(window: &NSWindow, user: &str) -> Vec<Retained<NSTextField>> {
    let name = text_field(window, user, t("Benutzername"), false);
    name.setContentType(Some(constant!(objc2_app_kit::NSTextContentTypeUsername)));
    let password = text_field(window, "", t("Passwort"), true);
    password.setContentType(Some(constant!(objc2_app_kit::NSTextContentTypePassword)));
    vec![name, password]
}

/// `alert` with `fields` below each other, the first focused.
fn add_fields(alert: Alert, fields: &[Retained<NSTextField>]) -> Alert {
    let Some(first) = fields.first() else { return alert };
    let (gap, row) = (scaled(8.0), scaled(FIELD_HEIGHT));
    let count = fields.len() as f64;
    let height = count * row + (count - 1.0) * gap;
    let stack = NSView::initWithFrame(
        NSView::alloc(first.mtm()),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(scaled(FIELD_WIDTH), height)),
    );
    for (index, field) in fields.iter().enumerate() {
        let y = height - (index as f64 + 1.0) * row - index as f64 * gap;
        field.setFrameOrigin(NSPoint::new(0.0, y));
        stack.addSubview(field);
    }
    for pair in fields.windows(2) {
        // SAFETY: Both fields live in the same accessory view, which keeps them for as long as the panel shows.
        unsafe { pair[0].setNextKeyView(Some(&pair[1])) };
    }
    let alert = alert.accessory(&stack);
    alert.ns().layout();
    alert.focus(first)
}

/// Shows `alert` as a sheet of the window at `place`; `done` gets whether its first button closed it and the fields'
/// texts, and counts as cancelled without a window.
fn ask(
    place: &Place,
    alert: Alert,
    fields: Vec<Retained<NSTextField>>,
    done: impl FnOnce(bool, Vec<String>) + 'static,
) {
    let Some(window) = &place.window else {
        return done(false, Vec::new());
    };
    #[cfg(feature = "selftest")]
    let dialogs = std::rc::Rc::clone(&place.dialogs);
    #[cfg(feature = "selftest")]
    dialogs.asks(&alert, &fields);
    alert.sheet(window, move |response| {
        #[cfg(feature = "selftest")]
        dialogs.answered();
        let texts = fields.iter().map(|field| field.stringValue().to_string()).collect();
        done(first(response), texts);
    });
}

/// A JavaScript `alert`; without a window WebKit gets its answer right away.
pub(crate) fn alert(window: Option<&NSWindow>, message: &NSString, frame: &WKFrameInfo, done: &DynBlock<dyn Fn()>) {
    let Some(window) = window else {
        done.call(());
        return;
    };
    let done = done.copy();
    page_alert(window, message, frame, false)
        .button(t("OK"), Role::Plain)
        .sheet(window, move |_| done.call(()));
}

/// A JavaScript `confirm`; without a window it counts as cancelled.
pub(crate) fn confirm(
    window: Option<&NSWindow>,
    message: &NSString,
    frame: &WKFrameInfo,
    done: &DynBlock<dyn Fn(Bool)>,
) {
    let Some(window) = window else {
        done.call((Bool::NO,));
        return;
    };
    let done = done.copy();
    page_alert(window, message, frame, true)
        .button(t("OK"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
        .sheet(window, move |response| done.call((Bool::new(first(response)),)));
}

/// A JavaScript `prompt`, answered with the typed text, or nothing when cancelled or without a window.
pub(crate) fn prompt(
    place: &Place,
    question: &NSString,
    default: Option<&NSString>,
    frame: &WKFrameInfo,
    done: &DynBlock<dyn Fn(*mut NSString)>,
) {
    let Some(window) = &place.window else {
        done.call((std::ptr::null_mut(),));
        return;
    };
    let alert = page_alert(window, question, frame, true)
        .button(t("OK"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain);
    let default = default.map(|d| d.to_string()).unwrap_or_default();
    let field = text_field(window, &default, "", false);
    let alert = add_fields(alert, std::slice::from_ref(&field));
    let done = done.copy();
    ask(place, alert, vec![field], move |ok, texts| {
        let text = ok.then(|| ns(texts.first().map_or("", String::as_str)));
        let pointer = text
            .as_ref()
            .map_or(std::ptr::null_mut(), |t| Retained::as_ptr(t).cast_mut());
        done.call((pointer,));
    });
}

/// Asks for the user name and password a site's HTTP login wants. They live in memory until the app quits, so the
/// page's other requests need no second asking, and are never written anywhere; "Abbrechen" lets the page show
/// the server's answer to a missing login.
pub(crate) fn login(place: &Place, challenge: &NSURLAuthenticationChallenge, done: LoginAnswer) {
    let refuse = NSURLSessionAuthChallengeDisposition::RejectProtectionSpace;
    let Some(window) = &place.window else {
        done.call((refuse, std::ptr::null_mut()));
        return;
    };
    let space = challenge.protectionSpace();
    let mut detail = vec![];
    if challenge.previousFailureCount() > 0 {
        detail.push(t("Benutzername oder Passwort waren falsch."));
    }
    detail.push(t("Die Seite verlangt einen Benutzernamen und ein Passwort."));
    if !space.receivesCredentialSecurely() {
        detail.push(t(
            "Die Verbindung ist nicht verschlüsselt, das Passwort wird lesbar übertragen.",
        ));
    }
    let alert = Alert::new(window.mtm(), &tf("Anmelden bei „{}“", &[&space.host().to_string()]))
        .informative(&detail.join(" "))
        .button(t("Anmelden"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain);
    let proposed = challenge
        .proposedCredential()
        .and_then(|credential| credential.user())
        .map(|user| user.to_string())
        .unwrap_or_default();
    let fields = credential_fields(window, &proposed);
    let alert = add_fields(alert, &fields);
    ask(place, alert, fields, move |ok, texts| {
        let [user, password] = texts.as_slice() else {
            done.call((refuse, std::ptr::null_mut()));
            return;
        };
        if !ok {
            done.call((refuse, std::ptr::null_mut()));
            return;
        }
        let credential = NSURLCredential::credentialWithUser_password_persistence(
            &ns(user),
            &ns(password),
            NSURLCredentialPersistence::ForSession,
        );
        let pointer = Retained::as_ptr(&credential).cast_mut();
        done.call((NSURLSessionAuthChallengeDisposition::UseCredential, pointer));
    });
}

/// Asks for the login to fill into the form of the page at `host`, offering what macOS AutoFill has; `done` gets
/// the user name and password unless the user cancelled. `plain` for a page that sends them unencrypted.
pub(crate) fn fill_login(place: &Place, host: &str, plain: bool, done: impl Fn(String, String) + 'static) {
    let Some(window) = &place.window else { return };
    let mut detail = vec![t(
        "Wähle im Feld eine Anmeldung aus Passwörter; die App trägt sie in das Formular der Seite ein und behält sie nicht.",
    )];
    if plain {
        detail.push(t(
            "Die Verbindung ist nicht verschlüsselt, das Passwort wird lesbar übertragen.",
        ));
    }
    let alert = Alert::new(window.mtm(), &tf("Anmeldung für „{}“ ausfüllen", &[host]))
        .informative(&detail.join(" "))
        .button(t("Ausfüllen"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain);
    let fields = credential_fields(window, "");
    let mut alert = add_fields(alert, &fields);
    // macOS AutoFill offers the Passwords app's logins for other sites only in the password field, and fills the
    // user name field beside it from there.
    if let Some(password) = fields.last() {
        alert = alert.focus(password);
    }
    ask(place, alert, fields, move |ok, texts| {
        if let (true, [user, password]) = (ok, texts.as_slice())
            && !(user.is_empty() && password.is_empty())
        {
            done(user.clone(), password.clone());
        }
    });
}

/// The files a page's upload field gets: only those the user picks in the open panel.
pub(crate) fn choose_files(
    window: Option<&NSWindow>,
    parameters: &WKOpenPanelParameters,
    done: &DynBlock<dyn Fn(*mut NSArray<NSURL>)>,
) {
    let Some(window) = window else {
        done.call((std::ptr::null_mut(),));
        return;
    };
    let panel = NSOpenPanel::openPanel(window.mtm());
    // SAFETY: Plain properties of the parameters WebKit passes for this request.
    let (multiple, folders) = unsafe { (parameters.allowsMultipleSelection(), parameters.allowsDirectories()) };
    panel.setAllowsMultipleSelection(multiple);
    panel.setCanChooseDirectories(folders);
    panel.setCanChooseFiles(true);
    let done = done.copy();
    let chosen = panel.clone();
    let handler = RcBlock::new(move |response: NSModalResponse| {
        guarded((), || {
            // WebKit waits for its completion handler, so it is called even when reading the choice panics.
            let urls = guarded(None, || (response == NSModalResponseOK).then(|| chosen.URLs()));
            let pointer = urls
                .as_ref()
                .map_or(std::ptr::null_mut(), |urls| Retained::as_ptr(urls).cast_mut());
            done.call((pointer,));
        });
    });
    panel.beginSheetModalForWindow_completionHandler(window, &handler);
}
