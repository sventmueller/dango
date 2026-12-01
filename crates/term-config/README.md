# term-config

Tapa's own, not copied from Dango. The terminal's settings (E14): one TOML file with a version number, migrated when an older version is read, which the settings window writes too and the app reloads while it runs (F159, F160). Profiles inherit from one another (F161), themes come in a light and a dark variant (F162) whose built-in ones take the product's name from `term_base::identity()` (E19), and key bindings report their conflicts (F167). Dango reads its terminal's settings through this crate too.
