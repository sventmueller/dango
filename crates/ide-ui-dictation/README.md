# ide-ui-dictation

Dictation into the app's text fields, the agent composer and the editor, through lowspeak (E13, E99): the microphone button and line beside a field, the menu item or action, fn as in Lowspeak, the app's own API keys and the questions about them. One recording runs at a time, bound to the field that had the focus when it started; its text goes in at that field's cursor as one undo step. The app keeps the `State` of the dictations and hands it to every call, registers each field as a `DictationField` and answers the rest through `Host`: the choices, fn and the permission from its own settings, the shortcut, and where the keys are kept (`Secrets`, which the crate asks off the main thread or with a limit, since the keychain may ask the user first). The crate reads no settings itself and knows no editor and no agent tab; `choices::Stored` is the form the choices have under lowspeak's stored names. Two apps build it (E204). Without the feature `engine` only that trait and the shortcut's spelling remain, so builds without dictation never compile whisper.cpp. See [docs/dictation.md](../../docs/dictation.md).

```mermaid
flowchart LR
    app["app: editor, composer"] -->|"register(DictationField, text, Mic, line)"| hub["Hub: places by Target"]
    press["mic button, menu item, fn"] -->|"press, toggle_focused, begin_with_fn"| begin{"microphone allowed, key there?"}
    begin -->|"no: ask"| ask["microphone question, ask: take Lowspeak's key over or enter one"]
    begin -->|"key: Host::secrets"| secrets[("the app's keychain items")]
    begin -->|"yes"| desk["Desk: phases per field"]
    desk -->|"Act::Start, Stop"| engine["engine: lowspeak Dictation"]
    engine -->|"Event, via main_soon"| desk
    desk -->|"Act::Insert"| insert{"field still open?"}
    insert -->|"yes"| field["insertText as one undo step"]
    insert -->|"no"| clipboard["clipboard + DictationField::notice"]
    desk -->|"Act::Show, Failed, NoSpeech"| controls["Mic and line: listening, transcribing, note"]
```

The API is documented in [`src/lib.rs`](src/lib.rs).
