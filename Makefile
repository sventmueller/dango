# Entry points only; the build logic lives in xtask/src.
.DEFAULT_GOAL := help
.PHONY: help build run icon sweep lint check check-dictation perf fuzz ghostty-vt coverage ci seal-explain deploy test test-integration test-claude-latest release release-notarized

help: ## List the targets
	@awk 'BEGIN {FS = ":.*## "} /^[a-z-]+:.*## / {printf "  %-18s %s\n", $$1, $$2}' $(MAKEFILE_LIST)

build: ## Build the app into target/release with dictation, signed with the local certificate; the version unchanged
	cargo xtask bundle --release

run: ## Build the debug app into target/debug, signed for CloudKit development so the simulator sees it, and open it
	cargo xtask run --icloud

icon: ## Compile the app icon after a change in Icon Composer (assets/AppIcon.icon); the only target that needs Xcode
	cargo xtask icon

sweep: ## Remove what no build read lately from the build folders shared by all workspaces; DRY=1 only reports
	cargo --locked xtask sweep $(if $(DRY),--dry-run)

lint: ## The compiler against its pin, one version everywhere, formatting, the workspace-hack (E194), the dependencies' licenses, sources and duplicates, clippy, also with the selftest feature, the allowed thread-locals and statics, the files' and types' shape (E98), unused dependencies, the shared crates (G8) and the AppKit rules; warnings fail
	cargo --locked xtask toolchain
	cargo --locked xtask versions
	cargo fmt --all --check
	cargo hakari generate --diff --quiet
	cargo hakari manage-deps --dry-run --quiet
	cargo xtask thread-locals
	cargo xtask structure
	cargo xtask rules
	cargo deny --frozen check --hide-inclusion-graph bans licenses sources
# The service that runs extensions stays out of the other crates' build, which would otherwise take Wasmtime in (E548).
	cargo clippy --locked --workspace --exclude ide-extension-service --all-targets -- -D warnings
	cargo clippy --locked --package ide-extension-service --all-targets -- -D warnings
	cargo clippy --locked --package ide-app --package ide-ui-activity --package ide-ui-agent --package ide-ui-agent-cards --package ide-ui-agent-composer --package ide-ui-agent-kit --package ide-ui-agent-model --package ide-ui-browser --package ide-ui-central --package ide-ui-ci --package ide-ui-connectors --package ide-ui-containers --package ide-ui-debug --package ide-ui-editor --package ide-ui-export --package ide-ui-factory --package ide-leitstand --package ide-server-sessions --package ide-ui-files --package ide-ui-git --package ide-ui-lsp --package ide-ui-mac-control --package ide-ui-mac-sources --package ide-ui-preview --package ide-ui-remote --package ide-ui-settings --package ide-ui-terminal --package ide-ui-tests --package ide-ui-workspaces --package ide-git --package ide-session --all-targets --features ide-app/selftest,ide-ui-activity/selftest,ide-ui-agent/selftest,ide-ui-agent-cards/selftest,ide-ui-agent-composer/selftest,ide-ui-agent-kit/selftest,ide-ui-agent-model/selftest,ide-ui-browser/selftest,ide-ui-central/selftest,ide-ui-ci/selftest,ide-ui-connectors/selftest,ide-ui-containers/selftest,ide-ui-debug/selftest,ide-ui-editor/selftest,ide-ui-export/selftest,ide-ui-factory/selftest,ide-leitstand/selftest,ide-server-sessions/selftest,ide-ui-files/selftest,ide-ui-git/selftest,ide-ui-lsp/selftest,ide-ui-mac-control/selftest,ide-ui-mac-sources/selftest,ide-ui-preview/selftest,ide-ui-remote/selftest,ide-ui-settings/selftest,ide-ui-terminal/selftest,ide-ui-tests/selftest,ide-ui-workspaces/selftest,ide-git/selftest,ide-session/selftest -- -D warnings
	cargo clippy --locked --package ide-lsp --package ide-git --package ide-agent --package ide-predict --package ide-dap --package ide-thread --package ide-project --package ide-mirror --package ide-net --all-targets --features ide-mirror/fuzzing,ide-net/fuzzing,ide-project/fuzzing,ide-lsp/fuzzing,ide-git/fuzzing,ide-agent/fuzzing,ide-predict/fuzzing,ide-dap/fuzzing,ide-thread/fuzzing -- -D warnings

check: sweep lint ## sweep and lint, then the tests of the crates changed since the upstream branch and of those that depend on them, ALL=1 every test, and cargo check of Tapa's workspace in ../tapa, which builds the shared crates from here (G11); needs no keychain, no window and no network
	cargo xtask test-affected $(if $(ALL),--all)
# Tapa's lock file names the versions of the crates it takes from here, which each release raises, so cargo updates a copy.
	@if [ -f ../tapa/Cargo.toml ]; then echo "cargo check of ../tapa"; mkdir -p target/tapa-lock && cp ../tapa/Cargo.lock target/tapa-lock/ && cd ../tapa && cargo check --offline --config "resolver.lockfile-path='$(CURDIR)/target/tapa-lock/Cargo.lock'" --workspace --all-targets --features tapa/selftest; else echo "no ../tapa: Tapa not checked"; fi

check-dictation: ## Clippy and the tests of the app, ide-ui-dictation and ide-ui-editor with dictation, which builds whisper.cpp with cmake; for changes to it
	cargo clippy --package ide-app --package ide-ui-dictation --package ide-ui-editor --all-targets --features ide-app/dictation,ide-ui-editor/dictation,ide-ui-dictation/engine -- -D warnings
	cargo clippy --package ide-app --package ide-ui-dictation --package ide-ui-editor --all-targets --features ide-app/dictation,ide-ui-editor/dictation,ide-app/selftest,ide-ui-editor/selftest,ide-ui-dictation/engine,ide-ui-dictation/selftest -- -D warnings
	cargo test --package ide-app --package ide-ui-dictation --package ide-ui-editor --features ide-app/dictation,ide-ui-editor/dictation,ide-ui-dictation/engine

perf: ## Timing and memory budgets (E25) in a release build and the agent-perf, memory, memory-large-file, snappy-typing and snappy-load self-tests (E317: typing, a loaded tab switch and saving, alone and under load), compared with xtask/perf/baseline.json; run by hand only, no part of ci; meaningful only while the Mac is otherwise idle
	cargo xtask perf-clear
	cargo xtask limited-test --release -p ide-project -- --ignored --test-threads=1 tree::tests::a_folder_of_many index::tests::twenty_thousand index::tests::two_hundred_thousand
	cargo xtask limited-test --release -p ide-document -- --ignored --nocapture budget
	cargo xtask limited-test --release -p ide-vim -- --ignored --nocapture ten_megabyte
	cargo xtask limited-test --release -p ide-claude --test memory -- --ignored --nocapture
	cargo xtask limited-test --release -p ide-core --lib -- --ignored --nocapture signpost::tests::budget
	cargo xtask limited-test --release -p ide-suggest -- --ignored --nocapture budget_
	cargo xtask limited-test --release -p ide-terminal --lib -- --ignored --nocapture gather::tests::budget
	cargo xtask limited-test --release -p ide-thread --lib -- --ignored --nocapture tests::budget
	cargo xtask limited-test --release -p ide-ui-terminal --lib -- --ignored --nocapture shell::tests::budget
	cargo xtask limited-test --release -p ide-mirror --lib -- --ignored --nocapture round::tests::budget
	cargo xtask selftest --release agent-perf memory memory-large-file snappy-typing snappy-load
	cargo xtask perf-compare

fuzz: ## The crates' fuzz targets with the pinned nightly, FUZZ_SECONDS each (60 by default), and the property tests with a fresh seed; ARGS=<target>|properties picks some
	cargo xtask fuzz $(ARGS)

ghostty-vt: ## Build the pinned libghostty-vt into ~/.cache/ghostty-vt (needs zig, git and network) for ide-terminal-fuzz's comparison of ide-vt with Ghostty, which is skipped without it
	cargo xtask ghostty-vt

coverage: ## Line coverage of the tests and the offline selftest scenarios into target/coverage/; ARGS=--check fails below the goals
	cargo xtask coverage $(ARGS)

ci: ## cargo fmt, check with every test, compat, the Linux servers, the iPhone app in the simulator and every offline self-test; run again it does only what failed or changed; seals the content in a local ref. coverage, perf and fuzz run by hand
	cargo xtask ci

seal-explain: ## The seal of HEAD's content here and on GitHub, and what separates it from the nearest green seal
	cargo xtask seal explain

deploy: ## Notarize the next version, commit it in Cargo.toml and the lock files, upload the draft, push main, its green seal and tag, then publish the release; runs on its own in the background and writes target/deploy.log; ARGS=--minor raises the minor version, ARGS=--major the major version
	cargo xtask deploy --background $(ARGS)

test: check ## check, then the selftest probe and the accessibility audit, left to right and right to left
	cargo xtask selftest probe a11y a11y-rtl

test-integration: ## Real servers, git and CI with this Mac's sign-ins; ARGS=--list shows the plan, ARGS=--paid adds the agent CLIs
	cargo xtask integration $(ARGS)

test-claude-latest: ## The newest Claude CLI against the contract the app relies on, without a sign-in (R7); ARGS=--signed-in adds a short paid turn
	cargo xtask claude-latest $(ARGS)

release: ## Dry run of the release with dictation: an app and a disk image each for Apple Silicon and Intel, update feed and Cask in target/release-dry-run; sends nothing anywhere
	cargo xtask release

release-notarized: check ## The current version: Developer ID, notarized by Apple, into dist/; the version unchanged
	cargo xtask release --notarize
