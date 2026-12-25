# ide-extension-service

The program that runs the code of extensions (E548): their WebAssembly components with the interfaces 0.1 to 0.7 (E549) and their grammars. It is the only program with Wasmtime and lies in the bundle as `Contents/XPCServices/Extensions.xpc`, in the App Sandbox without network and without files beyond its container. Whatever an extension wants from outside, a file of its work folder included, goes to the app as a question ([ide-extension-wire](../ide-extension-wire/README.md)); the app knows the user's rights and answers ([ide-extension-host](../ide-extension-host/README.md)).

```mermaid
flowchart LR
    app(["the app: ide-extension-host"]) -->|"socket, handed over by XPC"| serve["serve: reads calls"]
    serve -->|"one thread each"| extension["extension: a component in its own store"]
    serve -->|"one thread"| grammars["grammar: parsers and documents"]
    serve -->|"one thread"| compile["Prepare: compiled ahead into the container"]
    extension -->|"HostCall, waits for the answer"| app
    grammars -->|"spans"| app
```

- Limits of its own: 64 MiB and ten seconds of guest time for a call of an extension, 150 MiB for a grammar's memory, two seconds for a parse. The app watches time and memory from outside as well, since a grammar's scanner cannot be interrupted from within.
- `cargo` turns on Tree-sitter's `wasm` feature for every crate it builds together with this one, so build, check and test it by itself: `--package ide-extension-service`.
- `--stdin` serves the socket at the standard input instead of XPC, outside the sandbox, for tests and development.
- `wit/` holds the interface descriptions of others with their licences.
