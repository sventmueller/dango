//! The roles a view paints with, each with the name a theme file gives it and the roles that stand in where it is
//! missing.

/// What a colour is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum Role {
    /// The window behind everything.
    Window,
    /// Behind code, chat and pages.
    Editor,
    /// Behind the sidebar and its panels.
    Sidebar,
    /// The strip with the window's buttons and tools.
    TitleBar,
    /// Behind the tabs.
    TabBar,
    /// The tab on view.
    TabActive,
    /// The other tabs.
    TabInactive,
    /// The bar below the documents.
    StatusBar,
    /// Cards, fields and other surfaces that stand out from the ground.
    Raised,
    /// The app's own popovers and floating panels.
    Popover,
    /// A faint fill behind inline code, badges and boxes.
    Fill,
    /// Under the pointer.
    Hover,
    /// The selected row of a list that has the keyboard.
    Selected,
    /// The selected row of a list without the keyboard.
    SelectedInactive,
    /// Lines between surfaces and around them.
    Border,
    /// Lines inside a surface.
    BorderFaint,
    /// Around what has the keyboard.
    BorderFocused,
    /// Running text.
    Text,
    /// Text of second rank.
    TextMuted,
    /// Text of third rank and placeholders.
    TextFaint,
    /// What an empty field says.
    Placeholder,
    /// Text of what cannot be used.
    TextDisabled,
    /// Text on a selected row.
    TextOnSelected,
    /// What is active or wants a click.
    Accent,
    /// Links.
    Link,
    /// Symbols.
    Icon,
    /// Symbols of second rank.
    IconMuted,
    /// Errors.
    Red,
    /// Warnings.
    Orange,
    /// Hints that want care, by hue.
    Yellow,
    /// Success.
    Green,
    /// Information.
    Blue,
    /// A further hue that tells things apart.
    Purple,
    /// A further hue that tells things apart.
    Teal,
    /// A further hue that tells things apart.
    Pink,
    /// A further hue that tells things apart.
    Brown,
    /// A further hue that tells things apart.
    Indigo,
    /// What matters least, by hue.
    Gray,
    /// Lines and files added.
    Added,
    /// Lines and files changed.
    Modified,
    /// Lines and files deleted.
    Deleted,
    /// Files renamed.
    Renamed,
    /// Files in conflict.
    Conflict,
    /// Files kept out of version control.
    Ignored,
    /// Code without a colour of its own.
    EditorText,
    /// The line with the caret.
    ActiveLine,
    /// Line numbers.
    LineNumber,
    /// The number of the line with the caret.
    LineNumberActive,
    /// Lines that show the indentation.
    IndentGuide,
    /// The indentation line around the caret.
    IndentGuideActive,
    /// The line at the wrap column.
    WrapGuide,
    /// Shown whitespace.
    Invisible,
    /// Behind a search hit.
    SearchMatch,
    /// Behind another use of the name at the caret.
    Occurrence,
    /// The scroll bar's thumb.
    ScrollThumb,
    /// The caret.
    Cursor,
    /// Behind selected text.
    TextSelection,
    /// Behind the terminal.
    TerminalGround,
    /// The terminal's text without a colour of its own.
    TerminalText,
}

impl Role {
    /// Every role, in the order of its number.
    pub const ALL: [Role; 59] = [
        Role::Window,
        Role::Editor,
        Role::Sidebar,
        Role::TitleBar,
        Role::TabBar,
        Role::TabActive,
        Role::TabInactive,
        Role::StatusBar,
        Role::Raised,
        Role::Popover,
        Role::Fill,
        Role::Hover,
        Role::Selected,
        Role::SelectedInactive,
        Role::Border,
        Role::BorderFaint,
        Role::BorderFocused,
        Role::Text,
        Role::TextMuted,
        Role::TextFaint,
        Role::Placeholder,
        Role::TextDisabled,
        Role::TextOnSelected,
        Role::Accent,
        Role::Link,
        Role::Icon,
        Role::IconMuted,
        Role::Red,
        Role::Orange,
        Role::Yellow,
        Role::Green,
        Role::Blue,
        Role::Purple,
        Role::Teal,
        Role::Pink,
        Role::Brown,
        Role::Indigo,
        Role::Gray,
        Role::Added,
        Role::Modified,
        Role::Deleted,
        Role::Renamed,
        Role::Conflict,
        Role::Ignored,
        Role::EditorText,
        Role::ActiveLine,
        Role::LineNumber,
        Role::LineNumberActive,
        Role::IndentGuide,
        Role::IndentGuideActive,
        Role::WrapGuide,
        Role::Invisible,
        Role::SearchMatch,
        Role::Occurrence,
        Role::ScrollThumb,
        Role::Cursor,
        Role::TextSelection,
        Role::TerminalGround,
        Role::TerminalText,
    ];

    /// The name a theme file gives the role; none for one that a theme derives from another part.
    pub(crate) fn key(self) -> Option<&'static str> {
        Some(match self {
            Role::Window => "background",
            Role::Editor => "editor.background",
            Role::Sidebar => "panel.background",
            Role::TitleBar => "title_bar.background",
            Role::TabBar => "tab_bar.background",
            Role::TabActive => "tab.active_background",
            Role::TabInactive => "tab.inactive_background",
            Role::StatusBar => "status_bar.background",
            Role::Raised => "surface.background",
            Role::Popover => "elevated_surface.background",
            Role::Fill => "element.background",
            Role::Hover => "ghost_element.hover",
            Role::Selected => "ghost_element.selected",
            Role::SelectedInactive => "element.selected",
            Role::Border => "border",
            Role::BorderFaint => "border.variant",
            Role::BorderFocused => "border.focused",
            Role::Text => "text",
            Role::TextMuted => "text.muted",
            Role::TextFaint | Role::Placeholder => "text.placeholder",
            Role::TextDisabled => "text.disabled",
            Role::Accent => "text.accent",
            Role::Link => "link_text.hover",
            Role::Icon => "icon",
            Role::IconMuted => "icon.muted",
            Role::Red => "error",
            Role::Orange => "warning",
            Role::Green => "success",
            Role::Blue => "info",
            Role::Gray => "hint",
            Role::Added => "created",
            Role::Modified => "modified",
            Role::Deleted => "deleted",
            Role::Renamed => "renamed",
            Role::Conflict => "conflict",
            Role::Ignored => "ignored",
            Role::EditorText => "editor.foreground",
            Role::ActiveLine => "editor.active_line.background",
            Role::LineNumber => "editor.line_number",
            Role::LineNumberActive => "editor.active_line_number",
            Role::IndentGuide => "editor.indent_guide",
            Role::IndentGuideActive => "editor.indent_guide_active",
            Role::WrapGuide => "editor.wrap_guide",
            Role::Invisible => "editor.invisible",
            Role::SearchMatch => "search.match_background",
            Role::Occurrence => "editor.document_highlight.read_background",
            Role::ScrollThumb => "scrollbar.thumb.background",
            Role::TerminalGround => "terminal.background",
            Role::TerminalText => "terminal.foreground",
            Role::TextOnSelected
            | Role::Yellow
            | Role::Purple
            | Role::Teal
            | Role::Pink
            | Role::Indigo
            | Role::Brown
            | Role::Cursor
            | Role::TextSelection => return None,
        })
    }

    /// The roles that stand in for a missing one, best first.
    pub(crate) fn stand_ins(self) -> &'static [Role] {
        match self {
            Role::Editor => &[Role::Window],
            Role::Sidebar => &[Role::Raised, Role::Window],
            Role::TitleBar => &[Role::Window],
            Role::TabBar => &[Role::Window],
            Role::TabActive => &[Role::Editor],
            Role::TabInactive => &[Role::TabBar],
            Role::StatusBar => &[Role::Window],
            Role::Raised => &[Role::Window],
            Role::Popover => &[Role::Raised],
            Role::Fill => &[Role::Raised],
            Role::Hover => &[Role::Fill],
            Role::Selected => &[Role::TextSelection],
            Role::SelectedInactive => &[Role::Selected],
            Role::Border => &[Role::BorderFaint],
            Role::BorderFaint => &[Role::Fill],
            Role::BorderFocused => &[Role::Accent],
            Role::Text => &[Role::EditorText],
            Role::TextMuted => &[Role::Text],
            Role::TextFaint => &[Role::TextMuted],
            Role::Placeholder => &[Role::TextFaint],
            Role::TextDisabled => &[Role::TextFaint],
            Role::TextOnSelected => &[Role::Text],
            Role::Accent => &[Role::Blue],
            Role::Link => &[Role::Accent],
            Role::Icon => &[Role::Text],
            Role::IconMuted => &[Role::TextMuted],
            Role::Orange => &[Role::Yellow],
            Role::Green => &[Role::Added],
            Role::Pink => &[Role::Purple],
            Role::Brown => &[Role::Orange],
            Role::Indigo => &[Role::Blue],
            Role::Gray => &[Role::TextFaint],
            Role::Modified => &[Role::Yellow],
            Role::Deleted => &[Role::Red],
            Role::Renamed => &[Role::Blue],
            Role::Conflict => &[Role::Orange],
            Role::Ignored => &[Role::TextFaint],
            Role::ActiveLine => &[Role::Fill],
            Role::LineNumber => &[Role::TextFaint],
            Role::LineNumberActive => &[Role::Text],
            Role::IndentGuide => &[Role::WrapGuide],
            Role::IndentGuideActive => &[Role::TextFaint],
            Role::WrapGuide => &[Role::BorderFaint],
            Role::Invisible => &[Role::TextFaint],
            Role::SearchMatch => &[Role::TextSelection],
            Role::Occurrence => &[Role::Fill],
            Role::ScrollThumb => &[Role::Border],
            Role::Cursor => &[Role::Accent],
            Role::TerminalGround => &[Role::Editor],
            Role::TerminalText => &[Role::EditorText],
            Role::Window
            | Role::Red
            | Role::Yellow
            | Role::Blue
            | Role::Purple
            | Role::Teal
            | Role::Added
            | Role::EditorText
            | Role::TextSelection => &[],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_role_stands_at_its_number() {
        for (at, role) in Role::ALL.into_iter().enumerate() {
            assert_eq!(role as usize, at, "{role:?}");
        }
    }

    #[test]
    fn stand_ins_never_lead_in_a_circle() {
        fn walk(role: Role, path: &mut Vec<Role>) {
            assert!(!path.contains(&role), "{path:?} leads back to {role:?}");
            path.push(role);
            for next in role.stand_ins() {
                walk(*next, path);
            }
            path.pop();
        }
        for role in Role::ALL {
            walk(role, &mut Vec::new());
        }
    }
}
