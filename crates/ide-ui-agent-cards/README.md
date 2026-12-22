# ide-ui-agent-cards

The cards of the agent tab's timeline (E99): one per entry of the thread, an answer, a thought, a tool call with its input and output, a subagent, a request, a plan with the user's comments, a notice; the read-only text in them and the row that holds a card. The timeline that lays them out, keeps and parks them stays with the tab.

```mermaid
flowchart LR
    timeline["timeline of the agent tab"] -->|"entry of the thread"| cards["cards: build or update"]
    cards -->|"text"| text["read-only text view"]
    cards --> row["row that holds the card"]
    row --> timeline
    plan["plan card"] -->|"user's comments"| timeline
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
