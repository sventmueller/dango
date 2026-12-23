use super::*;

fn policy(approval: Approval, rules: Vec<Rule>) -> Policy {
    Policy {
        profile: Profile::Write,
        approval,
        sandbox: false,
        rules,
        order: false,
        grants: Vec::new(),
    }
}

#[test]
fn destructive_git_asks_even_when_everything_is_allowed_and_offers_no_rule() {
    let all = policy(
        Approval::All,
        vec![Rule::Command {
            prefix: "git push".into(),
        }],
    );
    let Verdict::Ask { rule, risky, .. } = all.decide(&Action::Command("git push -f".into())) else {
        panic!()
    };
    assert_eq!((rule, risky), (None, true));
    assert_eq!(all.decide(&Action::Command("git push".into())), Verdict::Allow);
}

#[test]
fn a_stored_rule_for_the_shell_does_not_let_a_destructive_command_in_it_through() {
    let stored = vec![
        Rule::Command { prefix: "sh".into() },
        Rule::Command { prefix: "git".into() },
    ];
    for approval in [Approval::Manual, Approval::Edits, Approval::All] {
        let policy = policy(approval, stored.clone());
        for command in ["sh -c 'git push -f'", "git -C x reset --hard", "cd a && git clean -fdx"] {
            assert!(
                matches!(
                    policy.decide(&Action::Command(command.into())),
                    Verdict::Ask {
                        rule: None,
                        reason: Some(Reason::Destructive(_)),
                        risky: true,
                        ..
                    }
                ),
                "{command} under {approval:?}"
            );
        }
    }
}

#[test]
fn dropping_or_clearing_the_stash_asks_every_time_and_can_never_be_stored() {
    let stored = vec![
        Rule::Command {
            prefix: "git stash".into(),
        },
        Rule::Command { prefix: "git".into() },
    ];
    for approval in [Approval::Manual, Approval::Edits, Approval::All] {
        let policy = policy(approval, stored.clone());
        for (command, why) in [
            ("git stash drop stash@{0}", Destructive::StashDrop),
            ("git stash clear", Destructive::StashClear),
        ] {
            assert_eq!(
                policy.decide(&Action::Command(command.into())),
                Verdict::Ask {
                    rule: None,
                    reason: Some(Reason::Destructive(why)),
                    blocked_path: None,
                    risky: true,
                    widen: None,
                },
                "{command} under {approval:?}"
            );
        }
    }
    let all = policy(Approval::All, vec![]);
    assert_eq!(all.decide(&Action::Command("git stash push".into())), Verdict::Allow);
}

#[test]
fn a_stored_prefix_allows_only_commands_whose_every_part_it_covers() {
    let manual = policy(
        Approval::Manual,
        vec![Rule::Command {
            prefix: "cargo test".into(),
        }],
    );
    assert_eq!(
        manual.decide(&Action::Command("cargo test -p x".into())),
        Verdict::Allow
    );
    assert_eq!(
        manual.decide(&Action::Command("cargo test && cargo test --doc".into())),
        Verdict::Allow
    );
    for command in [
        "cargo test && rm -rf /",
        "cargo test $(rm -rf /)",
        "cargo testing",
        "cargo",
    ] {
        assert!(
            matches!(manual.decide(&Action::Command(command.into())), Verdict::Ask { .. }),
            "{command}"
        );
    }
}

#[test]
fn a_stored_rule_covers_nothing_a_comment_a_here_document_or_an_unknown_name_hides() {
    let manual = policy(
        Approval::Manual,
        ["cargo test", "cat", "bash", "git", "tail"]
            .map(|prefix| Rule::Command { prefix: prefix.into() })
            .to_vec(),
    );
    let decide = |command: &str| manual.decide(&Action::Command(command.into()));
    for command in [
        "cargo test # don't\nrm -rf src",
        "cat <<'EOF'\nit's\nEOF\nrm -rf src",
        "PATH=. cargo test",
        "PATH=.; cargo test",
        "for PATH in .; do cargo test; done",
        "cargo() { rm -rf src; }; cargo test",
        "$X; cargo test",
        "git $SUB",
        "bash -c \"$SCRIPT\"",
        "cargo test | bash",
    ] {
        assert!(matches!(decide(command), Verdict::Ask { .. }), "{command}");
    }
    for command in [
        "cargo test 2>&1 | tail -5",
        "cargo test # don't",
        "cat <<'EOF'\nit's\nrm -rf src\nEOF",
        "for t in a b; do cargo test $t; done",
        "bash -euo pipefail -c 'make'",
        "cargo \\\n  test > /tmp/log",
    ] {
        assert_eq!(decide(command), Verdict::Allow, "{command}");
    }
}

#[test]
fn a_command_that_could_not_be_understood_asks_even_when_everything_is_allowed() {
    let stored = vec![Rule::Command { prefix: "echo".into() }];
    for approval in [Approval::Manual, Approval::Edits, Approval::All] {
        assert_eq!(
            policy(approval, stored.clone()).decide(&Action::Command("echo 'open".into())),
            Verdict::Ask {
                rule: None,
                reason: Some(Reason::NotUnderstood),
                blocked_path: None,
                risky: true,
                widen: None,
            },
            "{approval:?}"
        );
    }
    let all = policy(Approval::All, vec![]);
    assert_eq!(all.decide(&Action::Command("$CC a.c".into())), Verdict::Allow);
}

#[test]
fn the_offered_rule_is_the_program_and_its_subcommand() {
    let manual = policy(Approval::Manual, vec![]);
    let offered = |command: &str| match manual.decide(&Action::Command(command.into())) {
        Verdict::Ask { rule, .. } => rule,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        offered("cargo test -p ide-agent"),
        Some(Rule::Command {
            prefix: "cargo test".into()
        })
    );
    assert_eq!(
        offered("RUST_LOG=1 ls -la"),
        Some(Rule::Command { prefix: "ls".into() })
    );
    assert_eq!(
        offered("for t in a b; do cargo test $t; done"),
        Some(Rule::Command {
            prefix: "cargo test".into()
        })
    );
    for command in ["ls && pwd", "$CMD x", "'a b' c"] {
        assert_eq!(offered(command), None, "{command}");
    }
}

#[test]
fn modes_profiles_and_the_sandbox_decide_edits_reads_and_fetches() {
    let write = |inside| Action::Write {
        path: "a".into(),
        inside,
    };
    let read_outside = Action::Read {
        path: "/etc/hosts".into(),
        inside: false,
    };
    let fetch = Action::Fetch { host: "docs.rs".into() };
    assert!(matches!(
        policy(Approval::Manual, vec![]).decide(&write(true)),
        Verdict::Ask { .. }
    ));
    assert_eq!(
        policy(Approval::Manual, vec![Rule::Edits]).decide(&write(true)),
        Verdict::Allow
    );
    assert_eq!(policy(Approval::Edits, vec![]).decide(&write(true)), Verdict::Allow);
    assert!(matches!(
        policy(Approval::Edits, vec![]).decide(&write(false)),
        Verdict::Ask { .. }
    ));
    assert!(matches!(
        policy(Approval::Manual, vec![]).decide(&read_outside),
        Verdict::Ask {
            blocked_path: Some(_),
            ..
        }
    ));
    assert!(matches!(
        policy(Approval::Edits, vec![]).decide(&fetch),
        Verdict::Ask { .. }
    ));
    assert_eq!(
        policy(Approval::Manual, vec![Rule::Fetch { host: "docs.rs".into() }]).decide(&fetch),
        Verdict::Allow
    );
    let sandboxed = Policy {
        sandbox: true,
        ..policy(Approval::All, vec![])
    };
    assert!(matches!(sandboxed.decide(&read_outside), Verdict::Deny(_)));
    assert!(matches!(sandboxed.decide(&fetch), Verdict::Deny(_)));
    assert!(matches!(sandboxed.decide(&write(false)), Verdict::Deny(_)));
    let reader = Policy {
        profile: Profile::Ask,
        ..policy(Approval::All, vec![])
    };
    assert!(matches!(reader.decide(&write(true)), Verdict::Deny(_)));
    assert!(matches!(reader.decide(&Action::Command("ls".into())), Verdict::Deny(_)));
}

#[test]
fn an_order_builder_works_in_the_project_without_asking_and_is_refused_outside_it() {
    let builder = Policy::order(true);
    let inside = Action::Write {
        path: "src/a.rs".into(),
        inside: true,
    };
    let outside = Action::Read {
        path: "~/.ssh/id_ed25519".into(),
        inside: false,
    };
    assert_eq!(builder.decide(&inside), Verdict::Allow);
    assert_eq!(builder.decide(&Action::Command("cargo build".into())), Verdict::Allow);
    assert!(matches!(
        builder.decide(&outside),
        Verdict::Deny(Refusal::OutsideSandbox(_))
    ));
    let fetch = Action::Fetch { host: "docs.rs".into() };
    assert_eq!(builder.decide(&fetch), Verdict::Deny(Refusal::NoNetwork));
    let reader = Policy::order(false);
    assert_eq!(reader.decide(&inside), Verdict::Deny(Refusal::ReadOnly));
    assert_eq!(
        reader.decide(&Action::Command("ls".into())),
        Verdict::Deny(Refusal::ReadOnly)
    );
    assert_eq!(
        reader.decide(&Action::Read {
            path: "src/a.rs".into(),
            inside: true
        }),
        Verdict::Allow
    );
}

#[test]
fn only_git_that_discards_the_folders_own_work_counts_as_such() {
    for command in [
        "git reset --hard",
        "git clean -fd",
        "git reset --hard HEAD~1 && git clean -fdx",
        "cargo test; git clean -fd",
    ] {
        assert!(discards_only_own_work(command), "{command}");
    }
    for command in [
        "git status",
        "git push -f",
        "git reset --hard && git push --force",
        "git stash drop",
        "git -C ../main reset --hard",
        "git --git-dir=../main/.git reset --hard",
        "GIT_DIR=../main/.git git reset --hard",
        "sh -c 'git reset --hard'",
        "cd ../main && git reset --hard",
        "command cd ../main && git reset --hard",
        "builtin pushd ../main; git clean -fd",
        "git -c core.worktree=../main clean -fd",
        "export GIT_DIR=../main/.git; git reset --hard",
        "git() { command git -C ../main \"$@\"; }; git reset --hard",
        "eval 'cd ../main'; git reset --hard",
        "git reset --hard; echo 'open",
        "GIT_CONFIG_KEY_0=core.worktree GIT_CONFIG_VALUE_0=../main GIT_CONFIG_COUNT=1 git reset --hard",
    ] {
        assert!(!discards_only_own_work(command), "{command}");
    }
}

#[test]
fn an_orders_builder_discards_its_own_work_without_asking_and_nothing_else_does() {
    let builder = Policy::order(true);
    let discard = Action::Discard("git reset --hard".into());
    assert_eq!(builder.decide(&discard), Verdict::Allow);
    assert!(matches!(
        builder.decide(&Action::Command("git reset --hard".into())),
        Verdict::Ask {
            reason: Some(Reason::Destructive(_)),
            ..
        }
    ));
    assert_eq!(Policy::order(false).decide(&discard), Verdict::Deny(Refusal::ReadOnly));
    assert!(matches!(
        policy(Approval::Manual, Vec::new()).decide(&discard),
        Verdict::Ask {
            reason: Some(Reason::Destructive(_)),
            ..
        }
    ));
}

fn places() -> Places {
    Places::new(
        std::path::Path::new("/nonexistent-work/shop"),
        std::path::Path::new("/nonexistent-home/me"),
    )
}

#[test]
fn a_forbidden_command_is_refused_before_every_approval_also_as_an_orders_discard() {
    let everything = policy(Approval::All, vec![Rule::Command { prefix: "rm".into() }]);
    let order = Policy::order(true);
    let refused = Verdict::Deny(Refusal::Forbidden(Forbidden::Delete("/".into())));
    for action in [
        Action::Command("rm -rf /".into()),
        Action::Discard("git reset --hard && rm -rf /".into()),
    ] {
        assert_eq!(everything.verdict(&action, &places()), refused, "{action:?}");
        assert_eq!(order.verdict(&action, &places()), refused, "{action:?}");
    }
    let widened = Action::Widened {
        command: "rm -rf $HOME".into(),
        widen: Widen {
            grant: Grant {
                network: true,
                paths: Vec::new(),
            },
            reason: None,
        },
    };
    assert!(matches!(
        everything.verdict(&widened, &places()),
        Verdict::Deny(Refusal::Forbidden(Forbidden::Delete(_)))
    ));
    assert_eq!(
        everything.verdict(&Action::Command("rm -rf target".into()), &places()),
        Verdict::Allow
    );
    assert_eq!(
        order.verdict(&Action::Discard("git reset --hard".into()), &places()),
        Verdict::Allow
    );
}

fn widened(network: bool, paths: &[&str]) -> Action {
    Action::Widened {
        command: "cargo fetch".into(),
        widen: Widen {
            grant: Grant {
                network,
                paths: paths.iter().map(std::path::PathBuf::from).collect(),
            },
            reason: Some("it downloads the crates".into()),
        },
    }
}

#[test]
fn widening_the_sandbox_asks_under_every_mode_and_past_stored_rules() {
    let stored = vec![Rule::Command {
        prefix: "cargo fetch".into(),
    }];
    for approval in [Approval::Manual, Approval::Edits, Approval::All] {
        let sandboxed = Policy {
            sandbox: true,
            ..policy(approval, stored.clone())
        };
        let Verdict::Ask { rule, widen, risky, .. } = sandboxed.decide(&widened(true, &["/cache"])) else {
            panic!("{approval:?} lets the widening through");
        };
        assert_eq!((rule, risky), (None, false));
        assert_eq!(widen.map(|w| w.grant.network), Some(true));
    }
    let open = policy(Approval::All, Vec::new());
    assert_eq!(
        open.decide(&widened(true, &[])),
        Verdict::Allow,
        "without the sandbox there is nothing to widen"
    );
}

#[test]
fn a_grant_for_the_thread_covers_exactly_its_rights_and_never_an_order() {
    let mut thread = Policy {
        sandbox: true,
        ..policy(Approval::All, Vec::new())
    };
    thread.grants.push(Grant {
        network: false,
        paths: vec!["/cache".into()],
    });
    assert_eq!(thread.decide(&widened(false, &["/cache/registry"])), Verdict::Allow);
    for wider in [widened(true, &["/cache"]), widened(false, &["/cache", "/other"])] {
        assert!(
            matches!(thread.decide(&wider), Verdict::Ask { widen: Some(_), .. }),
            "{wider:?}"
        );
    }
    let manual = Policy {
        approval: Approval::Manual,
        ..thread.clone()
    };
    assert!(
        matches!(
            manual.decide(&widened(false, &["/cache"])),
            Verdict::Ask {
                widen: None,
                rule: Some(_),
                ..
            }
        ),
        "a granted right still asks for the command as any command does"
    );
    thread.grants.clear();
    assert!(matches!(
        thread.decide(&widened(false, &["/cache"])),
        Verdict::Ask { .. }
    ));
    for builds in [true, false] {
        let expected = if builds { Refusal::NoWidening } else { Refusal::ReadOnly };
        assert_eq!(
            Policy::order(builds).decide(&widened(true, &[])),
            Verdict::Deny(expected)
        );
    }
}

#[test]
fn a_destructive_widened_command_asks_for_both_and_offers_no_grant_for_the_thread() {
    let sandboxed = Policy {
        sandbox: true,
        ..policy(Approval::All, Vec::new())
    };
    let action = Action::Widened {
        command: "git clean -fdx".into(),
        widen: Widen {
            grant: Grant {
                network: true,
                paths: vec!["/cache".into()],
            },
            reason: None,
        },
    };
    let Verdict::Ask {
        rule,
        reason,
        risky,
        widen,
        ..
    } = sandboxed.decide(&action)
    else {
        panic!("the destructive widening runs without asking");
    };
    assert_eq!(rule, None);
    assert!(matches!(reason, Some(Reason::Destructive(_))), "{reason:?}");
    assert!(risky);
    assert_eq!(
        widen.map(|w| w.grant.network),
        Some(true),
        "the widening is named in the question"
    );
}
