# term-config

Tapa's own, not copied from Dango. The terminal's settings (E14): one TOML file with a version number, migrated when an older version is read, which the settings window writes too and the app reloads while it runs (F159, F160). Profiles inherit from one another (F161), themes come in a light and a dark variant (F162) whose built-in ones take the product's name from `term_base::identity()` (E19), and key bindings report their conflicts (F167). Dango reads its terminal's settings through this crate too.

```mermaid
flowchart TB
    app["the app"] -->|"Config::load(default_path()): config.toml in the data folder"| file[("config.toml with a version number")]
    file -->|"Config::parse: toml::Table"| migrate["migrate::to_current, one step per version"]
    migrate -->|"schema::read, keys::merged"| config[("Config")]
    config -->|"Config, Warning for what was not understood"| app
    app -->|"Config::save: atomic_write"| file
    window["settings window"] -->|"Document::set, remove: one field in the user's own text"| file
    app -->|"watch(path, changed)"| watcher["thread config-watch: time and size twice a second"]
    watcher -->|"changed(): reload while running"| app
    config -->|"profile(name): inherits up to the settings"| profile["Profile"]
    app -->|"Themes::load(folders), get(name, dark, high_contrast)"| themes[("built-in themes named by term_base::identity(), themes from folders")]
    config -->|"bindings, conflicts"| keys["key bindings"]
    dango["Dango: its own settings, E199"] -->|"Config::default with its switches set"| config
```
