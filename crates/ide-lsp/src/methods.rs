//! The requests the crate sends, for error messages.

const METHODS: &[&str] = &[
    "textDocument/hover",
    "textDocument/completion",
    "completionItem/resolve",
    "textDocument/signatureHelp",
    "textDocument/definition",
    "textDocument/references",
    "textDocument/prepareRename",
    "textDocument/rename",
    "textDocument/formatting",
    "textDocument/rangeFormatting",
    "textDocument/codeAction",
    "codeAction/resolve",
    "workspace/executeCommand",
    "textDocument/semanticTokens/full",
    "textDocument/foldingRange",
    "textDocument/documentSymbol",
    "textDocument/diagnostic",
    "textDocument/inlayHint",
    "textDocument/implementation",
    "textDocument/typeDefinition",
    "textDocument/declaration",
    "workspace/symbol",
    "workspaceSymbol/resolve",
    "textDocument/prepareCallHierarchy",
    "callHierarchy/incomingCalls",
    "callHierarchy/outgoingCalls",
    "textDocument/prepareTypeHierarchy",
    "typeHierarchy/supertypes",
    "typeHierarchy/subtypes",
    "textDocument/documentHighlight",
    "textDocument/codeLens",
    "codeLens/resolve",
    "workspace/willRenameFiles",
];

/// The method names the crate asks for; an error names one without allocating.
pub(crate) fn static_name(method: &str) -> &'static str {
    METHODS
        .iter()
        .find(|m| **m == method)
        .copied()
        .unwrap_or("this request")
}
