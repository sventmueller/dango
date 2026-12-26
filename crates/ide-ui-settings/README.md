# ide-ui-settings

The settings window (⌘,) with a tab per area in its toolbar: General, Terminal, CI, Agents with the ACP registry window, Claude's stored rules and the model for rewriting in the editor, Software Factory, the own agent with commit messages, language servers, with the feature `dictation` Dictation, and edit prediction. A tab writes the user's settings file itself; what it needs of the app beyond that it reaches through its `Host`, split by concern: `StateHost` (the crate's `State`), `GeneralHost` (settings the app declares, file trees and terminals that follow a switch), `SyncHost` (the settings sync), `AgentsHost` (the login shell's environment, the windows' agent choices, the open folders), `CiHost` (the CI panels' settings), `OrdersHost` (the Leitstand's defaults and models) and `DictationHost` (the dictation's stored choices) (E99).

The app keeps `State` in its context as `Rc<State>` and hands it to `show`, `show_agent`, `show_ci`, `agents_changed` and the other entry points (E143); the views hold it weakly and look it up through the host only where a function pointer calls back. What a tab shows and writes back, such as the note of the sync, the rows of the CI lists or the lines about Copilot, is decided in `model` without AppKit (E98).

```mermaid
flowchart LR
    app["app: menu, panels, editors"] -->|"show(state), show_ci, agents_changed"| window["settings window"]
    window -->|"Settings::load_user / set"| file["the user's settings"]
    window -->|"Host: sync, environment, CI keys, defaults, dictation"| host["the app"]
    window --> model["model: texts, rows, entries"]
```

The feature `selftest` adds `selftest`, what the self-test reads of the tabs and does with them.
