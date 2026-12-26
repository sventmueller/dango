//! The orchestrator's git past the commit: the order's base merged into its worktree with and without conflicts, the
//! take-over with what refuses it (B45a), the checks a restart makes for them (C66), the reviewer's input and the
//! refusals of a worktree that cannot be made.

use super::*;

/// The worktree of `order` on `order/<order>` from `main`, with `file` written and committed there; the parent and
/// the commit.
fn committed(repos: &Repos, root: &Path, order: &OrderId, file: &str, text: &str) -> (ThreadTree, String, String) {
    let branch = format!("order/{}", order.0);
    let tree = make_worktree(repos, root, order, &branch, &tip(repos), "main").unwrap();
    std::fs::write(tree.path.join(file), text).unwrap();
    let copy = open_in(repos, &tree.path).unwrap();
    let parent = copy.head().unwrap().unwrap().to_string();
    let op = OperationId("op-1".into());
    let OpResult::Committed { commit: made, .. } = commit(&copy, &branch, &op, "Turn 1", &parent) else {
        panic!("a commit");
    };
    (tree, parent, made)
}

fn commit_in_main(root: &Path, file: &str, text: &str) {
    std::fs::write(root.join(file), text).unwrap();
    raw(root, &["add", "."]);
    raw(root, &["commit", "--quiet", "-m", "on main"]);
}

fn take_over_action(head: &str) -> Action {
    Action::TakeOver {
        target: "main".into(),
        head: head.into(),
        expected: String::new(),
    }
}

#[test]
fn a_worktree_is_not_made_from_a_missing_base_nor_on_a_branch_another_has() {
    let (_scratch, root, repos) = repository("refused-tree");
    let missing = make_worktree(&repos, &root, &OrderId("o-1".into()), "order/o-1", &tip(&repos), "nope");
    assert_eq!(
        missing.map(|t| t.branch),
        Err(Box::new(stopped(Stopped::NoBranch("nope".into()))))
    );
    let taken = make_worktree(&repos, &root, &OrderId("o-2".into()), "custom", &tip(&repos), "main");
    assert_eq!(
        taken.map(|t| t.branch),
        Err(Box::new(stopped(Stopped::BranchTaken("custom".into()))))
    );
    assert!(tree_of(&root, &OrderId("o-9".into())).unwrap().is_none());
}

#[test]
fn a_commit_without_changes_is_nothing_to_commit() {
    let (_scratch, root, repos) = repository("nothing");
    let (tree, _, made) = committed(&repos, &root, &OrderId("o-1".into()), "b.txt", "b\n");
    let copy = open_in(&repos, &tree.path).unwrap();
    let op = OperationId("op-2".into());
    assert_eq!(
        commit(&copy, "refs/heads/order/o-1", &op, "Turn 2", &made),
        OpResult::NothingToCommit
    );
}

#[test]
fn the_base_merges_into_the_order_once_and_then_finds_it_up_to_date() {
    let (_scratch, root, repos) = repository("merge");
    let (tree, _, made) = committed(&repos, &root, &OrderId("o-1".into()), "b.txt", "b\n");
    commit_in_main(&root, "c.txt", "c\n");
    let main_tip = repos.head().unwrap().unwrap().to_string();
    assert_eq!(
        take_over(&repos, &tree, &made),
        OpResult::TargetMoved,
        "the base has commits the order lacks"
    );
    let OpResult::Merged { head, base, moved, .. } = merge_target(&repos, &tree) else {
        panic!("a merge");
    };
    assert_eq!((base.as_str(), moved), (main_tip.as_str(), true));
    assert!(tree.path.join("c.txt").exists(), "the base's file came in");
    assert!(matches!(
        merge_target(&repos, &tree),
        OpResult::Merged { head: ref again, moved: false, .. } if *again == head
    ));
    let contains = TargetState::BranchContains {
        branch: "order/o-1".into(),
        other: main_tip.clone(),
    };
    let merge = Action::Commit {
        branch: "order/o-1".into(),
        parent: String::new(),
    };
    assert!(matches!(
        verify(&repos, &root, &OrderId("o-1".into()), &merge, &contains).unwrap(),
        Some(OpResult::Merged { head: ref tip, ref base, moved: true, .. }) if *tip == head && *base == main_tip
    ));
}

#[test]
fn a_conflicting_base_is_undone_and_names_its_files() {
    let (_scratch, root, repos) = repository("conflict");
    let (tree, _, _) = committed(&repos, &root, &OrderId("o-1".into()), "a.txt", "from the order\n");
    commit_in_main(&root, "a.txt", "from main\n");
    assert_eq!(
        merge_target(&repos, &tree),
        OpResult::Conflict {
            paths: vec!["a.txt".into()]
        }
    );
    let copy = open_in(&repos, &tree.path).unwrap();
    assert!(copy.operation().unwrap().is_none(), "the merge was aborted");
    assert_eq!(
        std::fs::read_to_string(tree.path.join("a.txt")).unwrap(),
        "from the order\n"
    );
    let gone = ThreadTree {
        path: PathBuf::from("/no/such/worktree"),
        ..tree
    };
    assert!(matches!(merge_target(&repos, &gone), OpResult::Failed { .. }));
}

#[test]
fn a_take_over_waits_for_a_clean_base_and_the_accepted_commit_then_merges_it() {
    let (_scratch, root, repos) = repository("take-over");
    let order = OrderId("o-1".into());
    let (tree, parent, made) = committed(&repos, &root, &order, "b.txt", "b\n");
    assert_eq!(take_over(&repos, &tree, "not a commit"), stopped(Stopped::NotACommit));
    assert_eq!(take_over(&repos, &tree, &parent), stopped(Stopped::BranchMoved));
    std::fs::write(root.join("a.txt"), "changed by the user\n").unwrap();
    assert_eq!(
        take_over(&repos, &tree, &made),
        OpResult::Blocked {
            blocker: TakeOverBlocker::Dirty
        }
    );
    raw(&root, &["checkout", "--quiet", "--", "a.txt"]);
    raw(&root, &["checkout", "--quiet", "-b", "side"]);
    assert_eq!(
        take_over(&repos, &tree, &made),
        OpResult::Blocked {
            blocker: TakeOverBlocker::OtherBranch("side".into())
        }
    );
    let action = take_over_action(&made);
    assert_eq!(
        verify(
            &repos,
            &root,
            &order,
            &action,
            &action.target(&OperationId("op-3".into()))
        )
        .unwrap(),
        None,
        "main does not hold the order yet"
    );
    raw(&root, &["checkout", "--quiet", "main"]);
    let OpResult::TakenOver { commit: merged } = take_over(&repos, &tree, &made) else {
        panic!("a take-over");
    };
    assert!(root.join("b.txt").exists(), "the order's file is in the working copy");
    assert_eq!(
        verify(
            &repos,
            &root,
            &order,
            &action,
            &action.target(&OperationId("op-3".into()))
        )
        .unwrap(),
        Some(OpResult::TakenOver { commit: merged })
    );
    let nowhere = TargetState::BranchContains {
        branch: "nope".into(),
        other: made.clone(),
    };
    assert_eq!(verify(&repos, &root, &order, &action, &nowhere).unwrap(), None);
    let unknown = TargetState::BranchContains {
        branch: "main".into(),
        other: "refs/heads/nope".into(),
    };
    assert_eq!(verify(&repos, &root, &order, &action, &unknown).unwrap(), None);
}

#[test]
fn checkpoints_without_any_count_as_removed_and_publishing_is_not_the_repositorys_to_tell() {
    let (_scratch, root, repos) = repository("checkpoints");
    let order = OrderId("o-1".into());
    let (tree, _, made) = committed(&repos, &root, &order, "b.txt", "b\n");
    let names = vec!["t-1".to_string(), "not a name".to_string()];
    assert_eq!(remove_checkpoints(&repos, Some(&tree.path), &names), OpResult::Removed);
    assert_eq!(remove_checkpoints(&repos, None, &names), OpResult::Removed);
    let action = take_over_action(&made);
    let gone = TargetState::CheckpointsGone { threads: names };
    assert_eq!(
        verify(&repos, &root, &order, &action, &gone).unwrap(),
        Some(OpResult::Removed)
    );
    let remote = TargetState::RemoteBranchAt {
        branch: "order/o-1".into(),
        commit: made,
    };
    assert!(matches!(
        verify(&repos, &root, &order, &action, &remote),
        Err(ide_git::Error::Unexpected { .. })
    ));
}

#[test]
fn the_reviewer_reads_the_diff_and_the_messages_without_the_operation_trailer() {
    let (_scratch, root, repos) = repository("review");
    let (tree, parent, made) = committed(&repos, &root, &OrderId("o-1".into()), "b.txt", "from the builder\n");
    let copy = open_in(&repos, &tree.path).unwrap();
    let (diff, messages) = review_input(&copy, &parent, &made).unwrap();
    assert!(diff.contains("+from the builder"), "{diff}");
    assert!(messages.starts_with("Turn 1"), "{messages}");
    assert!(!messages.contains(OPERATION_TRAILER), "{messages}");
    assert!(same_diff(&copy, (&parent, &made), (&parent, &made)).unwrap());
    assert!(!same_diff(&copy, (&parent, &made), (&made, &made)).unwrap());
    assert!(matches!(
        failed(&ide_git::Error::NothingToCommit),
        OpResult::Failed { .. }
    ));
}

#[test]
fn a_commit_waits_for_a_lock_another_git_holds() {
    let (_scratch, root, repos) = repository("held-lock");
    let order = OrderId("o-1".into());
    let tree = make_worktree(&repos, &root, &order, "order/o-1", &tip(&repos), "main").unwrap();
    let copy = open_in(&repos, &tree.path).unwrap();
    let parent = copy.head().unwrap().unwrap().to_string();
    std::fs::write(tree.path.join("b.txt"), "b\n").unwrap();
    let lock = copy.git_dir().join("index.lock");
    std::fs::write(&lock, "").unwrap();
    let op = OperationId("op-1".into());
    let failed = commit(&copy, "order/o-1", &op, "Add b", &parent);
    let fault = |result: &OpResult| match result {
        OpResult::Failed { fault } => Some(fault.clone()),
        _ => None,
    };
    let held = fault(&failed).expect("git refuses while the lock is held");
    assert!(held.transient(), "{held:?}");
    assert!(
        held.detail().contains("index.lock"),
        "the log keeps git's own words: {held:?}"
    );
    let done = crate::retry::patiently(
        |again| {
            if again {
                let _ = std::fs::remove_file(&lock);
            }
            commit(&copy, "order/o-1", &op, "Add b", &parent)
        },
        fault,
    );
    assert!(matches!(done, OpResult::Committed { .. }), "{done:?}");
}
