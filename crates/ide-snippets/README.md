# ide-snippets

Snippets as a source of completion that needs no language server, no network and no trust in the folder (E544). The crate knows no window and nobody's package store: it is given the folder of the user's own snippets and the folders or files of installed packages as plain paths.

```mermaid
flowchart LR
    own[("the user's folder: rust.jsonc, snippets.json, …")] --> library
    installed[("snippet folders and files of installed packages")] --> library
    ask["ide-ui-lsp: a completion, on a disk lane"] -->|"Library::find(Sources, Language)"| library["Library: reads a file again once its stamp changed"]
    library -->|"file: JSON with comments"| template["Template: name, prefixes, body, description"]
    template -->|"matching::matches(text before the cursor)"| list["the completion list"]
    list -->|"Template::expand(Context)"| syntax["syntax: text and tab stops"]
    server["ide-lsp: a server's completion item"] -->|"syntax::parse"| syntax
```

- **Files:** the JSON format editors share, with comments and trailing commas. A file is named after its language as packages name it (`shell script.json`, `tsx.json`, `cpp.json`; the table is in [`src/language.rs`](src/language.rs)); `snippets.json` and `*.code-snippets` hold snippets for every language unless a snippet's `scope` names some. An entry that is not a snippet is left out, the others of its file stay.
- **Precedence:** a snippet of the user's own hides the installed ones of the same name.
- **Variables:** those of VS Code; an unknown one is inserted as it is written, so `$this` in a PHP snippet stays. Transformations such as `${TM_FILENAME/(.*)/${1:/upcase}/}` are read past and insert the value unchanged.

The API is documented in [`src/lib.rs`](src/lib.rs).
