use crate::interface_size::{self, Aspect};
use crate::paint;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSCellImagePosition, NSColor, NSControl, NSEventModifierFlags, NSImage, NSImageScaling,
    NSImageSymbolConfiguration, NSMenu, NSMenuDelegate, NSMenuItem, NSTableView, NSTextField, NSView,
};
use objc2_foundation::{NSRect, NSString};

pub fn ns(s: &str) -> Retained<NSString> {
    NSString::from_str(s)
}

/// How many arguments the method behind `selector` takes: its name has one colon for each.
fn arguments_of(selector: Sel) -> usize {
    selector.name().to_bytes().iter().filter(|&&byte| byte == b':').count()
}

/// Whether `object` answers `action`, itself or through an object it hands the action on to, as a window's controller
/// does with the commands of its areas; its class alone knows only the first.
pub fn responds(object: &AnyObject, action: Sel) -> bool {
    object
        .downcast_ref::<NSObject>()
        .is_some_and(|object| object.respondsToSelector(action))
}

/// Whether `target` answers `action` with one argument, the sender, as AppKit sends it.
fn answers(target: &AnyObject, action: Sel) -> bool {
    arguments_of(action) == 1 && responds(target, action)
}

pub fn set_action(control: &NSControl, target: &AnyObject, action: Sel) {
    assert!(answers(target, action), "the target has no action {action:?}");
    // SAFETY: The target answers the action that takes the sender, checked above; AppKit holds the target as
    // a zeroing weak reference, so one that is gone gets nothing.
    unsafe {
        control.setTarget(Some(target));
        control.setAction(Some(action));
    }
}

/// Has a double click on a row of `view` send `action` to `target`, which becomes the target of its click too.
pub fn set_double_action(view: &NSTableView, target: &AnyObject, action: Sel) {
    assert!(answers(target, action), "the target has no action {action:?}");
    // SAFETY: The target answers the action that takes the sender, checked above; AppKit holds the target as
    // a zeroing weak reference, so one that is gone gets nothing.
    unsafe {
        view.setTarget(Some(target));
        view.setDoubleAction(Some(action));
    }
}

/// Gives `view` a context menu that `delegate` fills each time it opens.
pub fn context_menu<D>(mtm: MainThreadMarker, view: &NSView, delegate: &D) -> Retained<NSMenu>
where
    D: NSMenuDelegate + Message,
{
    let menu = NSMenu::new(mtm);
    menu.setDelegate(Some(ProtocolObject::from_ref(delegate)));
    // SAFETY: The view holds the menu strongly and the menu its delegate as a zeroing weak reference, so neither can
    // dangle; the menu is new and belongs to no other view.
    unsafe { view.setMenu(Some(&menu)) };
    menu
}

/// Has `item` send its action to `target` instead of along the responder chain.
pub fn set_target(item: &NSMenuItem, target: &AnyObject) {
    let action = item.action();
    assert!(
        action.is_some_and(|action| answers(target, action)),
        "the target has no action {action:?}"
    );
    // SAFETY: The target answers the item's action that takes the sender, checked above; AppKit holds the
    // target as a zeroing weak reference.
    unsafe { item.setTarget(Some(target)) };
}

/// An SF Symbol, or one the app draws itself at the size of the activity bar's, described for VoiceOver.
pub fn symbol(name: &str, description: &str) -> Option<Retained<NSImage>> {
    if super::own_symbol::is_own_symbol(name) {
        return super::own_symbol::own_symbol(name, description, crate::style::symbol::LARGE);
    }
    NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(name), Some(&ns(description)))
}

/// The symbol `name` at `points`, an SF Symbol's in the regular weight, described for VoiceOver.
pub fn symbol_at(name: &str, description: &str, points: f64) -> Option<Retained<NSImage>> {
    if super::own_symbol::is_own_symbol(name) {
        return super::own_symbol::own_symbol(name, description, points);
    }
    symbol(name, description)?.imageWithSymbolConfiguration(
        &NSImageSymbolConfiguration::configurationWithPointSize_weight(
            points,
            crate::constant!(objc2_app_kit::NSFontWeightRegular),
        ),
    )
}

/// `image`, a template, drawn in `color` as an image of its own, which follows the appearance where it is drawn.
pub fn tinted(image: &NSImage, color: &NSColor) -> Retained<NSImage> {
    let (image, color) = (image.retain(), color.retain());
    let size = image.size();
    let draw = block2::RcBlock::new(move |rect: NSRect| -> Bool {
        super::guarded(Bool::NO, || {
            image.drawInRect(rect);
            color.set();
            objc2_app_kit::NSRectFillUsingOperation(rect, objc2_app_kit::NSCompositingOperation::SourceAtop);
            Bool::YES
        })
    });
    NSImage::imageWithSize_flipped_drawingHandler(size, false, &draw)
}

/// `image`, a template, in four colours that meet in its middle, as Google's star shows them: `points` are the
/// colours of its left, top, right and bottom.
pub fn four_colours(image: &NSImage, points: &[Retained<NSColor>; 4]) -> Retained<NSImage> {
    let image = image.retain();
    let [left, top, right, bottom] = points.clone();
    let size = image.size();
    let draw = block2::RcBlock::new(move |rect: NSRect| -> Bool {
        super::guarded(Bool::NO, || {
            image.drawInRect(rect);
            if let Some(context) = objc2_app_kit::NSGraphicsContext::currentContext() {
                context.setCompositingOperation(objc2_app_kit::NSCompositingOperation::SourceAtop);
            }
            let fill = |from: &NSColor, to: &NSColor, rect: NSRect, angle: f64| {
                let colors = objc2_foundation::NSArray::from_slice(&[from, to]);
                let gradient = objc2_app_kit::NSGradient::initWithColors(
                    <objc2_app_kit::NSGradient as objc2::AnyThread>::alloc(),
                    &colors,
                );
                if let Some(gradient) = gradient {
                    gradient.drawInRect_angle(rect, angle);
                }
            };
            fill(&left, &right, rect, 0.0);
            let half = NSRect::new(
                rect.origin,
                objc2_foundation::NSSize::new(rect.size.width, rect.size.height / 2.0),
            );
            let upper = NSRect::new(
                objc2_foundation::NSPoint::new(rect.origin.x, rect.origin.y + half.size.height),
                half.size,
            );
            fill(&bottom, &bottom.colorWithAlphaComponent(0.0), half, 90.0);
            fill(&top.colorWithAlphaComponent(0.0), &top, upper, 90.0);
            Bool::YES
        })
    });
    NSImage::imageWithSize_flipped_drawingHandler(size, false, &draw)
}

/// A borderless button titled `title` that sends `action` along the responder chain, or to `target` when given.
pub fn borderless_button(
    mtm: MainThreadMarker,
    title: &str,
    target: Option<&AnyObject>,
    action: Sel,
) -> Retained<NSButton> {
    // Not `buttonWithTitle:`, for the reason `symbol_button` gives.
    let button = NSButton::initWithFrame(NSButton::alloc(mtm), NSRect::ZERO);
    button.setBordered(false);
    button.setTitle(&ns(title));
    if let Some(cell) = button.cell() {
        cell.setWraps(false);
    }
    // SAFETY: A nil target sends the action along the responder chain, where only an object that answers it gets it.
    unsafe { button.setAction(Some(action)) };
    if let Some(target) = target {
        set_action(&button, target, action);
    }
    button.sizeToFit();
    button
}

/// A borderless button showing the symbol `name` at `points`, labelled `description` for VoiceOver and its tooltip.
pub fn symbol_button(
    mtm: MainThreadMarker,
    name: &str,
    description: &str,
    points: f64,
    target: Option<&AnyObject>,
    action: Sel,
) -> Retained<NSButton> {
    let image = symbol_at(name, description, points).unwrap_or_default();
    // Not `buttonWithImage:`: it sizes the button while it still has a bezel, which on macOS 27 measures the bezel
    // and costs several times what the whole button does without it, a startup cost with many rows of buttons.
    let button = NSButton::initWithFrame(NSButton::alloc(mtm), NSRect::ZERO);
    button.setBordered(false);
    button.setImagePosition(NSCellImagePosition::ImageOnly);
    button.setImageScaling(NSImageScaling::ScaleProportionallyDown);
    button.setImage(Some(&image));
    // SAFETY: A nil target sends the action along the responder chain, where only an object that answers it gets it.
    unsafe { button.setAction(Some(action)) };
    if let Some(target) = target {
        set_action(&button, target, action);
    }
    button.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithPointSize_weight(
        points,
        crate::constant!(objc2_app_kit::NSFontWeightRegular),
    )));
    button.setToolTip(Some(&ns(description)));
    button.sizeToFit();
    button
}

/// Draws the symbol of `button` at `points`. A symbol from [`symbol_at`] keeps the size it was made at whatever the
/// button is set to, so the image takes the new one as well.
pub fn size_symbol(button: &NSButton, points: f64) {
    let size = NSImageSymbolConfiguration::configurationWithPointSize_weight(
        points,
        crate::constant!(objc2_app_kit::NSFontWeightRegular),
    );
    if let Some(image) = button
        .image()
        .and_then(|image| image.imageWithSymbolConfiguration(&size))
    {
        button.setImage(Some(&image));
    }
    button.setSymbolConfiguration(Some(&size));
}

/// Shows `name` with the tool tip `description` on `button` for a moment, as the answer to a click that changes
/// nothing on screen, then puts its own picture and tool tip back.
pub fn acknowledge(button: &NSButton, name: &str, description: &str) {
    // Still shown from the click before, whose end puts back what the button really shows.
    if button.toolTip().is_some_and(|tip| tip.to_string() == description) {
        return;
    }
    let mtm = button.mtm();
    let before = (button.image(), button.toolTip());
    if let Some(image) = symbol(name, description) {
        button.setImage(Some(&image));
    }
    button.setToolTip(Some(&ns(description)));
    let button = dispatch2::MainThreadBound::new((button.retain(), before), mtm);
    super::main_after(std::time::Duration::from_millis(1500), move || {
        // SAFETY: main_after runs its work on the main thread.
        let mtm = unsafe { MainThreadMarker::new_unchecked() };
        let (button, (image, tip)) = button.into_inner(mtm);
        button.setImage(image.as_deref());
        button.setToolTip(tip.as_deref());
    });
}

/// Sets what VoiceOver calls `control`, or takes it back with `None`. VoiceOver reads a control through its cell, which
/// does not see what is set on the control itself, so both get it.
pub fn set_label(control: &NSControl, label: Option<&str>) {
    let label = label.map(ns);
    control.setAccessibilityLabel(label.as_deref());
    if let Some(cell) = control.cell() {
        cell.setAccessibilityLabel(label.as_deref());
    }
}

/// Keeps VoiceOver from reading `control`, decoration or text said elsewhere; as with `set_label`, its cell too.
pub fn hide_from_voiceover(control: &NSControl) {
    control.setAccessibilityElement(false);
    if let Some(cell) = control.cell() {
        cell.setAccessibilityElement(false);
    }
}

/// Makes VoiceOver name `control` by the label `title` beside it; as with `set_label`, its cell too.
pub fn set_title_element(control: &NSControl, title: &NSTextField) {
    // SAFETY: The title element is a label, the type AppKit expects there; the control and its cell hold it weakly.
    unsafe { control.setAccessibilityTitleUIElement(Some(title)) };
    if let Some(cell) = control.cell() {
        // SAFETY: The cell takes the same label as title element and holds it weakly too, while the view tree keeps it.
        unsafe { cell.setAccessibilityTitleUIElement(Some(title)) };
    }
}

/// A label that does not wrap or take input.
#[expect(clippy::disallowed_methods, reason = "every other view gets its labels from here")]
pub fn label(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    NSTextField::labelWithString(&ns(text), mtm)
}

/// The head of a section, in small capitals as the sidebar's sections read.
pub fn section_label(mtm: MainThreadMarker, title: &str) -> Retained<NSTextField> {
    let label = label(mtm, &title.to_uppercase());
    interface_size::keep(&*label, Aspect::Font, |label| {
        label.setFont(Some(&crate::style::bold(interface_size::scaled(10.0))));
    });
    label.setTextColor(Some(&paint::text_muted()));
    label
}

/// The characters AppKit expects as the key equivalent for the key `name` of a shortcut.
fn key_equivalent(name: &str) -> String {
    let function = name
        .strip_prefix('f')
        .and_then(|n| n.parse::<u32>().ok())
        .filter(|n| (1..=19).contains(n));
    match (name, function) {
        (_, Some(n)) => char::from_u32(objc2_app_kit::NSF1FunctionKey + n - 1).map_or_else(String::new, String::from),
        ("escape", _) => "\u{1b}".into(),
        ("space", _) => " ".into(),
        ("return" | "enter", _) => "\r".into(),
        ("backspace", _) => "\u{8}".into(),
        ("delete", _) => char::from_u32(objc2_app_kit::NSDeleteFunctionKey).map_or_else(String::new, String::from),
        ("home", _) => char::from_u32(objc2_app_kit::NSHomeFunctionKey).map_or_else(String::new, String::from),
        ("end", _) => char::from_u32(objc2_app_kit::NSEndFunctionKey).map_or_else(String::new, String::from),
        ("pageup", _) => char::from_u32(objc2_app_kit::NSPageUpFunctionKey).map_or_else(String::new, String::from),
        ("pagedown", _) => char::from_u32(objc2_app_kit::NSPageDownFunctionKey).map_or_else(String::new, String::from),
        ("tab", _) => "\t".into(),
        ("up", _) => char::from_u32(objc2_app_kit::NSUpArrowFunctionKey).map_or_else(String::new, String::from),
        ("down", _) => char::from_u32(objc2_app_kit::NSDownArrowFunctionKey).map_or_else(String::new, String::from),
        ("left", _) => char::from_u32(objc2_app_kit::NSLeftArrowFunctionKey).map_or_else(String::new, String::from),
        ("right", _) => char::from_u32(objc2_app_kit::NSRightArrowFunctionKey).map_or_else(String::new, String::from),
        _ => name.into(),
    }
}

/// A menu item with a key equivalent written like `alt+cmd+p`, as both apps' settings write shortcuts.
pub fn item(mtm: MainThreadMarker, title: &str, action: Option<Sel>, key: &str) -> Retained<NSMenuItem> {
    assert!(
        action.is_none_or(|action| arguments_of(action) <= 1),
        "{action:?} takes more than the sender"
    );
    // SAFETY: With at most one argument, checked above, the action takes nothing but the sender AppKit passes.
    let item =
        unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &ns(title), action, &ns("")) };
    set_shortcut(&item, key);
    item
}

/// Gives `item` the key equivalent written like `alt+cmd+p`, or takes its key equivalent away for an empty one or one
/// that names an unknown modifier.
pub fn set_shortcut(item: &NSMenuItem, key: &str) {
    let (mask, equivalent) = chord(key).unwrap_or((NSEventModifierFlags::empty(), String::new()));
    item.setKeyEquivalent(&ns(&equivalent));
    if !equivalent.is_empty() {
        item.setKeyEquivalentModifierMask(mask);
    }
}

/// The modifiers and the key equivalent of `shortcut`, in any case and with the modifiers' other names (`command`,
/// `option`, `⌘` and so on); the key may be `+`.
fn chord(shortcut: &str) -> Option<(NSEventModifierFlags, String)> {
    let lower = shortcut.trim().to_lowercase();
    let (modifiers, key) = match lower.strip_suffix("++") {
        Some(rest) => (rest, "+"),
        None if lower == "+" => ("", "+"),
        None => lower.rsplit_once('+').unwrap_or(("", &lower)),
    };
    if key.is_empty() {
        return None;
    }
    let mut mask = NSEventModifierFlags::empty();
    for modifier in modifiers.split('+').filter(|m| !m.is_empty()) {
        mask |= match modifier {
            "cmd" | "command" | "super" | "⌘" => NSEventModifierFlags::Command,
            "shift" | "⇧" => NSEventModifierFlags::Shift,
            "alt" | "opt" | "option" | "⌥" => NSEventModifierFlags::Option,
            "ctrl" | "control" | "⌃" => NSEventModifierFlags::Control,
            _ => return None,
        };
    }
    Some((mask, key_equivalent(key)))
}

/// A menu item whose tag tells its action which of several things it means.
pub fn tagged(mtm: MainThreadMarker, title: &str, action: Sel, key: &str, tag: isize) -> Retained<NSMenuItem> {
    let item = item(mtm, title, Some(action), key);
    item.setTag(tag);
    item
}

/// A menu item titled `title` that opens a menu of `items`, and that menu.
pub fn submenu(
    mtm: MainThreadMarker,
    title: &str,
    items: Vec<Retained<NSMenuItem>>,
) -> (Retained<NSMenuItem>, Retained<NSMenu>) {
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns(title));
    for item in &items {
        menu.addItem(item);
    }
    let parent = item(mtm, title, None, "");
    parent.setSubmenu(Some(&menu));
    (parent, menu)
}

pub fn separator(mtm: MainThreadMarker) -> Retained<NSMenuItem> {
    NSMenuItem::separatorItem(mtm)
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::{AnyThread, define_class, msg_send, sel};

    define_class!(
        // SAFETY: NSObject has no subclassing requirements and `HandsOn` does not implement Drop.
        #[unsafe(super(NSObject))]
        #[name = "IDETestHandsOn"]
        struct HandsOn;

        impl HandsOn {
            #[unsafe(method(respondsToSelector:))]
            fn responds_to_selector(&self, selector: Sel) -> bool {
                selector == sel!(ideHandedOn:)
            }
        }
    );

    #[test]
    fn a_target_that_hands_an_action_on_answers_it() {
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let target: Retained<HandsOn> = unsafe { msg_send![HandsOn::alloc(), init] };
        assert!(answers(&target, sel!(ideHandedOn:)));
        assert!(!answers(&target, sel!(ideUnknown:)));
        assert!(!answers(&NSObject::new(), sel!(ideHandedOn:)));
    }

    #[test]
    fn named_keys_become_the_characters_appkit_matches() {
        assert_eq!(key_equivalent("escape"), "\u{1b}");
        assert_eq!(key_equivalent("f12"), "\u{f70f}");
        assert_eq!(key_equivalent("left"), "\u{f702}");
        assert_eq!(key_equivalent("f"), "f");
        assert_eq!(key_equivalent("'"), "'");
        assert_eq!(key_equivalent("pageup"), "\u{f72c}");
    }

    #[test]
    fn a_shortcut_reads_in_any_spelling_of_its_modifiers() {
        let command_shift = NSEventModifierFlags::Command | NSEventModifierFlags::Shift;
        assert_eq!(chord("cmd+shift+t"), Some((command_shift, "t".into())));
        assert_eq!(chord("Command+⇧+T"), Some((command_shift, "t".into())));
        assert_eq!(chord("cmd++"), Some((NSEventModifierFlags::Command, "+".into())));
        assert_eq!(chord("+"), Some((NSEventModifierFlags::empty(), "+".into())));
        assert_eq!(chord("hyper+t"), None);
        assert_eq!(chord("cmd+"), None);
    }

    #[test]
    fn a_selector_has_one_argument_for_each_colon() {
        assert_eq!(arguments_of(objc2::sel!(a)), 0);
        assert_eq!(arguments_of(objc2::sel!(a:)), 1);
        assert_eq!(arguments_of(objc2::sel!(a:b:)), 2);
    }
}
