# ide-ui-preview

Documents as they read. A Markdown document's preview beside its editor is laid out off the main thread by `splat-preview`, set as native text by `splat-render`, with formulas and diagrams from its hidden WebKit page and pictures from files and, in a trusted workspace or on request, the web; it scrolls with the editor paragraph by paragraph. The app shows it in a tab of its own, which outlives its editor, or beside the text in the editor's tab, which it closes with (`Host::show_beside`); the crate knows an editor only by its serial. PDF files show through PDFKit, sound, films, fonts and office documents through Quick Look, and pictures (`Style::pictures`) through Quick Look or splat's sandboxed `Decoder.xpc`, so no byte of an untrusted picture decodes in the app (E22).

```mermaid
flowchart LR
    app["app: editors, file list, tabs"] -->|"open_beside, edited, tab_closing, open_document, open_drawing"| preview["ide-ui-preview"]
    preview -->|"Host: text_view, text, top_byte, byte_y"| app
    preview -->|"Host::show_beside, add_document"| app
    preview -->|"layout, render, formulas and diagrams"| render["splat-preview, splat-render (WebKit)"]
    preview -->|"picture bytes"| service[("Decoder.xpc: App Sandbox, no files, no network")]
    render -->|"picture and formula bytes"| service
```

The API is documented in [`src/lib.rs`](src/lib.rs) and [`src/host.rs`](src/host.rs).
