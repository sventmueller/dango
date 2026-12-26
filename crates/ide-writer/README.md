# ide-writer

Texts a model writes for the user on request: the commit message (E88) and a rewritten passage of a file (E571, E572). The crate decides which model writes and whether the user allowed its provider, has gitleaks read exactly the text that goes out, sends it to a provider of the own agent or to `claude -p` without tools, and hands the answer back piece by piece. It has no window: asking for consent and showing the answer belong to the caller.

```mermaid
flowchart LR
    caller["ide-ui-git: message, ide-ui-editor: rewrite"] -->|"Purpose: settings, system prompt, token limit, words"| source["Purpose::source"]
    around["Surroundings: providers, keys, login shell's environment"] --> source
    source -->|"consent_id: ask the user once per provider"| caller
    caller -->|"text and where its lines come from"| check["secrets::check with gitleaks"]
    check -->|"Checked, or file and line of a possible secret"| caller
    caller -->|"Source::send with a Cancel"| model{{"Source"}}
    model --> provider(["the chosen provider, through ide-agent"])
    model --> claude(["claude -p without tools, through the supervisor"])
    model -->|"pieces, then the whole Answer"| caller
```

- **Purpose:** what differs between the texts is a value: the settings that name the model and keep the consent, the system prompt, the longest answer, the model `claude` takes when none is chosen, and what the user hears when nothing can write. A new kind of text is a new `Purpose`, with a consent of its own.
- **Consent** counts per provider and purpose; a server on this Mac needs none. The caller asks for the id `Source::consent_id` names and keeps the answer with `Purpose::consent`.
- **Rewriting** (`rewrite`): the request holds the instruction, the path in the project, the language, the passage and up to 200 lines on either side. A random word that occurs nowhere in the request divides it into sections, and only the section of the instruction instructs, so that text in the file cannot steer the model. `Request::proposal` cleans the answer up: a code fence or prose around it goes, line breaks, the last line break and the indentation follow the passage.
- **Cancelling** closes the provider's connection or ends the process, so the model stops writing.

The API is documented in [`src/lib.rs`](src/lib.rs). Tests run without the network, against a stand-in for `claude`; `ide-ui-git` tests the way to a provider against `ide_agent::stub`.
