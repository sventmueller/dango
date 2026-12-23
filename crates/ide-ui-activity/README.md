# ide-ui-activity

The activity view of both apps (E204): a popover that lists what runs, by section, with Stop and a way to its tab for each entry. The app's toolbar opens it with what `Host::sections` gives for a workspace or for the whole app; an agent tab opens the same popover with its session's own lists (`show_list`), so there is one popover per app. While the same rows would show, only their texts change, so the keyboard focus and VoiceOver's place stay; rows built anew give the focus back to the row it was on. The model (`model`) knows no AppKit: lines, sections and their actions, the lines of the supervisor's processes and which row keeps the focus. The crate knows no agent and no terminal: `ide-ui-agent` builds the lines of the sessions, the app those of its terminals, debugger and orders. The app holds its `State` and installs its `Host` once. Two apps build it.

```mermaid
flowchart LR
    item["toolbar_item per window tab"] -->|"ideShowActivity:"| popover["Activity: one popover"]
    own["app's own toolbar item"] -->|"toggle(item)"| popover
    tab["agent tab: head buttons, /tasks"] -->|"show_list(owner, sections, anchor)"| popover
    popover -->|"fill: each second, changed, list_changed"| source{"what it shows"}
    source -->|"toolbar"| host["Host::sections(workspace)"]
    source -->|"a list"| list["the owner's closure"]
    host --> shape{"same rows?"}
    list --> shape
    shape -->|"yes"| texts["texts change in place"]
    shape -->|"no"| rows["rows built anew, focus kept by model::same_or_next"]
    rows -->|"button"| action["model::Action runs, then changed"]
    supervisor["ide_process::Supervisor events"] -->|"one hop per burst"| count["tooltips from Host::count, popover filled"]
```

The API is documented in [`src/lib.rs`](src/lib.rs).
