# Changes against objc2-application-services 0.3.2

This directory is a copy of `objc2-application-services` 0.3.2 as published on crates.io (git `7b1abfd7`, see `.cargo_vcs_info.json`; `.crate` SHA-256 `69282c2b5bc58fba07cb9de2113619532eb551e98efe3d8d695509ef45fbd53b`), included through `[patch.crates-io]` in the root `Cargo.toml` and in Tapa's (E444). It drops `unsafe` from the Accessibility functions Dango calls that take no raw pointer and accept any value, by objc2's criteria in `docs/frameworks_soundness.md` of the objc2 repository. Each change carries a `Dango:` comment. To move to a newer upstream version, copy its crate source and apply the list again, unless upstream has marked them safe itself.

## Safe functions (`src/generated/HIServices/AXUIElement.rs`)

- `AXIsProcessTrusted`: no arguments.
- `AXUIElement::new_application`: any pid; one without a process makes later calls fail with an error.
- `AXUIElement::new_system_wide`: no arguments.
- `AXUIElement::perform_action`: the target application checks the action name.
- `AXUIElement::set_messaging_timeout`: a bad value is refused with an error code.

## Kept unsafe on purpose

`copy_attribute_value` and `pid` write through raw out pointers in 0.3.2; `set_attribute_value` needs a value of the attribute's type; `AXValueCreate` and `AXValueGetValue` read and write through an untyped pointer.
