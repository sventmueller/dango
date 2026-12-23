# ide-ui-agent-kit

What the parts of the agent tab draw with (E99): the sizes and fonts of `style` at the text size the user chose, formatting of ages and amounts, attributed text, Markdown with its formulas and diagrams, which Splat's hidden renderer draws, pictures shown large over their tab, a watch for views coming into view, where a link goes, files and terminal blocks from outside the project, and stopping a turn only on purpose. The crate reaches its state through its `Host`, which the agent tabs install.

```mermaid
flowchart LR
    cards["cards, composer, timeline"] -->|"Markdown"| markdown["markdown: attributed text"]
    markdown -->|"formulas, diagrams"| figures["figures: Splat's hidden renderer"]
    figures -->|"drawn, cached by key"| markdown
    cards --> style["style, text_size, format, attrs"]
    cards -->|"link click"| links["links"]
    links -->|"outside the project"| outside["outside"]
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
