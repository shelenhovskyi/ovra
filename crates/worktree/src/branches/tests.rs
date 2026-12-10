use ovra_services::path::RelPath;
use ovra_services::protocol::ErrorCode;
use ovra_services::{MergeOutcome, Resolve, Worktrees};

use crate::GitWorktrees;
use crate::tests::{BRANCH, Repo, git, put, read};

/// A repository on `main` with branches `dev` and `feature` that both
/// changed `a.txt`, on its first line (`clash`) or on lines apart.
fn branches(clash: bool) -> Repo {
    let repo = Repo::new(&[("a.txt", "1\n2\n3\n4\n5\n6\n"), ("b.txt", "b\n")]);
    let root = &repo.root;
    git(root, &["branch", "dev"]);
    git(root, &["checkout", "-q", "-b", "feature"]);
    put(root, "a.txt", "feature\n2\n3\n4\n5\n6\n");
    put(root, "f.txt", "f\n");
    git(root, &["add", "--all"]);
    git(root, &["commit", "-q", "-m", "feature"]);
    git(root, &["checkout", "-q", "dev"]);
    let dev = match clash {
        true => "dev\n2\n3\n4\n5\n6\n",
        false => "1\n2\n3\n4\n5\ndev\n",
    };
    put(root, "a.txt", dev);
    git(root, &["commit", "-q", "-am", "dev"]);
    git(root, &["checkout", "-q", "main"]);
    repo
}

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    r.unwrap_or_else(|e| panic!("{e:?}"))
}

#[tokio::test]
async fn a_clean_merge_is_a_merge_commit_and_moves_a_branch_not_checked_out() {
    let repo = branches(false);
    let root = &repo.root;
    let w = GitWorktrees::new();
    let dev = git(root, &["rev-parse", "dev"]);
    let feature = git(root, &["rev-parse", "feature"]);
    let merged = w.merge_branches(
        root.clone(),
        "dev".into(),
        "feature".into(),
        "Merge it".into(),
    );
    let merged = ok(merged.await);
    assert_eq!((&merged.into, &merged.from), (&dev, &feature));
    let MergeOutcome::Commit(commit) = merged.outcome else {
        panic!("{merged:?}");
    };
    assert_eq!(
        git(root, &["log", "-1", "--format=%P|%an|%s", &commit]),
        format!("{dev} {feature}|Test|Merge it")
    );
    // Nothing moved yet; then dev, and only dev.
    assert_eq!(git(root, &["rev-parse", "dev"]), dev);
    ok(
        w.advance(root.clone(), "dev".into(), dev.clone(), commit.clone())
            .await,
    );
    assert_eq!(git(root, &["rev-parse", "dev"]), commit);
    assert_eq!(
        git(root, &["show", "dev:a.txt"]),
        "feature\n2\n3\n4\n5\ndev"
    );
    assert_eq!(read(root, "a.txt").as_deref(), Some("1\n2\n3\n4\n5\n6\n"));
    // Moved meanwhile: nothing changes.
    let again = w
        .advance(root.clone(), "dev".into(), dev, commit.clone())
        .await;
    assert_eq!(again.map_err(|e| e.code), Err(ErrorCode::Conflict));

    // Merged already.
    let merged = w.merge_branches(root.clone(), "dev".into(), "feature".into(), "x".into());
    assert_eq!(ok(merged.await).outcome, MergeOutcome::UpToDate);
    let none = w.merge_branches(root.clone(), "dev".into(), "nope".into(), "x".into());
    assert_eq!(none.await.map_err(|e| e.code), Err(ErrorCode::NotFound));
}

#[tokio::test]
async fn the_checked_out_branch_moves_with_the_persons_files_or_not_at_all() {
    let repo = branches(false);
    let root = &repo.root;
    let w = GitWorktrees::new();
    git(root, &["checkout", "-q", "dev"]);
    let dev = git(root, &["rev-parse", "dev"]);
    let merged = w.merge_branches(root.clone(), "dev".into(), "feature".into(), "Merge".into());
    let MergeOutcome::Commit(commit) = ok(merged.await).outcome else {
        panic!("no commit");
    };
    // The person's own change to the file the merge changes: refused.
    put(root, "a.txt", "mine\n");
    let refused = w.advance(root.clone(), "dev".into(), dev.clone(), commit.clone());
    assert_eq!(refused.await.map_err(|e| e.code), Err(ErrorCode::Conflict));
    assert_eq!(git(root, &["rev-parse", "dev"]), dev);
    assert_eq!(read(root, "a.txt").as_deref(), Some("mine\n"));
    // To another file: kept, and the merge comes in.
    git(root, &["checkout", "-q", "--", "a.txt"]);
    put(root, "b.txt", "mine\n");
    ok(w.advance(root.clone(), "dev".into(), dev, commit.clone())
        .await);
    assert_eq!(git(root, &["rev-parse", "HEAD"]), commit);
    assert_eq!(read(root, "b.txt").as_deref(), Some("mine\n"));
    assert_eq!(read(root, "f.txt").as_deref(), Some("f\n"));
    assert_eq!(git(root, &["status", "--porcelain"]), "M b.txt");
}

#[tokio::test]
async fn conflicts_resolved_in_a_worktree_make_the_merge_commit() {
    let repo = branches(true);
    let root = &repo.root;
    let w = GitWorktrees::new();
    let (_, wt) = repo.worker(&w).await;
    let merged = w.merge_branches(root.clone(), "dev".into(), "feature".into(), "Merge".into());
    let merged = ok(merged.await);
    let MergeOutcome::Conflicts {
        tree,
        conflicts,
        whole,
    } = merged.outcome
    else {
        panic!("{merged:?}");
    };
    assert_eq!(
        (conflicts.as_slice(), whole.len()),
        (["a.txt".to_owned()].as_slice(), 0)
    );
    let paths = vec![ok(RelPath::parse("a.txt"))];
    // The core writes the marked files into the worker's worktree.
    ok(w.take(tree.clone(), wt.clone(), paths.clone()).await);
    let marked = read(&wt, "a.txt").unwrap_or_default();
    assert!(marked.starts_with("<<<<<<<"), "{marked}");
    let resolve = |resolved: String| Resolve {
        tree: tree.clone(),
        resolved,
        paths: paths.clone(),
        parents: vec![merged.into.clone(), merged.from.clone()],
        message: "Merge feature into dev".into(),
    };
    let snapshot = ok(w.snapshot(wt.clone()).await);
    let refused = w.commit_resolved(root.clone(), resolve(snapshot)).await;
    assert_eq!(refused.map_err(|e| e.code), Err(ErrorCode::Conflict));

    // A link made in place of the file never reaches the person's folder.
    #[cfg(unix)]
    {
        let _ = std::fs::remove_file(wt.join("a.txt"));
        ok(std::os::unix::fs::symlink("/etc/hosts", wt.join("a.txt")));
        let snapshot = ok(w.snapshot(wt.clone()).await);
        let refused = w.commit_resolved(root.clone(), resolve(snapshot)).await;
        assert_eq!(refused.map_err(|e| e.code), Err(ErrorCode::Conflict));
        ok(std::fs::remove_file(wt.join("a.txt")));
    }
    put(&wt, "a.txt", "dev and feature\n2\n3\n4\n5\n6\n");
    // A name that would end an index record is never committed. Windows
    // refuses it already as a path.
    match RelPath::parse("a.txt\nb.txt") {
        Ok(name) => {
            let snapshot = ok(w.snapshot(wt.clone()).await);
            let mut bad = resolve(snapshot);
            bad.paths = vec![name];
            let refused = w.commit_resolved(root.clone(), bad).await;
            assert_eq!(refused.map_err(|e| e.code), Err(ErrorCode::Conflict));
        }
        // Windows refuses the name as a path; elsewhere that is a bug.
        Err(e) => {
            #[cfg(not(windows))]
            panic!("{e:?}");
            #[cfg(windows)]
            drop(e);
        }
    }
    // A resolution never makes a file runnable.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let runnable = std::fs::Permissions::from_mode(0o755);
        ok(std::fs::set_permissions(wt.join("a.txt"), runnable));
    }
    let snapshot = ok(w.snapshot(wt.clone()).await);
    let commit = ok(w.commit_resolved(root.clone(), resolve(snapshot)).await);
    let listed = git(root, &["ls-tree", &commit, "a.txt"]);
    assert!(listed.starts_with("100644 "), "{listed}");
    let show = |what: &str| git(root, &["show", &format!("{commit}:{what}")]);
    assert_eq!(
        (show("a.txt"), show("f.txt"), show("b.txt")),
        (
            "dev and feature\n2\n3\n4\n5\n6".into(),
            "f".into(),
            "b".into()
        )
    );
    assert_eq!(
        git(root, &["log", "-1", "--format=%P", &commit]),
        format!("{} {}", merged.into, merged.from)
    );
    // The worker's own branch is checked out in its worktree: never moved.
    let head = git(root, &["rev-parse", BRANCH]);
    let refused = w
        .advance(root.clone(), BRANCH.into(), head.clone(), head)
        .await;
    let refused = refused.map_err(|e| (e.code, e.message.contains("checked out in")));
    assert_eq!(refused, Err((ErrorCode::Conflict, true)));
}

#[tokio::test]
async fn a_project_below_its_repositorys_top_merges_nothing() {
    let repo = branches(false);
    let sub = repo.root.join("sub");
    ok(std::fs::create_dir_all(&sub));
    let w = GitWorktrees::new();
    let merged = w.merge_branches(sub, "dev".into(), "feature".into(), "Merge".into());
    assert_eq!(
        merged.await.map_err(|e| e.code).err(),
        Some(ErrorCode::Conflict)
    );
}
