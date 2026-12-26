//! The orchestrator's git past the commit: the order's base merged into its worktree with and without conflicts, the
//! take-over with what refuses it (B45a), the checks a restart makes for them (C66), the reviewer's input and the
//! refusals of a worktree that cannot be made.

use ide_factory::ids::Revision;

use super::*;

/// The worktree of `order` on `order/<order>` from `main`, with `file` written and committed there; the parent and
/// the commit.
fn committed(
    repos: &Repos,
    root: &Path,
    order: &OrderId,
    file: &str,
    text: &str,
) -> (ThreadTree, CommitHash, CommitHash) {
    let tree = worktree(repos, root, order);
    std::fs::write(tree.path.join(file), text).unwrap();
    let copy = open_in(repos, &tree.path).unwrap();
    let parent = at(&copy);
    let op = OperationId("op-1".into());
    let OpResult::Committed { commit: made, .. } = commit(&copy, &order.branch(), &op, "Turn 1", &parent) else {
        panic!("a commit");
    };
    (tree, parent, made)
}

fn commit_in_main(root: &Path, file: &str, text: &str) {
    std::fs::write(root.join(file), text).unwrap();
    raw(root, &["add", "."]);
    raw(root, &["commit", "--quiet", "-m", "on main"]);
}

fn take_over_action(head: &CommitHash) -> Action {
    Action::TakeOver {
        target: main_branch(),
        head: head.clone(),
        expected: CommitHash::new("0"),
    }
}

#[test]
fn a_worktree_is_not_made_from_a_missing_base_nor_on_a_branch_another_has() {
    let (_scratch, root, repos) = repository("refused-tree");
    let make = |order: &str, branch: &BranchName, target: &str| {
        let order = OrderId(order.into());
        make_worktree(&repos, &root, &order, branch, &at(&repos), &BranchName::new(target))
    };
    let missing = make("o-1", &OrderId("o-1".into()).branch(), "nope");
    assert_eq!(
        missing.map(|t| t.branch),
        Err(Box::new(stopped(Stopped::NoBranch("nope".into()))))
    );
    let taken = make("o-2", &BranchName::new("custom"), "main");
    assert_eq!(
        taken.map(|t| t.branch),
        Err(Box::new(stopped(Stopped::BranchTaken("custom".into()))))
    );
    assert!(tree_of(&root, &OrderId("o-9".into())).unwrap().is_none());
}

#[test]
fn a_commit_without_changes_is_nothing_to_commit() {
    let (_scratch, root, repos) = repository("nothing");
    let order = OrderId("o-1".into());
    let (tree, _, made) = committed(&repos, &root, &order, "b.txt", "b\n");
    let copy = open_in(&repos, &tree.path).unwrap();
    let op = OperationId("op-2".into());
    assert_eq!(
        commit(&copy, &order.branch(), &op, "Turn 2", &made),
        OpResult::NothingToCommit
    );
}

#[test]
fn the_base_merges_into_the_order_once_and_then_finds_it_up_to_date() {
    let (_scratch, root, repos) = repository("merge");
    let (tree, _, made) = committed(&repos, &root, &OrderId("o-1".into()), "b.txt", "b\n");
    commit_in_main(&root, "c.txt", "c\n");
    let main_tip = at(&repos);
    assert_eq!(
        take_over(&repos, &tree, &made, &main_branch()),
        OpResult::TargetMoved,
        "the base has commits the order lacks"
    );
    let OpResult::Merged { head, base, moved, .. } = merge_target(&repos, &tree, &main_branch()) else {
        panic!("a merge");
    };
    assert_eq!((&base, moved), (&main_tip, true));
    assert!(tree.path.join("c.txt").exists(), "the base's file came in");
    assert!(matches!(
        merge_target(&repos, &tree, &main_branch()),
        OpResult::Merged { head: ref again, moved: false, .. } if *again == head
    ));
    let order = OrderId("o-1".into());
    let contains = TargetState::BranchContains {
        branch: order.branch(),
        other: Revision::from(main_tip.clone()),
    };
    assert!(matches!(
        verify(&repos, &root, &order, &any_action(&order), &contains).unwrap(),
        Some(OpResult::Merged { head: ref tip, ref base, moved: true, .. }) if *tip == head && *base == main_tip
    ));
}

#[test]
fn a_conflicting_base_is_undone_and_names_its_files() {
    let (_scratch, root, repos) = repository("conflict");
    let (tree, _, _) = committed(&repos, &root, &OrderId("o-1".into()), "a.txt", "from the order\n");
    commit_in_main(&root, "a.txt", "from main\n");
    assert_eq!(
        merge_target(&repos, &tree, &main_branch()),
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
    assert!(matches!(
        merge_target(&repos, &gone, &main_branch()),
        OpResult::Failed { .. }
    ));
}

#[test]
fn a_take_over_waits_for_a_clean_base_and_the_accepted_commit_then_merges_it() {
    let (_scratch, root, repos) = repository("take-over");
    let order = OrderId("o-1".into());
    let (tree, parent, made) = committed(&repos, &root, &order, "b.txt", "b\n");
    assert_eq!(
        take_over(&repos, &tree, &CommitHash::new("not a commit"), &main_branch()),
        stopped(Stopped::NotACommit)
    );
    assert_eq!(
        take_over(&repos, &tree, &parent, &main_branch()),
        stopped(Stopped::BranchMoved)
    );
    std::fs::write(root.join("a.txt"), "changed by the user\n").unwrap();
    assert_eq!(
        take_over(&repos, &tree, &made, &main_branch()),
        OpResult::Blocked {
            blocker: TakeOverBlocker::Dirty
        }
    );
    raw(&root, &["checkout", "--quiet", "--", "a.txt"]);
    raw(&root, &["checkout", "--quiet", "-b", "side"]);
    assert_eq!(
        take_over(&repos, &tree, &made, &main_branch()),
        OpResult::Blocked {
            blocker: TakeOverBlocker::OtherBranch(Some(BranchName::new("side")))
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
    let OpResult::TakenOver { commit: merged } = take_over(&repos, &tree, &made, &main_branch()) else {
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
        branch: BranchName::new("nope"),
        other: Revision::from(made.clone()),
    };
    assert_eq!(verify(&repos, &root, &order, &action, &nowhere).unwrap(), None);
    let unknown = TargetState::BranchContains {
        branch: main_branch(),
        other: Revision::new("refs/heads/nope"),
    };
    assert_eq!(verify(&repos, &root, &order, &action, &unknown).unwrap(), None);
}

#[test]
fn checkpoints_without_any_count_as_removed_and_publishing_is_not_the_repositorys_to_tell() {
    let (_scratch, root, repos) = repository("checkpoints");
    let order = OrderId("o-1".into());
    let (tree, _, made) = committed(&repos, &root, &order, "b.txt", "b\n");
    let names = vec![order.checkpoint_thread(ide_factory::Role::Builder)];
    assert_eq!(remove_checkpoints(&repos, Some(&tree.path), &names), OpResult::Removed);
    assert_eq!(remove_checkpoints(&repos, None, &names), OpResult::Removed);
    let nameless = [CheckpointThreadName::new("not a name")];
    assert!(matches!(
        remove_checkpoints(&repos, None, &nameless),
        OpResult::Failed { .. }
    ));
    let action = take_over_action(&made);
    let gone = TargetState::CheckpointsGone { threads: names };
    assert_eq!(
        verify(&repos, &root, &order, &action, &gone).unwrap(),
        Some(OpResult::Removed)
    );
    let remote = TargetState::RemoteBranchAt {
        branch: order.branch(),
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
    let ReviewInput {
        diff,
        commits: messages,
    } = review_input(&copy, &parent, &made).unwrap();
    assert!(diff.contains("+from the builder"), "{diff}");
    assert!(messages.starts_with("Turn 1"), "{messages}");
    assert!(!messages.contains(OPERATION_TRAILER), "{messages}");
    let span = |base: &CommitHash| Span {
        base: base.clone(),
        head: made.clone(),
    };
    assert!(same_diff(&copy, &span(&parent), &span(&parent)).unwrap());
    assert!(!same_diff(&copy, &span(&parent), &span(&made)).unwrap());
    assert!(matches!(
        failed(&ide_git::Error::NothingToCommit),
        OpResult::Failed { .. }
    ));
}

#[test]
fn a_commit_waits_for_a_lock_another_git_holds() {
    let (_scratch, root, repos) = repository("held-lock");
    let order = OrderId("o-1".into());
    let tree = worktree(&repos, &root, &order);
    let copy = open_in(&repos, &tree.path).unwrap();
    let parent = at(&copy);
    std::fs::write(tree.path.join("b.txt"), "b\n").unwrap();
    let lock = copy.git_dir().join("index.lock");
    std::fs::write(&lock, "").unwrap();
    let op = OperationId("op-1".into());
    let failed = commit(&copy, &order.branch(), &op, "Add b", &parent);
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
            commit(&copy, &order.branch(), &op, "Add b", &parent)
        },
        fault,
    );
    assert!(matches!(done, OpResult::Committed { .. }), "{done:?}");
}

#[test]
fn a_commit_the_user_made_in_the_worktree_becomes_part_of_the_order() {
    let (_scratch, root, repos) = repository("by-hand");
    let order = OrderId("o-1".into());
    let tree = worktree(&repos, &root, &order);
    let copy = open_in(&repos, &tree.path).unwrap();
    let parent = at(&copy);
    std::fs::write(tree.path.join("b.txt"), "by hand\n").unwrap();
    raw(&tree.path, &["add", "."]);
    raw(&tree.path, &["commit", "--quiet", "-m", "by hand"]);
    let op = OperationId("op-1".into());
    let OpResult::Committed { commit: made, .. } = commit(&copy, &order.branch(), &op, "Turn 1", &parent) else {
        panic!("the user's commit is not taken in");
    };
    let changed = diff_names(&copy, &parent, &made).unwrap();
    assert_eq!(changed.len(), 1);
}

#[test]
fn a_restart_finds_the_commit_on_top_of_the_users_and_names_the_base_of_an_older_worktree() {
    let (_scratch, root, repos) = repository("by-hand-older");
    let frozen = at(&repos);
    commit_in_main(&root, "later.txt", "taken over meanwhile\n");
    let (tip, order) = (at(&repos), OrderId("o-1".into()));
    let tree = worktree(&repos, &root, &order);
    let copy = open_in(&repos, &tree.path).unwrap();
    std::fs::write(tree.path.join("b.txt"), "by hand\n").unwrap();
    raw(&tree.path, &["add", "."]);
    raw(&tree.path, &["commit", "--quiet", "-m", "by hand"]);
    std::fs::write(tree.path.join("c.txt"), "not committed\n").unwrap();
    let op = OperationId("op-1".into());
    let made = commit_turn(&copy, Some(&tree), &order.branch(), &op, "Turn 1", &frozen);
    let OpResult::Committed { commit: head, base, .. } = &made else {
        panic!("a commit: {made:?}");
    };
    assert_eq!(base.as_ref(), Some(&tip));
    assert_eq!(diff_names(&repos, &tip, head).unwrap().len(), 2);
    let action = Action::Commit {
        branch: order.branch(),
        parent: frozen.clone(),
    };
    let found = verify(&repos, &root, &order, &action, &action.target(&op)).unwrap();
    assert_eq!(found.as_ref(), Some(&made));
    let range = |head: &CommitHash| own_range(&repos, &root, &order, &ScanRange::Pending { head: head.clone() });
    assert_eq!(range(&frozen).unwrap(), ScanRange::Pending { head: tip });
    assert_eq!(range(head).unwrap(), ScanRange::Pending { head: head.clone() });
}

#[test]
fn a_head_that_left_the_orders_branch_or_its_known_commit_is_refused() {
    let (_scratch, root, repos) = repository("left-branch");
    let order = OrderId("o-1".into());
    let (tree, _, made) = committed(&repos, &root, &order, "b.txt", "b\n");
    let copy = open_in(&repos, &tree.path).unwrap();
    let op = OperationId("op-2".into());
    let again = || commit(&copy, &order.branch(), &op, "Turn 2", &made);
    let on_top = &["commit", "--quiet", "--allow-empty", "-m", "elsewhere"];
    for leave in [
        &["checkout", "--quiet", "--detach"][..],
        &["checkout", "--quiet", "-b", "other"],
    ] {
        raw(&tree.path, leave);
        raw(&tree.path, on_top);
        assert_eq!(again(), stopped(Stopped::OtherCommit), "{leave:?}");
        raw(&tree.path, &["checkout", "--quiet", "order/o-1"]);
    }
    raw(&tree.path, &["commit", "--quiet", "--amend", "-m", "rewritten"]);
    assert_eq!(again(), stopped(Stopped::OtherCommit), "the known commit is gone");
}

#[test]
fn a_target_the_builder_merged_by_hand_becomes_the_base_of_the_order() {
    let (_scratch, root, repos) = repository("resolved");
    let order = OrderId("o-1".into());
    let (tree, _, made) = committed(&repos, &root, &order, "a.txt", "from the order\n");
    commit_in_main(&root, "a.txt", "from main\n");
    commit_in_main(&root, "docs.txt", "from main\n");
    let conflict = merge_target(&repos, &tree, &main_branch());
    assert!(matches!(conflict, OpResult::Conflict { .. }), "{conflict:?}");
    raw(&tree.path, &["merge", "--quiet", "--no-commit", "-X", "ours", "main"]);
    let copy = open_in(&repos, &tree.path).unwrap();
    let op = OperationId("op-2".into());
    let resolved = commit(&copy, &order.branch(), &op, "Turn 2", &made);
    let OpResult::Committed { commit: head, .. } = &resolved else {
        panic!("the merge is committed: {resolved:?}");
    };
    let merged = merge_target(&repos, &tree, &main_branch());
    let OpResult::Merged { head: same, base, .. } = &merged else {
        panic!("the target is in: {merged:?}");
    };
    assert_eq!((same, base), (head, &at(&repos)));
    let names = diff_names(&repos, base, head).unwrap();
    assert_eq!(names.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), ["a.txt"]);
}
