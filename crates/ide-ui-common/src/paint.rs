//! The colours every view paints with, by what they are for (E538): the system's own as long as no theme is chosen, else
//! the theme's. A colour made here follows a change of theme or appearance as soon as its view draws again, so a view may
//! keep it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr::NonNull;

use block2::RcBlock;
use ide_core::main_thread::guarded;
pub use ide_theme::{Code, Role};
use objc2::rc::Retained;
use objc2_app_kit::{NSAppearance, NSColor};
use splat_markdown::highlight::Token;
use splat_markdown::palette;

use crate::colour::{Appearance, Rgb, appearance_of};
use crate::theme;

thread_local! {
    static COLOURS: RefCell<HashMap<Role, Retained<NSColor>>> = RefCell::new(HashMap::new());
    static CODE: RefCell<HashMap<Code, Retained<NSColor>>> = RefCell::new(HashMap::new());
}

/// The colour of `role`.
pub fn color(role: Role) -> Retained<NSColor> {
    COLOURS.with(|cache| {
        cache
            .borrow_mut()
            .entry(role)
            .or_insert_with(|| resolved_anew(native(role), move |strong| theme::color(role, strong)))
            .clone()
    })
}

/// A colour AppKit asks for each time it draws; it caches nothing between two calls, so the theme may change below it.
/// It is `system` as long as `themed`, asked with whether contrast is increased, has none.
fn resolved_anew(
    system: Retained<NSColor>,
    themed: impl Fn(bool) -> Option<ide_theme::Rgba> + 'static,
) -> Retained<NSColor> {
    let block = RcBlock::new(move |appearance: NonNull<NSAppearance>| -> NonNull<NSColor> {
        guarded(NonNull::from(&*system), || {
            // SAFETY: AppKit keeps the appearance alive while it asks for its colour.
            let appearance = appearance_of(unsafe { appearance.as_ref() });
            let strong = matches!(appearance, Appearance::LightHighContrast | Appearance::DarkHighContrast);
            let Some(chosen) = themed(strong) else {
                return NonNull::from(&*system);
            };
            let pointer = Retained::autorelease_return(ns_color(chosen));
            // SAFETY: `autorelease_return` hands back the pointer of a live object, which is never null.
            unsafe { NonNull::new_unchecked(pointer) }
        })
    });
    // SAFETY: The provider returns an autoreleased colour or the system's, which the block keeps alive.
    unsafe { NSColor::colorWithName_dynamicProvider(None, &block) }
}

/// `colour` as AppKit's.
pub fn ns_color(colour: ide_theme::Rgba) -> Retained<NSColor> {
    let part = |v: u8| f64::from(v) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(part(colour.r), part(colour.g), part(colour.b), part(colour.a))
}

/// The system's colour for `role`, which a view shows without a theme.
fn native(role: Role) -> Retained<NSColor> {
    match role {
        Role::Window | Role::Popover => NSColor::windowBackgroundColor(),
        Role::Editor | Role::TerminalGround => NSColor::textBackgroundColor(),
        Role::Sidebar | Role::TitleBar | Role::TabBar | Role::TabInactive | Role::StatusBar => NSColor::clearColor(),
        Role::TabActive | Role::Raised => NSColor::controlBackgroundColor(),
        Role::Fill | Role::Hover | Role::ActiveLine => NSColor::quaternarySystemFillColor(),
        Role::Selected => NSColor::selectedContentBackgroundColor(),
        Role::SelectedInactive => NSColor::unemphasizedSelectedContentBackgroundColor(),
        Role::Border | Role::BorderFaint | Role::IndentGuide | Role::WrapGuide => NSColor::separatorColor(),
        Role::BorderFocused => NSColor::keyboardFocusIndicatorColor(),
        Role::Text | Role::Icon | Role::LineNumberActive => NSColor::labelColor(),
        Role::TextMuted | Role::IconMuted => NSColor::secondaryLabelColor(),
        Role::TextFaint
        | Role::Ignored
        | Role::LineNumber
        | Role::IndentGuideActive
        | Role::Invisible
        | Role::ScrollThumb => NSColor::tertiaryLabelColor(),
        Role::Placeholder => NSColor::placeholderTextColor(),
        Role::TextDisabled | Role::Occurrence => NSColor::quaternaryLabelColor(),
        Role::TextOnSelected => NSColor::alternateSelectedControlTextColor(),
        Role::Accent | Role::Cursor => NSColor::controlAccentColor(),
        Role::Link => NSColor::linkColor(),
        Role::Red | Role::Deleted => NSColor::systemRedColor(),
        Role::Orange => NSColor::systemOrangeColor(),
        Role::Yellow => NSColor::systemYellowColor(),
        Role::Green | Role::Added => NSColor::systemGreenColor(),
        Role::Blue | Role::Modified | Role::Renamed => NSColor::systemBlueColor(),
        Role::Purple | Role::Conflict => NSColor::systemPurpleColor(),
        Role::Teal => NSColor::systemTealColor(),
        Role::Pink => NSColor::systemPinkColor(),
        Role::Brown => NSColor::systemBrownColor(),
        Role::Indigo => NSColor::systemIndigoColor(),
        Role::Gray => NSColor::systemGrayColor(),
        Role::EditorText | Role::TerminalText => NSColor::textColor(),
        Role::SearchMatch => NSColor::findHighlightColor(),
        Role::TextSelection => NSColor::selectedTextBackgroundColor(),
    }
}

/// The window behind everything.
pub fn window() -> Retained<NSColor> {
    color(Role::Window)
}

/// Behind code, chat and pages.
pub fn editor() -> Retained<NSColor> {
    color(Role::Editor)
}

/// Behind the sidebar and its panels.
pub fn sidebar() -> Retained<NSColor> {
    color(Role::Sidebar)
}

/// The strip with the window's buttons and tools.
pub fn title_bar() -> Retained<NSColor> {
    color(Role::TitleBar)
}

/// Behind the tabs.
pub fn tab_bar() -> Retained<NSColor> {
    color(Role::TabBar)
}

/// The tab on view.
pub fn tab_active() -> Retained<NSColor> {
    color(Role::TabActive)
}

/// The other tabs.
pub fn tab_inactive() -> Retained<NSColor> {
    color(Role::TabInactive)
}

/// The bar below the documents.
pub fn status_bar() -> Retained<NSColor> {
    color(Role::StatusBar)
}

/// Cards, fields and other surfaces that stand out from the ground.
pub fn raised() -> Retained<NSColor> {
    color(Role::Raised)
}

/// The app's own popovers and floating panels.
pub fn popover() -> Retained<NSColor> {
    color(Role::Popover)
}

/// A faint fill behind inline code, badges and boxes.
pub fn fill() -> Retained<NSColor> {
    color(Role::Fill)
}

/// Under the pointer.
pub fn hover() -> Retained<NSColor> {
    color(Role::Hover)
}

/// The selected row of a list that has the keyboard.
pub fn selected() -> Retained<NSColor> {
    color(Role::Selected)
}

/// The selected row of a list without the keyboard.
pub fn selected_inactive() -> Retained<NSColor> {
    color(Role::SelectedInactive)
}

/// Lines between surfaces and around them.
pub fn border() -> Retained<NSColor> {
    color(Role::Border)
}

/// Lines inside a surface.
pub fn border_faint() -> Retained<NSColor> {
    color(Role::BorderFaint)
}

/// Around what has the keyboard.
pub fn border_focused() -> Retained<NSColor> {
    color(Role::BorderFocused)
}

/// Running text.
pub fn text() -> Retained<NSColor> {
    color(Role::Text)
}

/// Text of second rank.
pub fn text_muted() -> Retained<NSColor> {
    color(Role::TextMuted)
}

/// Text of third rank and placeholders.
pub fn text_faint() -> Retained<NSColor> {
    color(Role::TextFaint)
}

/// What an empty field says.
pub fn placeholder() -> Retained<NSColor> {
    color(Role::Placeholder)
}

/// Text of what cannot be used.
pub fn text_disabled() -> Retained<NSColor> {
    color(Role::TextDisabled)
}

/// Text on a selected row.
pub fn text_on_selected() -> Retained<NSColor> {
    color(Role::TextOnSelected)
}

/// What is active or wants a click.
pub fn accent() -> Retained<NSColor> {
    color(Role::Accent)
}

/// The accent as a ground for white text, such as AppKit writes on a button with a bezel colour.
pub fn accent_ground() -> Retained<NSColor> {
    resolved_anew(native(Role::Accent), theme::accent_ground)
}

/// A faint ground behind a number, a name or a bar, which text stays readable on.
pub fn faint_ground() -> Retained<NSColor> {
    text().colorWithAlphaComponent(0.1)
}

/// Links.
pub fn link() -> Retained<NSColor> {
    color(Role::Link)
}

/// Symbols.
pub fn icon() -> Retained<NSColor> {
    color(Role::Icon)
}

/// Symbols of second rank.
pub fn icon_muted() -> Retained<NSColor> {
    color(Role::IconMuted)
}

/// Errors.
pub fn red() -> Retained<NSColor> {
    color(Role::Red)
}

/// Warnings.
pub fn orange() -> Retained<NSColor> {
    color(Role::Orange)
}

/// Hints that want care, by hue.
pub fn yellow() -> Retained<NSColor> {
    color(Role::Yellow)
}

/// Success.
pub fn green() -> Retained<NSColor> {
    color(Role::Green)
}

/// Information.
pub fn blue() -> Retained<NSColor> {
    color(Role::Blue)
}

/// A further hue that tells things apart.
pub fn purple() -> Retained<NSColor> {
    color(Role::Purple)
}

/// A further hue that tells things apart.
pub fn teal() -> Retained<NSColor> {
    color(Role::Teal)
}

/// A further hue that tells things apart.
pub fn pink() -> Retained<NSColor> {
    color(Role::Pink)
}

/// A further hue that tells things apart.
pub fn brown() -> Retained<NSColor> {
    color(Role::Brown)
}

/// A further hue that tells things apart.
pub fn indigo() -> Retained<NSColor> {
    color(Role::Indigo)
}

/// What matters least, by hue.
pub fn gray() -> Retained<NSColor> {
    color(Role::Gray)
}

/// Lines and files added.
pub fn added() -> Retained<NSColor> {
    color(Role::Added)
}

/// Lines and files changed.
pub fn modified() -> Retained<NSColor> {
    color(Role::Modified)
}

/// Lines and files deleted.
pub fn deleted() -> Retained<NSColor> {
    color(Role::Deleted)
}

/// Files renamed.
pub fn renamed() -> Retained<NSColor> {
    color(Role::Renamed)
}

/// Files in conflict.
pub fn conflict() -> Retained<NSColor> {
    color(Role::Conflict)
}

/// Files kept out of version control.
pub fn ignored() -> Retained<NSColor> {
    color(Role::Ignored)
}

/// Code without a colour of its own.
pub fn editor_text() -> Retained<NSColor> {
    color(Role::EditorText)
}

/// The line with the caret.
pub fn active_line() -> Retained<NSColor> {
    color(Role::ActiveLine)
}

/// Line numbers.
pub fn line_number() -> Retained<NSColor> {
    color(Role::LineNumber)
}

/// The number of the line with the caret.
pub fn line_number_active() -> Retained<NSColor> {
    color(Role::LineNumberActive)
}

/// Lines that show the indentation.
pub fn indent_guide() -> Retained<NSColor> {
    color(Role::IndentGuide)
}

/// The indentation line around the caret.
pub fn indent_guide_active() -> Retained<NSColor> {
    color(Role::IndentGuideActive)
}

/// The line at the wrap column.
pub fn wrap_guide() -> Retained<NSColor> {
    color(Role::WrapGuide)
}

/// Shown whitespace.
pub fn invisible() -> Retained<NSColor> {
    color(Role::Invisible)
}

/// Behind a search hit.
pub fn search_match() -> Retained<NSColor> {
    color(Role::SearchMatch)
}

/// Behind another use of the name at the caret.
pub fn occurrence() -> Retained<NSColor> {
    color(Role::Occurrence)
}

/// The scroll bar's thumb.
pub fn scroll_thumb() -> Retained<NSColor> {
    color(Role::ScrollThumb)
}

/// The caret.
pub fn cursor() -> Retained<NSColor> {
    color(Role::Cursor)
}

/// Behind selected text.
pub fn text_selection() -> Retained<NSColor> {
    color(Role::TextSelection)
}

/// Behind the terminal.
pub fn terminal_ground() -> Retained<NSColor> {
    color(Role::TerminalGround)
}

/// The terminal's text without a colour of its own.
pub fn terminal_text() -> Retained<NSColor> {
    color(Role::TerminalText)
}

/// The colour of a kind of code; none for one that looks like the text around it.
pub fn code(kind: Code) -> Option<Retained<NSColor>> {
    let native = native_token(kind);
    let named = theme::current().is_some_and(|look| look.code(kind.name(), false).is_some_and(|s| s.color.is_some()));
    (named || native.is_some()).then(|| {
        CODE.with(|cache| {
            cache
                .borrow_mut()
                .entry(kind)
                .or_insert_with(|| code_resolved_anew(kind, native))
                .clone()
        })
    })
}

/// Whether the theme shows a kind of code bold, and whether italic.
pub fn emphasis(kind: Code) -> (bool, bool) {
    theme::current()
        .and_then(|look| look.theme().code(kind.name()))
        .map_or((false, false), |style| (style.bold, style.italic))
}

fn code_resolved_anew(kind: Code, native: Option<Token>) -> Retained<NSColor> {
    crate::colour::dynamic(move |appearance| {
        let strong = matches!(appearance, Appearance::LightHighContrast | Appearance::DarkHighContrast);
        match theme::current() {
            Some(look) => {
                let own = look.code(kind.name(), strong).and_then(|style| style.color);
                let shown = own
                    .or_else(|| theme::color(Role::EditorText, strong))
                    .unwrap_or(ide_theme::Rgba::BLACK);
                Rgb(shown.r, shown.g, shown.b)
            }
            None => palette::color(native.unwrap_or(Token::Code), appearance),
        }
    })
}

/// The colour code has without a theme, as a token of Splat's palette.
fn native_token(kind: Code) -> Option<Token> {
    Some(match kind {
        Code::Attribute | Code::FunctionMacro | Code::Preproc | Code::Selector | Code::SelectorPseudo => Token::Html,
        Code::Boolean | Code::ConstantBuiltin | Code::Number => Token::Number,
        Code::Comment | Code::CommentDoc => Token::Comment,
        Code::Constant | Code::LinkText | Code::Variant => Token::LinkText,
        Code::Constructor | Code::Enum | Code::LinkUri | Code::Namespace | Code::Type | Code::TypeBuiltin => Token::Url,
        Code::Embedded
        | Code::Emphasis
        | Code::EmphasisStrong
        | Code::Label
        | Code::Operator
        | Code::Property
        | Code::Punctuation
        | Code::PunctuationBracket
        | Code::PunctuationDelimiter
        | Code::Variable
        | Code::VariableParameter
        | Code::VariableSpecial => return None,
        Code::Function | Code::FunctionBuiltin | Code::FunctionMethod => Token::Math,
        Code::Keyword | Code::Tag => Token::Keyword,
        Code::PunctuationListMarker => Token::ListMarker,
        Code::PunctuationSpecial => Token::Punctuation,
        Code::Quote => Token::Quote,
        Code::String | Code::StringEscape | Code::StringRegex | Code::StringSpecial | Code::StringSpecialSymbol => {
            Token::String
        }
        Code::TextLiteral => Token::Code,
        Code::Title => Token::Heading,
    })
}

/// The kind of code a token of Splat's lexer and Markdown highlighter is.
pub fn kind_of(token: Token) -> Code {
    match token {
        Token::Heading => Code::Title,
        Token::Punctuation => Code::PunctuationSpecial,
        Token::Code => Code::TextLiteral,
        Token::LinkText => Code::LinkText,
        Token::Url => Code::LinkUri,
        Token::ListMarker => Code::PunctuationListMarker,
        Token::Quote => Code::Quote,
        Token::Html => Code::Tag,
        Token::Math => Code::StringSpecial,
        Token::Keyword => Code::Keyword,
        Token::String => Code::String,
        Token::Comment => Code::Comment,
        Token::Number => Code::Number,
    }
}

#[cfg(test)]
mod tests {
    use objc2_app_kit::{NSAppearanceNameAqua, NSColorSpace};

    use super::*;
    use crate::constant;

    fn parts(colour: &NSColor) -> [f64; 4] {
        let shown = colour
            .colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())
            .expect("an sRGB colour");
        [
            shown.redComponent(),
            shown.greenComponent(),
            shown.blueComponent(),
            shown.alphaComponent(),
        ]
    }

    #[test]
    fn without_a_theme_every_role_is_the_systems_colour() {
        theme::set(None);
        for role in Role::ALL {
            assert_eq!(parts(&color(role)), parts(&native(role)), "{role:?}");
        }
    }

    #[test]
    fn code_the_theme_names_gets_a_colour_only_with_it() {
        theme::set(None);
        assert!(code(Code::Operator).is_none() && code(Code::Keyword).is_some());
        let json = r##"{"themes": [{"name": "Dusk", "appearance": "dark",
            "style": {"syntax": {"operator": {"color": "#ff8800"}}}}]}"##;
        let dusk = ide_theme::themes(json).expect("a theme").remove(0);
        theme::set(Some(theme::Look::new(dusk, false)));
        assert!(parts(&code(Code::Operator).expect("named"))[0] > 0.9);
        theme::set(None);
        assert!(code(Code::Operator).is_none());
    }

    #[test]
    fn a_colour_kept_by_a_view_follows_the_theme() {
        theme::set(None);
        let kept = [text(), text().colorWithAlphaComponent(0.5)];
        let mut dusk = ide_theme::Theme::new("Dusk", false);
        dusk.set(Role::Text, ide_theme::Rgba::hex(0x112233));
        theme::set(Some(theme::Look::new(dusk, false)));
        let aqua = NSAppearance::appearanceNamed(constant!(NSAppearanceNameAqua)).expect("light");
        let red = std::rc::Rc::new(std::cell::Cell::new(0.0));
        let seen = red.clone();
        let first = kept[0].clone();
        aqua.performAsCurrentDrawingAppearance(&RcBlock::new(move || {
            crate::util::guarded((), || seen.set(parts(&first)[0]))
        }));
        assert!((red.get() - f64::from(0x11) / 255.0).abs() < 0.01, "{}", red.get());
        assert!((parts(&kept[1])[3] - 0.5).abs() < 0.01);
        theme::set(None);
        assert_eq!(parts(&kept[0]), parts(&native(Role::Text)));
    }
}
