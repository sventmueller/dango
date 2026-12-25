//! The kinds of code a theme may colour apart (E540): one vocabulary for the lexer, the syntax trees' captures and the
//! language servers' tokens, each kind with the dotted name theme files use.

/// What a piece of code is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Code {
    Attribute,
    Boolean,
    Comment,
    CommentDoc,
    Constant,
    ConstantBuiltin,
    Constructor,
    Embedded,
    Emphasis,
    EmphasisStrong,
    Enum,
    Function,
    FunctionBuiltin,
    FunctionMethod,
    FunctionMacro,
    Keyword,
    Label,
    LinkText,
    LinkUri,
    Namespace,
    Number,
    Operator,
    Preproc,
    Property,
    Punctuation,
    PunctuationBracket,
    PunctuationDelimiter,
    PunctuationListMarker,
    PunctuationSpecial,
    Quote,
    Selector,
    SelectorPseudo,
    String,
    StringEscape,
    StringRegex,
    StringSpecial,
    StringSpecialSymbol,
    Tag,
    TextLiteral,
    Title,
    Type,
    TypeBuiltin,
    Variable,
    VariableParameter,
    VariableSpecial,
    Variant,
}

impl Code {
    pub const ALL: [Code; 46] = [
        Code::Attribute,
        Code::Boolean,
        Code::Comment,
        Code::CommentDoc,
        Code::Constant,
        Code::ConstantBuiltin,
        Code::Constructor,
        Code::Embedded,
        Code::Emphasis,
        Code::EmphasisStrong,
        Code::Enum,
        Code::Function,
        Code::FunctionBuiltin,
        Code::FunctionMethod,
        Code::FunctionMacro,
        Code::Keyword,
        Code::Label,
        Code::LinkText,
        Code::LinkUri,
        Code::Namespace,
        Code::Number,
        Code::Operator,
        Code::Preproc,
        Code::Property,
        Code::Punctuation,
        Code::PunctuationBracket,
        Code::PunctuationDelimiter,
        Code::PunctuationListMarker,
        Code::PunctuationSpecial,
        Code::Quote,
        Code::Selector,
        Code::SelectorPseudo,
        Code::String,
        Code::StringEscape,
        Code::StringRegex,
        Code::StringSpecial,
        Code::StringSpecialSymbol,
        Code::Tag,
        Code::TextLiteral,
        Code::Title,
        Code::Type,
        Code::TypeBuiltin,
        Code::Variable,
        Code::VariableParameter,
        Code::VariableSpecial,
        Code::Variant,
    ];

    /// The name theme files and syntax tree queries use.
    pub fn name(self) -> &'static str {
        match self {
            Code::Attribute => "attribute",
            Code::Boolean => "boolean",
            Code::Comment => "comment",
            Code::CommentDoc => "comment.doc",
            Code::Constant => "constant",
            Code::ConstantBuiltin => "constant.builtin",
            Code::Constructor => "constructor",
            Code::Embedded => "embedded",
            Code::Emphasis => "emphasis",
            Code::EmphasisStrong => "emphasis.strong",
            Code::Enum => "enum",
            Code::Function => "function",
            Code::FunctionBuiltin => "function.builtin",
            Code::FunctionMethod => "function.method",
            Code::FunctionMacro => "function.macro",
            Code::Keyword => "keyword",
            Code::Label => "label",
            Code::LinkText => "link_text",
            Code::LinkUri => "link_uri",
            Code::Namespace => "namespace",
            Code::Number => "number",
            Code::Operator => "operator",
            Code::Preproc => "preproc",
            Code::Property => "property",
            Code::Punctuation => "punctuation",
            Code::PunctuationBracket => "punctuation.bracket",
            Code::PunctuationDelimiter => "punctuation.delimiter",
            Code::PunctuationListMarker => "punctuation.list_marker",
            Code::PunctuationSpecial => "punctuation.special",
            Code::Quote => "punctuation.quote",
            Code::Selector => "selector",
            Code::SelectorPseudo => "selector.pseudo",
            Code::String => "string",
            Code::StringEscape => "string.escape",
            Code::StringRegex => "string.regex",
            Code::StringSpecial => "string.special",
            Code::StringSpecialSymbol => "string.special.symbol",
            Code::Tag => "tag",
            Code::TextLiteral => "text.literal",
            Code::Title => "title",
            Code::Type => "type",
            Code::TypeBuiltin => "type.builtin",
            Code::Variable => "variable",
            Code::VariableParameter => "variable.parameter",
            Code::VariableSpecial => "variable.special",
            Code::Variant => "variant",
        }
    }

    /// The kind a syntax tree query means by the capture `name`: the one of that name, else of the name without its
    /// last part, and so on.
    pub fn of_capture(name: &str) -> Option<Code> {
        let mut name = name;
        loop {
            if let Some(found) = alias(name).or_else(|| Code::ALL.into_iter().find(|code| code.name() == name)) {
                return Some(found);
            }
            name = name.rsplit_once('.')?.0;
        }
    }
}

/// Other names for the same kinds, as the grammars' own queries use them.
fn alias(name: &str) -> Option<Code> {
    Some(match name {
        "comment.documentation" => Code::CommentDoc,
        "string.regexp" => Code::StringRegex,
        "string.special.url" | "markup.link.url" => Code::LinkUri,
        "string.special.key" | "variable.member" | "field" => Code::Property,
        "escape" | "character.special" => Code::StringEscape,
        "character" => Code::String,
        "float" => Code::Number,
        "constant.numeric" => Code::Number,
        "constant.builtin.boolean" => Code::Boolean,
        "method" | "function.call.method" => Code::FunctionMethod,
        "macro" => Code::FunctionMacro,
        "module" => Code::Namespace,
        "parameter" => Code::VariableParameter,
        "variable.builtin" => Code::VariableSpecial,
        "delimiter" => Code::PunctuationDelimiter,
        "conditional" | "repeat" | "include" | "exception" | "storageclass" => Code::Keyword,
        "keyword.directive" => Code::Preproc,
        "markup.heading" | "text.title" => Code::Title,
        "markup.italic" | "text.emphasis" => Code::Emphasis,
        "markup.bold" | "text.strong" => Code::EmphasisStrong,
        "markup.raw" => Code::TextLiteral,
        "markup.link" | "text.reference" => Code::LinkText,
        "text.uri" => Code::LinkUri,
        "markup.quote" => Code::Quote,
        "markup.list" => Code::PunctuationListMarker,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_is_found_by_its_name() {
        for code in Code::ALL {
            assert_eq!(Code::of_capture(code.name()), Some(code));
        }
    }

    #[test]
    fn a_finer_capture_is_the_kind_it_belongs_to() {
        assert_eq!(Code::of_capture("keyword.control.import"), Some(Code::Keyword));
        assert_eq!(Code::of_capture("function.method.call"), Some(Code::FunctionMethod));
        assert_eq!(Code::of_capture("variable.member"), Some(Code::Property));
        assert_eq!(Code::of_capture("spell"), None);
        assert_eq!(Code::of_capture("none"), None);
    }
}
