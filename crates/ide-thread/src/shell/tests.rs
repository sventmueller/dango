use serde_json::json;

use std::path::{Path, PathBuf};

use super::*;

#[test]
fn destructive_git_commands_are_found_in_any_spelling() {
    for (command, why) in [
        ("git push --force", Destructive::ForcePush),
        ("git push -f origin main", Destructive::ForcePush),
        ("git push --force-with-lease", Destructive::ForcePush),
        (
            "git push --force-with-lease=main:abc origin main",
            Destructive::ForcePush,
        ),
        ("git -C repo push origin +main", Destructive::ForcePush),
        ("echo ok; git push -uf origin x", Destructive::ForcePush),
        ("git push --mirror backup", Destructive::ForcePush),
        ("cd x && git reset --hard HEAD~1", Destructive::ResetHard),
        ("git -C x reset --hard", Destructive::ResetHard),
        (
            "git --git-dir=.git --work-tree=. reset --hard origin/main",
            Destructive::ResetHard,
        ),
        ("git -c core.pager=cat reset --hard", Destructive::ResetHard),
        ("git clean -fd", Destructive::Clean),
        ("git clean -fdx", Destructive::Clean),
        ("git clean -xdf", Destructive::Clean),
        ("/usr/bin/git clean --force", Destructive::Clean),
        ("git stash drop", Destructive::StashDrop),
        ("git stash drop stash@{1}", Destructive::StashDrop),
        ("git -C repo stash --quiet drop", Destructive::StashDrop),
        ("git stash clear", Destructive::StashClear),
        ("make && git stash clear", Destructive::StashClear),
        ("cargo test || git reset --hard", Destructive::ResetHard),
        ("ls | xargs git clean -f", Destructive::Clean),
        ("echo $(git reset --hard)", Destructive::ResetHard),
        ("sudo git push --force", Destructive::ForcePush),
        ("env GIT_TRACE=1 git push -f", Destructive::ForcePush),
    ] {
        assert_eq!(destructive_git(command), Some(why), "{command}");
    }
}

#[test]
fn commands_inside_a_shell_or_eval_count_too() {
    for (command, why) in [
        ("sh -c 'git push -f'", Destructive::ForcePush),
        ("bash -c \"cd repo && git reset --hard\"", Destructive::ResetHard),
        ("bash -lc 'git clean -fdx'", Destructive::Clean),
        ("/bin/zsh -e -c 'git stash clear'", Destructive::StashClear),
        ("env X=1 sh -c 'sh -c \"git push --force\"'", Destructive::ForcePush),
        ("eval 'git reset --hard'", Destructive::ResetHard),
        ("ssh-agent sh -c 'git push -f' && true", Destructive::ForcePush),
    ] {
        assert_eq!(destructive_git(command), Some(why), "{command}");
    }
}

#[test]
fn harmless_commands_are_not_destructive() {
    for command in [
        "git push origin main",
        "git push -u origin feature",
        "git reset --soft HEAD~1",
        "git reset HEAD file",
        "git clean -n",
        "git clean -fn",
        "git clean -f --dry-run",
        "echo 'git push --force'",
        "git log --format=%f",
        "git stash",
        "git stash push -m drop",
        "git stash list",
        "git stash pop",
        "git stash show clear",
        "sh -c 'git status'",
        "bash script.sh -c",
        "bash -c",
        "grep -c 'git reset --hard' notes.txt",
        "",
    ] {
        assert_eq!(destructive_git(command), None, "{command}");
    }
}

#[test]
fn the_command_is_read_from_a_string_or_a_list_of_words() {
    assert_eq!(
        always_asks_input(&json!({"command": "git push -f"})),
        Some(AlwaysAsk::Destructive(Destructive::ForcePush))
    );
    assert_eq!(
        always_asks_input(&json!({"command": ["git", "reset", "--hard"]})),
        Some(AlwaysAsk::Destructive(Destructive::ResetHard))
    );
    assert_eq!(always_asks_input(&json!({"file_path": "git clean -fd"})), None);
    assert_eq!(always_asks_input(&json!({"command": 3})), None);
}

#[test]
fn quoting_and_git_spellings_do_not_hide_a_destructive_command() {
    for (command, why) in [
        ("echo \"$(git reset --hard)\"", Destructive::ResetHard),
        ("echo \"`git reset --hard`\"", Destructive::ResetHard),
        ("echo \"a $(echo (x)) $(git push -f) b\"", Destructive::ForcePush),
        ("echo \"\\\"\"; git reset --hard", Destructive::ResetHard),
        ("echo $'\\''; git clean -fd", Destructive::Clean),
        ("git reset $'--hard'", Destructive::ResetHard),
        ("git reset $'\\x2d\\x2dhard'", Destructive::ResetHard),
        ("git reset $\"--hard\"", Destructive::ResetHard),
        ("git reset --har HEAD~1", Destructive::ResetHard),
        ("git clean --forc -d", Destructive::Clean),
        ("git push --mirr backup", Destructive::ForcePush),
        ("git --config-env user.name=NAME reset --hard", Destructive::ResetHard),
        ("git --attr-source HEAD push -f", Destructive::ForcePush),
        ("sudo -u git git reset --hard", Destructive::ResetHard),
        ("bash <<< 'git reset --hard'", Destructive::ResetHard),
        ("sh <<<\"git stash clear\"", Destructive::StashClear),
    ] {
        assert_eq!(destructive_git(command), Some(why), "{command}");
    }
    for command in [
        "echo \"\\\"; git reset --hard; \\\"\"",
        "git commit -m \"say \\\"git push -f\\\"\"",
        "bash script.sh <<< 'git reset --hard'",
        "git reset --soft",
    ] {
        assert_eq!(destructive_git(command), None, "{command}");
    }
}

/// The values of the words of each command `command` runs, `None` for a word only the running shell knows.
fn calls(command: &str) -> Vec<Vec<Option<String>>> {
    let reading = Reading::of(command);
    assert!(reading.is_understood(), "{command}");
    reading
        .calls()
        .map(|call| call.words.iter().map(Word::value).collect())
        .collect()
}

/// `calls` of a command line whose words are all known.
fn known_calls(command: &str) -> Vec<Vec<String>> {
    calls(command)
        .into_iter()
        .map(|words| words.into_iter().map(|word| word.expect(command)).collect())
        .collect()
}

#[test]
fn substitutions_inside_double_quotes_are_commands_of_their_own() {
    assert_eq!(
        calls("cargo test \"$(git rev-parse HEAD)\" && ls"),
        [
            vec![Some("git".into()), Some("rev-parse".into()), Some("HEAD".into())],
            vec![Some("cargo".into()), Some("test".into()), None],
            vec![Some("ls".into())],
        ]
    );
    assert_eq!(
        calls("echo \"`date`\""),
        [vec![Some("date".into())], vec![Some("echo".into()), None]]
    );
    assert_eq!(
        known_calls("say \"a \\\"b\\\" \\x\" $'c\\td'"),
        [["say", "a \"b\" \\x", "c\td"]]
    );
}

#[test]
fn a_comment_hides_neither_the_next_line_nor_a_quote_in_it() {
    assert_eq!(
        known_calls("cargo test # don't\nrm -rf src"),
        [vec!["cargo", "test"], vec!["rm", "-rf", "src"]]
    );
    assert_eq!(
        known_calls("echo a#b '#c' # d \\\nls"),
        [vec!["echo", "a#b", "#c"], vec!["ls"]]
    );
    assert_eq!(
        destructive_git("# don't lose this\ngit reset --hard"),
        Some(Destructive::ResetHard)
    );
    assert_eq!(destructive_git("ls # git reset --hard"), None);
}

#[test]
fn a_here_document_is_text_and_only_its_substitutions_run() {
    assert_eq!(
        destructive_git("cat > notes.md <<'EOF'\nit's\ngit reset --hard\n$(git push -f)\nEOF"),
        None
    );
    assert_eq!(
        destructive_git("cat <<'EOF'\nit's\nEOF\ngit reset --hard"),
        Some(Destructive::ResetHard)
    );
    assert_eq!(
        destructive_git("cat <<EOF\nit's $(git push -f)\nEOF"),
        Some(Destructive::ForcePush)
    );
    assert_eq!(destructive_git("cat <<EOF\n\\$(git push -f)\nEOF"), None);
    assert_eq!(
        destructive_git("cat <<-A <<\"B\" && git clean -fd\n\ta\n\tA\nb\nB\n"),
        Some(Destructive::Clean)
    );
    assert_eq!(
        destructive_git("bash <<'EOF'\ngit reset --hard\nEOF"),
        Some(Destructive::ResetHard),
        "a shell runs what it reads"
    );
    for open in [
        "cat <<EOF",
        "cat <<EOF\ntext",
        "cat <<EOF\nEO\\\nF\nls\nEOF",
        "x=$(cat <<EOF\na\nEOF)\ngit status\nEOF\n)",
    ] {
        assert!(!Reading::of(open).is_understood(), "{open}");
    }
}

#[test]
fn a_backslash_at_the_end_of_a_line_joins_it_with_the_next() {
    for command in [
        "git \\\npush --force",
        "git pu\\\nsh --force",
        "git push \\\n  --for\\\nce",
    ] {
        assert_eq!(destructive_git(command), Some(Destructive::ForcePush), "{command}");
    }
    assert_eq!(known_calls("a &\\\n& b"), [["a"], ["b"]]);
}

#[test]
fn the_script_of_a_shell_is_found_behind_all_its_options() {
    for command in [
        "bash -euo pipefail -c 'git reset --hard'",
        "bash -o errexit -o pipefail -c 'git reset --hard'",
        "bash -c -e 'git reset --hard'",
        "bash -ceuo pipefail -- 'git reset --hard'",
        "bash +x -O extglob -c 'git reset --hard'",
        "bash --norc --rcfile x -c 'git reset --hard'",
        "zsh -o errexit -c 'git reset --hard'",
        "zsh -oerrexit -c 'git reset --hard'",
        "bash $OPTIONS -c 'git reset --hard'",
        "fish -c 'git reset --hard'",
        "bash -s < /dev/null <<< 'git reset --hard'",
    ] {
        assert_eq!(destructive_git(command), Some(Destructive::ResetHard), "{command}");
    }
    for command in ["bash -euo pipefail script.sh -c 'git reset --hard'", "bash -o -c"] {
        assert_eq!(destructive_git(command), None, "{command}");
    }
}

#[test]
fn compound_commands_run_the_commands_in_them() {
    for command in [
        "if a; then git reset --hard; fi",
        "if a; then b; elif git reset --hard; then c; else d; fi",
        "for f in *.rs; do git reset --hard; done",
        "for ((i = 0; i < 3; i++)); do git reset --hard; done",
        "while read -r l; do git reset --hard; done < list",
        "until git reset --hard; do sleep 1; done",
        "case $x in a | b) ls ;; (*) git reset --hard ;; esac",
        "case $x in a) git reset --hard; esac",
        "{ git reset --hard; } 2>&1",
        "(cd x && (git reset --hard))",
        "f() { git reset --hard; }; f",
        "function f { git reset --hard; }",
        "! git reset --hard",
        "time -p git reset --hard",
        "[[ -n $(git reset --hard) ]]",
        "(( $(git reset --hard) + 1 ))",
        "x=(a $(git reset --hard))",
        "declare -a x=(a `git reset --hard`)",
        "echo ${x:-$(git reset --hard)}",
        "echo \"${x:-\"$(git reset --hard)\"}\"",
        "echo $((1 + $(git reset --hard)))",
        "diff <(git reset --hard) b",
        "tee >(git reset --hard) < a",
        "cat <<< \"$(git reset --hard)\"",
        "echo > \"$(git reset --hard)\"",
        "echo `echo \\`git reset --hard\\``",
    ] {
        let reading = Reading::of(command);
        assert!(reading.is_understood(), "{command}");
        assert_eq!(reading.destructive(), Some(Destructive::ResetHard), "{command}");
    }
}

#[test]
fn what_the_parser_does_not_know_is_not_understood_and_asks() {
    for command in [
        "echo 'open",
        "echo \"open",
        "echo $(open",
        "echo `open",
        "echo ${open",
        "echo a)",
        "(a",
        "{ a",
        "if a; then b",
        "for x in a; b; done",
        "case a in b) c",
        "a &&& b",
        "a ;; b",
        "a | | b",
        "then",
        "echo (a)",
        "ls *(e:'rm x':)",
        "echo ${(e)x}",
        "echo ${x@P}",
        "echo $[1 + 1]",
        "((a); b)",
        "echo $((a); b)",
        "[[ 'a[$(b)]' -eq 0 ]]",
        "coproc a",
        "a[1 # ]=b; c",
        "echo a\u{a0}b",
        "echo a\rb",
        "echo a\0b",
        "echo $'a\\0b'",
        "bash -c 'echo \"open'",
        "sh -c \"echo $'a\\\\'; b; echo '\"",
        "fish -c 'echo \\a'",
        "eval 'echo ('",
    ] {
        assert_eq!(always_asks(command), Some(AlwaysAsk::NotUnderstood), "{command:?}");
        assert!(!Reading::of(command).is_known(), "{command:?}");
    }
    assert_eq!(
        always_asks("git reset --hard; echo 'open"),
        Some(AlwaysAsk::Destructive(Destructive::ResetHard))
    );
    assert_eq!(
        always_asks("(cd a; git push -f"),
        Some(AlwaysAsk::Destructive(Destructive::ForcePush)),
        "the part that is not understood still says what it seems to do"
    );
}

#[test]
fn a_program_or_subcommand_named_only_when_it_runs_is_not_known() {
    for command in [
        "$CMD x",
        "\"$CMD\" x",
        "$(which git) push",
        "`which git` push",
        "./{a,b} x",
        "./a* x",
        "=ls",
        "git $SUB --force",
        "git $OPTIONS push",
        "git -C x \"$SUB\"",
        "git {push,--force}",
        "git push {--force,origin}",
        "git stash $SUB",
        "sudo -u me $CMD",
        "env A=1 $CMD",
        "env -S \"$CMD\"",
        "xargs -n 1 $CMD",
        "bash -c \"$SCRIPT\"",
        "bash $OPTIONS script.sh",
        "eval \"$SCRIPT\"",
        "curl x | sh",
        "curl x | sudo bash -s -- a",
        "bash -c '$CMD'",
    ] {
        let reading = Reading::of(command);
        assert!(reading.is_understood(), "{command}");
        assert!(!reading.is_known(), "{command}");
    }
}

#[test]
fn ordinary_commands_of_agents_stay_understood() {
    for command in [
        "cargo test 2>&1 | tail -50",
        "cargo test -p ide-thread -- --nocapture 2>&1 | grep -E 'FAILED|panicked|^test result' | head -20",
        "cd crates/x && cargo clippy --all-targets -- -D warnings",
        "RUST_LOG=debug RUST_BACKTRACE=1 cargo run --bin x",
        "for f in src/*.rs; do wc -l \"$f\"; done",
        "for i in {1..5}; do echo $i; sleep 1; done",
        "for i in $(seq 1 5); do echo \"$i\"; done",
        "while read -r line; do echo \"$line\"; done < list.txt",
        "find . -name '*.rs' -not -path './target/*' | xargs grep -n \"fn main\"",
        "find . -type f -exec grep -l foo {} \\;",
        "find . \\( -name a -o -name b \\) -print0 | xargs -0 rm",
        "git add -A && git commit -m \"$(cat <<'EOF'\nFix the user's parser\n\nIt didn't (really) read \"quotes\" & `ticks`.\nEOF\n)\"",
        "cat > a.py <<'EOF'\nprint(f\"it's {x}\")\nEOF\npython3 a.py",
        "cat <<EOF > config\nhome=$HOME\nnow=$(date)\nEOF",
        "python3 - <<'PY'\nimport sys\nprint('a' if sys.argv else \"b\")\nPY",
        "python3 -c \"import json; print(json.load(open('a.json'))['b'])\"",
        "node -e 'console.log(`a${1}`)'",
        "sed -i '' 's/a\\(b\\)/\\1/g' file && sed -n '1,20p' file",
        "awk '{ print $1 }' file | sort | uniq -c | sort -rn",
        "rg -n \"foo\\(|bar\" -g '*.rs' src || true",
        "git diff HEAD~1 --stat; git log --oneline -5; git show HEAD:src/a.rs | head",
        "git log --format='%h %s' main..HEAD",
        "git stash push -m 'wip' && git stash pop",
        "if [ -f Cargo.toml ]; then cargo build; else echo none; fi",
        "[[ $x =~ ^(a|b)[0-9]+$ ]] && echo yes",
        "[ -d node_modules ] || npm ci --no-audit",
        "test -f .env && echo \"exists\" || echo \"missing\"",
        "(cd web && npm test) > /tmp/web.log 2>&1 &",
        "npm run build >/dev/null 2>&1; echo \"exit: $?\"",
        "echo \"${PATH//:/$'\\n'}\"",
        "export PATH=\"$HOME/.cargo/bin:$PATH\" && cargo --version",
        "VERSION=$(jq -r .version package.json); echo \"v${VERSION%-*} ${#VERSION}\"",
        "echo $((1 + 2 * (3 - 1)))",
        "curl -s 'http://localhost:3000/a?b=1&c=2' -H \"Authorization: Bearer $TOKEN\" | jq '.a[0]'",
        "ls -la ~/Library && stat -f %z a",
        "diff <(sort a) <(sort b)",
        "bash -lc 'cd x && cargo test 2>&1 | tail'",
        "bash -euo pipefail -c 'make check'",
        "docker run --rm -v \"$PWD:/w\" -w /w rust:1 bash -c \"cargo test && cargo doc\"",
        "ssh host 'cd /srv && ls'",
        "cargo build \\\n  --release \\\n  --locked",
        "# build first\ncargo build\n\n# then test\ncargo test",
        "set -e; trap 'rm -f x' EXIT; make",
        "kill %1 2>/dev/null; wait",
        "printf '%s\\n' a b | while IFS= read -r x; do echo \"$x\"; done",
        "arr=(a b 'c d'); echo \"${arr[@]}\" \"${#arr[@]}\" \"${arr[0]}\"",
        "case \"$1\" in start|stop) echo ok ;; *) exit 1 ;; esac",
        "",
        "  # nothing\n",
    ] {
        let reading = Reading::of(command);
        assert!(reading.is_understood(), "{command}");
        assert!(reading.is_known(), "{command}");
        assert_eq!(reading.destructive(), None, "{command}");
    }
}

#[test]
fn a_list_of_arguments_is_read_word_by_word() {
    assert_eq!(
        always_asks_input(&json!({"command": ["env", "a='", "git", "reset", "--hard"]})),
        Some(AlwaysAsk::Destructive(Destructive::ResetHard))
    );
    assert_eq!(
        always_asks_input(&json!({"command": ["/bin/zsh", "-lc", "git push --force"]})),
        Some(AlwaysAsk::Destructive(Destructive::ForcePush))
    );
    assert_eq!(
        always_asks_input(&json!({"command": ["git", "commit", "-m", "it's fine"]})),
        None
    );
}

#[test]
fn the_files_a_command_writes_its_output_to_are_found_from_its_folder() {
    let cwd = Path::new("/repo");
    let home = ide_core::paths::home();
    for (command, files) in [
        (
            "make check > /tmp/check.log 2>&1; echo \"exit $?\" >> /tmp/check.log; tail -5 /tmp/check.log",
            vec![PathBuf::from("/tmp/check.log"), PathBuf::from("/tmp/check.log")],
        ),
        (
            "make deploy >target/deploy.log 2>&1",
            vec![PathBuf::from("/repo/target/deploy.log")],
        ),
        (
            "cd /work/app && cargo test 1> out.txt",
            vec![PathBuf::from("/work/app/out.txt")],
        ),
        (
            "cd sub; cd .. ; ls &> list.txt",
            vec![PathBuf::from("/repo/sub/../list.txt")],
        ),
        (
            "(time make check) > ~/logs/check.log 2>&1",
            vec![home.join("logs/check.log")],
        ),
        ("echo \"a > b\" > 'my log.txt'", vec![PathBuf::from("/repo/my log.txt")]),
        ("run foo2>x.log", vec![PathBuf::from("/repo/x.log")]),
        (
            "cat > /tmp/b.sh <<'EOF'\n$M -json > /tmp/r/$name.json 2> /tmp/r/$name.err\nEOF\nchmod +x /tmp/b.sh; /tmp/b.sh > /tmp/b.log 2>&1",
            vec![PathBuf::from("/tmp/b.log")],
        ),
        ("cd \"$DIR\" && make > /abs.log", vec![PathBuf::from("/abs.log")]),
    ] {
        assert_eq!(output_files(command, cwd), files, "{command}");
    }
}

#[test]
fn errors_devices_pipes_and_unknown_places_are_no_output_files() {
    for command in [
        "cargo build 2> err.log",
        "make > /dev/null 2>&1",
        "make 2>&1 | tee build.log",
        "echo 'x > y'",
        "make > \"$LOG\"",
        "cd \"$DIR\" && make > rel.log",
        "cd - && make > rel.log",
        "cat > script.sh <<EOF\necho hi\nEOF",
        "make >&2",
        "bash -c '{ make; } > nested.log'",
        "make <> both.log",
        "",
    ] {
        assert_eq!(
            output_files(command, Path::new("/repo")),
            Vec::<PathBuf>::new(),
            "{command}"
        );
    }
}

#[test]
fn deep_nesting_ends() {
    let mut command = "git status".to_string();
    for _ in 0..40 {
        command = format!("eval {command}");
    }
    assert_eq!(destructive_git(&command), None);
}
