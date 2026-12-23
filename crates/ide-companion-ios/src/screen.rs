//! What the screens that fetch from a Mac share: their waiting, failed and empty states, alerts and confirmation
//! sheets, swipe and context-menu actions, and the words for changes, times and sizes.

use std::ptr::NonNull;

use block2::RcBlock;
use ide_companion::{Action, Change, CiEnd, Detail, Status, Want};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, Bool, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, Message, msg_send, sel};
use objc2_foundation::{
    NSArray, NSAttributedString, NSByteCountFormatter, NSByteCountFormatterCountStyle, NSDate, NSDictionary,
    NSMutableAttributedString, NSRelativeDateTimeFormatter, NSString,
};
use objc2_ui_kit::{
    UIAction, UIAlertAction, UIAlertActionStyle, UIAlertController, UIAlertControllerStyle, UIBarButtonItem,
    UIBarButtonItemStyle, UIColor, UIContentUnavailableConfiguration, UIContextMenuConfiguration, UIContextualAction,
    UIContextualActionStyle, UIControlEvents, UIImage, UIMenu, UIMenuElement, UIMenuElementAttributes,
    UINavigationItem, UIRefreshControl, UIScrollView, UISwipeActionsConfiguration, UITextAutocapitalizationType,
    UITextAutocorrectionType, UITextField, UIView, UIViewController,
};
use splat_i18n::t;

use crate::appearance::{guarded, ns};
use crate::remote;
use crate::view_kit::Text;

/// Fetches `want` for `this`; `show` runs on the main thread with the answer while `this` still exists.
pub(crate) fn load<C: Message + 'static>(
    this: &C,
    mtm: MainThreadMarker,
    want: Want,
    demo: bool,
    show: impl FnOnce(&C, Result<Detail, String>) + 'static,
) {
    let weak = Weak::from(this);
    remote::fetch_while(mtm, want, demo, remote::watch(this), move |_, found| {
        if let Some(this) = weak.load() {
            show(&this, found);
        }
    });
}

/// Has the Mac carry out `action` for `from`; `then` learns whether it did, after a refusal showed in an alert.
pub(crate) fn perform<C: Message + AsRef<UIViewController> + 'static>(
    from: &C,
    action: Action,
    demo: bool,
    then: impl FnOnce(&C, bool) + 'static,
) {
    let weak = Weak::from(from);
    let mtm = from.as_ref().mtm();
    remote::act_while(mtm, action, demo, remote::watch(from), move |_, done| {
        let Some(from) = weak.load() else { return };
        if let Err(why) = &done {
            alert(from.as_ref(), t("Nicht ausgeführt"), why);
        }
        then(&from, done.is_ok());
    });
}

/// Covers `vc` with the waiting state, saying the Mac is being asked.
pub(crate) fn loading(vc: &UIViewController) {
    let state = UIContentUnavailableConfiguration::loadingConfiguration(vc.mtm());
    state.setText(Some(&ns(t("Wird vom Mac geholt …"))));
    show_state(vc, Some(&state));
}

/// Covers `vc` with why nothing came, and a button that calls `retry`.
pub(crate) fn failed(vc: &UIViewController, why: &str, retry: impl Fn() + 'static) {
    let texts = (t("Nicht geladen"), why);
    offer(vc, "exclamationmark.icloud", texts, t("Erneut versuchen"), retry);
}

/// Covers `vc` with symbol `symbol`, a title and what it means, and a button titled `button` that calls `f`.
pub(crate) fn offer(
    vc: &UIViewController,
    symbol: &str,
    (title, why): (&str, &str),
    button: &str,
    f: impl Fn() + 'static,
) {
    let state = empty_state(vc.mtm(), symbol, title, Some(why));
    let look = state.button();
    look.setTitle(Some(&ns(button)));
    state.setButton(&look);
    state
        .buttonProperties()
        .setPrimaryAction(Some(&action(vc.mtm(), "", None, f)));
    show_state(vc, Some(&state));
}

/// Covers `vc` with symbol `symbol`, `text` and `secondary`, for a screen with nothing to show.
pub(crate) fn empty(vc: &UIViewController, symbol: &str, text: &str, secondary: Option<&str>) {
    show_state(vc, Some(&empty_state(vc.mtm(), symbol, text, secondary)));
}

/// Takes the waiting, failed or empty state off `vc`.
pub(crate) fn clear(vc: &UIViewController) {
    show_state(vc, None);
}

/// The point size of an empty state's symbol, about as large as UIKit shows an SF Symbol there.
const EMPTY_POINTS: f64 = 44.0;

fn empty_state(
    mtm: MainThreadMarker,
    symbol: &str,
    text: &str,
    secondary: Option<&str>,
) -> Retained<UIContentUnavailableConfiguration> {
    let state = UIContentUnavailableConfiguration::emptyConfiguration(mtm);
    state.setImage(crate::appearance::image(symbol, EMPTY_POINTS).as_deref());
    state.setText(Some(&ns(text)));
    state.setSecondaryText(secondary.map(ns).as_deref());
    state
}

fn show_state(vc: &UIViewController, state: Option<&UIContentUnavailableConfiguration>) {
    vc.setContentUnavailableConfiguration(state.map(ProtocolObject::from_ref));
}

/// A pull-to-refresh control for `scroll` that calls `refresh`.
pub(crate) fn refresher(scroll: &UIScrollView, refresh: impl Fn() + 'static) {
    let control = UIRefreshControl::new(scroll.mtm());
    control.addAction_forControlEvents(&action(scroll.mtm(), "", None, refresh), UIControlEvents::ValueChanged);
    scroll.setRefreshControl(Some(&control));
}

/// Stops `scroll`'s pull-to-refresh spinner.
pub(crate) fn refreshed(scroll: &UIScrollView) {
    if let Some(control) = scroll.refreshControl() {
        control.endRefreshing();
    }
}

/// A navigation bar button with SF Symbol `symbol` read out as `label`, or with text `label` without a symbol.
pub(crate) fn bar_item(
    mtm: MainThreadMarker,
    label: &str,
    symbol: Option<&str>,
    prominent: bool,
    f: impl Fn() + 'static,
) -> Retained<UIBarButtonItem> {
    let item =
        UIBarButtonItem::initWithPrimaryAction(UIBarButtonItem::alloc(mtm), Some(&action(mtm, label, symbol, f)));
    if prominent {
        item.setStyle(UIBarButtonItemStyle::Prominent);
    }
    item
}

/// A menu action titled `title`, with SF Symbol `symbol`, that calls `f`.
pub(crate) fn action(
    mtm: MainThreadMarker,
    title: &str,
    symbol: Option<&str>,
    f: impl Fn() + 'static,
) -> Retained<UIAction> {
    let block = RcBlock::new(move |_: NonNull<UIAction>| guarded((), &f));
    let image = symbol.and_then(|s| UIImage::systemImageNamed(&ns(s)));
    // SAFETY: the action copies the block, which owns everything it calls.
    unsafe {
        UIAction::actionWithTitle_image_identifier_handler(
            &ns(title),
            image.as_deref(),
            None,
            RcBlock::as_ptr(&block),
            mtm,
        )
    }
}

/// A red menu action that names what it destroys.
pub(crate) fn destructive(
    mtm: MainThreadMarker,
    title: &str,
    symbol: &str,
    f: impl Fn() + 'static,
) -> Retained<UIAction> {
    let action = action(mtm, title, Some(symbol), f);
    action.setAttributes(UIMenuElementAttributes::Destructive);
    action
}

/// The context menu of a row with `actions`, none without.
pub(crate) fn menu(
    mtm: MainThreadMarker,
    actions: Vec<Retained<UIAction>>,
) -> Option<Retained<UIContextMenuConfiguration>> {
    if actions.is_empty() {
        return None;
    }
    let children: Vec<Retained<UIMenuElement>> = actions.into_iter().map(Retained::into_super).collect();
    let children = NSArray::from_retained_slice(&children);
    let provider = RcBlock::new(move |_: NonNull<NSArray<UIMenuElement>>| -> *mut UIMenu {
        let Some(mtm) = MainThreadMarker::new() else {
            return std::ptr::null_mut();
        };
        Retained::autorelease_return(UIMenu::menuWithTitle_children(&ns(""), &children, mtm))
    });
    // SAFETY: the configuration copies the provider block, which owns the menu's actions.
    Some(unsafe {
        UIContextMenuConfiguration::configurationWithIdentifier_previewProvider_actionProvider(
            None,
            std::ptr::null_mut(),
            RcBlock::as_ptr(&provider),
            mtm,
        )
    })
}

/// A swipe action titled `title` in `colour` with SF Symbol `symbol`.
pub(crate) fn swipe(
    mtm: MainThreadMarker,
    title: &str,
    symbol: &str,
    colour: &UIColor,
    f: impl Fn() + 'static,
) -> Retained<UIContextualAction> {
    let block = RcBlock::new(
        move |_: NonNull<UIContextualAction>, _: NonNull<UIView>, done: NonNull<block2::DynBlock<dyn Fn(Bool)>>| {
            guarded((), &f);
            // SAFETY: UIKit passes a completion block that is valid for the call.
            unsafe { done.as_ref() }.call((Bool::YES,));
        },
    );
    // The destructive style would take the row away at once; the red colour alone marks what asks first.
    let style = UIContextualActionStyle::Normal;
    // SAFETY: the action copies the block, which owns everything it calls.
    let action = unsafe {
        UIContextualAction::contextualActionWithStyle_title_handler(
            style,
            Some(&ns(title)),
            RcBlock::as_ptr(&block),
            mtm,
        )
    };
    action.setBackgroundColor(Some(colour));
    action.setImage(UIImage::systemImageNamed(&ns(symbol)).as_deref());
    action
}

/// The swipe actions of a row, none without.
pub(crate) fn swipes(
    mtm: MainThreadMarker,
    actions: &[Retained<UIContextualAction>],
) -> Option<Retained<UISwipeActionsConfiguration>> {
    let swipes = UISwipeActionsConfiguration::configurationWithActions(&NSArray::from_retained_slice(actions), mtm);
    swipes.setPerformsFirstActionWithFullSwipe(false);
    (!actions.is_empty()).then_some(swipes)
}

/// Tells the user `message` under `title`.
pub(crate) fn alert(from: &UIViewController, title: &str, message: &str) {
    let mtm = from.mtm();
    let alert = UIAlertController::alertControllerWithTitle_message_preferredStyle(
        Some(&ns(title)),
        Some(&ns(message)),
        UIAlertControllerStyle::Alert,
        mtm,
    );
    alert.addAction(&UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(t("OK"))),
        UIAlertActionStyle::Default,
        None,
        mtm,
    ));
    from.presentViewController_animated_completion(&alert, true, None);
}

/// Asks for one line in an alert titled `title` under `message`, its field showing `placeholder` and taking text as
/// typed, without capitals or corrections; `button` hands the line to `done`.
pub(crate) fn ask_line(
    from: &UIViewController,
    title: &str,
    message: &str,
    placeholder: &str,
    button: &str,
    done: impl Fn(String) + 'static,
) {
    let mtm = from.mtm();
    let alert = UIAlertController::alertControllerWithTitle_message_preferredStyle(
        Some(&ns(title)),
        Some(&ns(message)),
        UIAlertControllerStyle::Alert,
        mtm,
    );
    let placeholder = placeholder.to_owned();
    let setup = RcBlock::new(move |field: NonNull<UITextField>| {
        guarded((), || {
            // SAFETY: UIKit passes the alert's new text field, valid for the call.
            let field = unsafe { field.as_ref() };
            field.setPlaceholder(Some(&ns(&placeholder)));
            set_traits(
                field,
                &[
                    (sel!(setAutocapitalizationType:), UITextAutocapitalizationType::None.0),
                    (sel!(setAutocorrectionType:), UITextAutocorrectionType::No.0),
                ],
            );
        });
    });
    alert.addTextFieldWithConfigurationHandler(Some(&setup));
    let weak = Weak::from(&*alert);
    let block = RcBlock::new(move |_: NonNull<UIAlertAction>| {
        let line = weak
            .load()
            .and_then(|a| a.textFields())
            .and_then(|fields| fields.firstObject())
            .and_then(|field| field.text())
            .map(|text| text.to_string())
            .unwrap_or_default();
        guarded((), || done(line));
    });
    alert.addAction(&UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(t("Abbrechen"))),
        UIAlertActionStyle::Cancel,
        None,
        mtm,
    ));
    let confirm =
        UIAlertAction::actionWithTitle_style_handler(Some(&ns(button)), UIAlertActionStyle::Default, Some(&block), mtm);
    alert.addAction(&confirm);
    alert.setPreferredAction(Some(&confirm));
    from.presentViewController_animated_completion(&alert, true, None);
}

/// Asks in an action sheet whether to do what `title` and `message` name; `button` does it, red when `destructive`.
pub(crate) fn confirm(
    from: &UIViewController,
    title: &str,
    message: &str,
    button: &str,
    destructive: bool,
    f: impl Fn() + 'static,
) {
    let mtm = from.mtm();
    let sheet = UIAlertController::alertControllerWithTitle_message_preferredStyle(
        Some(&ns(title)),
        Some(&ns(message)),
        UIAlertControllerStyle::ActionSheet,
        mtm,
    );
    let block = RcBlock::new(move |_: NonNull<UIAlertAction>| guarded((), &f));
    let style = if destructive {
        UIAlertActionStyle::Destructive
    } else {
        UIAlertActionStyle::Default
    };
    sheet.addAction(&UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(button)),
        style,
        Some(&block),
        mtm,
    ));
    sheet.addAction(&UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(t("Abbrechen"))),
        UIAlertActionStyle::Cancel,
        None,
        mtm,
    ));
    if let (Some(popover), Some(view)) = (sheet.popoverPresentationController(), from.view()) {
        popover.setSourceView(Some(&view));
    }
    from.presentViewController_animated_completion(&sheet, true, None);
}

/// Shows `text` under the navigation bar's title: as its subtitle where iOS has one, else as its prompt.
pub(crate) fn subtitle(item: &UINavigationItem, text: Option<&str>) {
    let text = text.map(ns);
    if item.respondsToSelector(sel!(setSubtitle:)) {
        let value: Option<&NSString> = text.as_deref();
        // SAFETY: iOS 26 added `subtitle` to UINavigationItem as an optional string, which the check confirmed.
        let _: () = unsafe { msg_send![item, setSubtitle: value] };
    } else {
        item.setPrompt(text.as_deref());
    }
}

/// The SF Symbol and colour of a file changed in `change`.
pub(crate) fn change_symbol(change: Change) -> (&'static str, Retained<UIColor>) {
    match change {
        Change::Added => ("plus.circle.fill", UIColor::systemGreenColor()),
        Change::Modified => ("pencil.circle.fill", UIColor::systemOrangeColor()),
        Change::Deleted => ("minus.circle.fill", UIColor::systemRedColor()),
        Change::Renamed => ("arrow.right.circle.fill", UIColor::systemBlueColor()),
        Change::Untracked => ("questionmark.circle.fill", UIColor::systemGrayColor()),
    }
}

/// How a CI run or job went, in words.
pub(crate) fn ci_text(status: Status, end: CiEnd) -> &'static str {
    match (status, end) {
        (Status::Running, _) => t("Läuft"),
        (Status::Waiting, _) => t("Wartet"),
        (Status::Failed, _) => t("Fehlgeschlagen"),
        (Status::Idle, CiEnd::Success) => t("Erfolgreich"),
        (Status::Idle, CiEnd::Cancelled) => t("Abgebrochen"),
        (Status::Idle, CiEnd::Skipped) => t("Übersprungen"),
        (Status::Idle, CiEnd::Neutral) => t("Ohne Ergebnis"),
    }
}

/// The SF Symbol and colour of how a CI run or job went; only success is green.
pub(crate) fn ci_symbol(status: Status, end: CiEnd) -> (&'static str, Retained<UIColor>) {
    match (status, end) {
        (Status::Running, _) => ("arrow.triangle.2.circlepath.circle.fill", UIColor::systemBlueColor()),
        (Status::Waiting, _) => ("pause.circle.fill", UIColor::systemOrangeColor()),
        (Status::Failed, _) => ("xmark.circle.fill", UIColor::systemRedColor()),
        (Status::Idle, CiEnd::Success) => ("checkmark.circle.fill", UIColor::systemGreenColor()),
        (Status::Idle, CiEnd::Cancelled) => ("slash.circle.fill", UIColor::systemGrayColor()),
        (Status::Idle, CiEnd::Skipped) => ("arrow.uturn.right.circle.fill", UIColor::systemGrayColor()),
        (Status::Idle, CiEnd::Neutral) => ("minus.circle.fill", UIColor::systemGrayColor()),
    }
}

/// `+added −removed` in green and red, then `rest` in the secondary colour, for a changed file's row.
pub(crate) fn counts(added: Option<u32>, removed: Option<u32>, rest: &str) -> Retained<NSAttributedString> {
    let text = NSMutableAttributedString::new();
    let font = Text::Subheadline.mono();
    let mut parts: Vec<(String, Retained<UIColor>)> = Vec::new();
    if let Some(added) = added.filter(|n| *n > 0) {
        parts.push((format!("+{added}"), UIColor::systemGreenColor()));
    }
    if let Some(removed) = removed.filter(|n| *n > 0) {
        parts.push((format!("−{removed}"), UIColor::systemRedColor()));
    }
    for (n, (part, colour)) in parts.iter().enumerate() {
        let part = if n > 0 { format!(" {part}") } else { part.clone() };
        text.appendAttributedString(&piece(&part, &font, colour));
    }
    if !rest.is_empty() {
        let gap = if parts.is_empty() { "" } else { "  " };
        let plain = Text::Subheadline.font();
        text.appendAttributedString(&piece(&format!("{gap}{rest}"), &plain, &UIColor::secondaryLabelColor()));
    }
    NSAttributedString::initWithAttributedString(NSAttributedString::alloc(), &text)
}

fn piece(text: &str, font: &objc2_ui_kit::UIFont, colour: &UIColor) -> Retained<NSAttributedString> {
    // SAFETY: the attribute names are immutable strings UIKit exports.
    let (f, c) = unsafe {
        (
            objc2_ui_kit::NSFontAttributeName,
            objc2_ui_kit::NSForegroundColorAttributeName,
        )
    };
    let values: [&AnyObject; 2] = [font.as_ref(), colour.as_ref()];
    let attributes = NSDictionary::from_slices(&[f, c], &values);
    // SAFETY: each attribute holds the type UIKit expects for its name: a font and a colour.
    unsafe { NSAttributedString::initWithString_attributes(NSAttributedString::alloc(), &ns(text), Some(&attributes)) }
}

/// How long ago `at`, milliseconds since 1970, was, such as „vor 5 Minuten“.
pub(crate) fn ago(at: u64) -> String {
    let formatter = NSRelativeDateTimeFormatter::new();
    let date = NSDate::dateWithTimeIntervalSince1970(at as f64 / 1000.0);
    formatter
        .localizedStringForDate_relativeToDate(&date, &NSDate::now())
        .to_string()
}

/// A file's size in the user's words, such as „2 KB“.
pub(crate) fn size(bytes: u64) -> String {
    NSByteCountFormatter::stringFromByteCount_countStyle(
        i64::try_from(bytes).unwrap_or(i64::MAX),
        NSByteCountFormatterCountStyle::File,
    )
    .to_string()
}

/// The last part of path `path`, and the folder before it, `""` at the top.
pub(crate) fn split_path(path: &str) -> (&str, &str) {
    match path.rsplit_once('/') {
        Some((folder, name)) => (name, folder),
        None => (path, ""),
    }
}

/// Sets text input traits such as `setAutocorrectionType:` on `view`, each taking one NSInteger enum. UIKit's text
/// fields and views forward them to another object, so objc2's checked message sends (and key-value coding) do not
/// find them; the runtime's own send does.
pub(crate) fn set_traits<T: objc2::Message>(view: &T, traits: &[(Sel, isize)]) {
    let send: unsafe extern "C-unwind" fn(&T, Sel, isize) =
        // SAFETY: `objc_msgSend` takes the receiver, the selector and the arguments of the method it calls.
        unsafe { std::mem::transmute(objc2::ffi::objc_msgSend as unsafe extern "C-unwind" fn()) };
    for (selector, value) in traits {
        // SAFETY: the callers pass setters of UITextInputTraits, which take one NSInteger and return nothing, to a
        // text field or view, which answers them.
        unsafe { send(view, *selector, *value) };
    }
}
