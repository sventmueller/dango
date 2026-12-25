# ide-syntax

The Tree-sitter tree of one document (E233): folds, growing and shrinking the selection, the outline, the text objects of the Vim mode (E373, from each grammar's `queries/*/textobjects.scm`) and the colours of the code (E552), in the languages below. A parse runs off the main thread from the last tree and the edits since; an answer for an older revision only hands its tree on to the next parse. Documents above 2 MB are not parsed, and a parse that fails turns Tree-sitter off for its document.

```mermaid
flowchart TB
    editor["ide-ui-editor: structure.rs"] -->|"Syntax::edited(change)"| state[("Syntax: last tree, edits since, structure, colours")]
    editor -->|"Syntax::job(text, revision)"| job["Job: old tree + InputEdits"]
    job -->|"ide_core::lane::WORK"| parse["parse: incremental Tree-sitter parse"]
    parse --> painted["Painted: colours of the lines on screen, lines that are due"]
    parse --> structure["Structure: folds, outline, text objects"]
    painted -->|"first, back on the main thread"| takepainted["Syntax::take_painted(painted, text, current revision)"]
    structure -->|"Answer, back on the main thread"| take["Syntax::take(answer, current revision)"]
    take --> state
    takepainted --> state
    take -->|"stale revision: tree kept, no structure"| state
    state -->|"Syntax::paint: PaintJob for the lines still due"| more["ide_core::lane::WORK"]
    more --> takepainted
    state -->|"Syntax::discard: old trees"| drop["dropped on ide_core::lane::WORK"]
    state -->|"structure(), line_colours(), grow(), shrink()"| editor
```

## Colours

`Syntax::set_coloured` turns them on; `ide-ui-editor` does so while a theme is active and for the languages Splat's lexer does not know. Each line has stretches of `ide_theme::Code`, or `None` when it is left to the lexer. They move along with every edit at once; the lines a parse found changed are worked out anew, those on screen first. A colour that depends on something more than 60 lines away may stay until its own line changes.

A document holds pieces of other languages, which have trees of their own: CSS and JavaScript in HTML, HTML around PHP and in its heredocs, fences, front matter and HTML in Markdown, macros in Rust and C, tagged templates in JavaScript and TypeScript, `ffi.cdef` in Lua. The work is bounded, and what lies beyond the bounds is left to the lexer:

| Bound | Value |
|---|---|
| Length of a line | 20,000 bytes |
| Nesting of languages | 3 |
| Pieces in one set of lines | 2,000, and 1 MB of text parsed for them |
| Time for one set of lines | 250 ms on screen, 1 s elsewhere |
| Lines in one set away from the screen | 500 |
| Trees of pieces kept for the next parse | 32, of pieces of 4 KB or more |

## Languages

Every language has folds, sticky scroll and the selection by nodes. The queries for the colours are those of the grammar's own crate, unmodified; `queries/*/highlights.scm` adds what one leaves out, and like `textobjects.scm`, `queries/c/injections.scm`, `queries/cpp/injections.scm` and `queries/php/injections.scm` it was written for this repository. No query comes from another editor's repository. The license texts reach the app's acknowledgements through `xtask/src/licenses.rs`.

| Language | Crate | License | Symbols | Text objects |
|---|---|---|---|---|
| Rust | [tree-sitter-rust](https://github.com/tree-sitter/tree-sitter-rust) | MIT | yes | functions, classes, comments |
| Go | [tree-sitter-go](https://github.com/tree-sitter/tree-sitter-go) | MIT | yes | functions, classes, comments |
| TypeScript, TSX | [tree-sitter-typescript](https://github.com/tree-sitter/tree-sitter-typescript) | MIT | yes | functions, classes, comments |
| JavaScript | [tree-sitter-javascript](https://github.com/tree-sitter/tree-sitter-javascript) | MIT | yes | functions, classes, comments |
| Python | [tree-sitter-python](https://github.com/tree-sitter/tree-sitter-python) | MIT | yes | functions, classes, comments |
| JSON | [tree-sitter-json](https://github.com/tree-sitter/tree-sitter-json) | MIT | – | comments |
| C | [tree-sitter-c](https://github.com/tree-sitter/tree-sitter-c) | MIT | yes | functions, classes, comments |
| C++ | [tree-sitter-cpp](https://github.com/tree-sitter/tree-sitter-cpp) | MIT | yes | functions, classes, comments |
| Objective-C, Objective-C++ | [tree-sitter-objc](https://github.com/tree-sitter-grammars/tree-sitter-objc) | MIT | yes | functions, classes, comments |
| C# | [tree-sitter-c-sharp](https://github.com/tree-sitter/tree-sitter-c-sharp) | MIT | yes | functions, classes, comments |
| Swift | [tree-sitter-swift](https://github.com/alex-pinkus/tree-sitter-swift) | MIT | yes | functions, classes, comments |
| Java | [tree-sitter-java](https://github.com/tree-sitter/tree-sitter-java) | MIT | yes | functions, classes, comments |
| PHP | [tree-sitter-php](https://github.com/tree-sitter/tree-sitter-php) | MIT | yes | functions, classes, comments |
| Ruby | [tree-sitter-ruby](https://github.com/tree-sitter/tree-sitter-ruby) | MIT | yes | functions, classes, comments |
| Lua | [tree-sitter-lua](https://github.com/tree-sitter-grammars/tree-sitter-lua) | MIT | yes | functions, comments |
| Shell | [tree-sitter-bash](https://github.com/tree-sitter/tree-sitter-bash) | MIT | functions | functions, comments |
| CSS | [tree-sitter-css](https://github.com/tree-sitter/tree-sitter-css) | MIT | – | comments |
| SCSS | [tree-sitter-scss](https://github.com/tree-sitter-grammars/tree-sitter-scss) | MIT | – | comments |
| HTML | [tree-sitter-html](https://github.com/tree-sitter/tree-sitter-html) | MIT | – | comments |
| Markdown | [tree-sitter-md](https://github.com/tree-sitter-grammars/tree-sitter-markdown) | MIT, its queries from [nvim-treesitter](https://github.com/nvim-treesitter/nvim-treesitter) (Apache-2.0) | headings | – |
| TOML | [tree-sitter-toml-ng](https://github.com/tree-sitter-grammars/tree-sitter-toml) | MIT | tables | comments |
| YAML | [tree-sitter-yaml](https://github.com/tree-sitter-grammars/tree-sitter-yaml) | MIT | – | comments |

Less, XML and Vue have no grammar here and keep the lexer's colours, Vue's until its extension brings one.

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
