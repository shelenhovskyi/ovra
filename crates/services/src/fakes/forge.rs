//! [`MemoryForge`]: a remote and its pull requests as maps.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use super::{lock, not_found};
use crate::protocol::pr::{
    ForgeKind, GhStatus, Issue, IssueSummary, MergeMethod, Merged, PrCheck, PrComment, PrDraft,
    PrInfo, PrMerge, PrState, PrStatus, RepoFacts,
};
use crate::protocol::projects::{CloneId, CloneStage, ProjectsEvent};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::{BoxFuture, CloneCancel, EventSink, Forge, MyPull, Result};

/// Records every call. Branches are `(remote, branch)` to commit; `push`
/// moves one only from where the caller expects it. `create` opens pull
/// requests 1, 2, ... as open with no checks; tests change `pulls` to move
/// them on. The remote's repository is [`MemoryForge::REPO`]; `view` and
/// `failed_log` find nothing in another.
#[derive(Debug)]
pub struct MemoryForge {
    /// What `status` answers; signed in to `github.com` as `octo` at first.
    pub gh: Mutex<GhStatus>,
    /// `(root, remote)` of every `status` call.
    pub asked: Mutex<Vec<(PathBuf, String)>>,
    pub branches: Mutex<BTreeMap<(String, String), String>>,
    /// `(remote, commit, branch)` of every push that went through.
    pub pushed: Mutex<Vec<(String, String, String)>>,
    pub created: Mutex<Vec<PrDraft>>,
    /// By number.
    pub pulls: Mutex<BTreeMap<u64, PrStatus>>,
    /// Failed logs by workflow run.
    pub logs: Mutex<BTreeMap<u64, String>>,
    /// The remote's open issues, newest first.
    pub issues: Mutex<Vec<Issue>>,
    /// Labels by issue number.
    pub labels: Mutex<BTreeMap<u64, Vec<String>>>,
    /// While set, `issues` and `my_pulls` fail, as when GitHub is down.
    pub refuse_reads: Mutex<bool>,
    /// While set, `create` fails (`Unavailable`), as when GitHub is down.
    pub refuse_create: Mutex<bool>,
    /// While set, `create` opens the pull request but fails, as when
    /// `gh pr create` timed out after GitHub made it.
    pub lose_create: Mutex<bool>,
    /// `(url, dest)` of every clone that went through. A clone touches no
    /// disk: the destinations taken are the ones listed here.
    pub cloned: Mutex<Vec<(String, PathBuf)>>,
    /// While set, a clone reports receiving at 50 % and waits to be
    /// cancelled.
    pub hold_clones: Mutex<bool>,
    /// What the next clones fail with, as when git cannot sign in.
    pub refuse_clone: Mutex<Option<ProtocolError>>,
    /// Commit messages by commit, for `message`.
    pub messages: Mutex<BTreeMap<String, String>>,
    /// What `repo` answers for [`MemoryForge::REPO`]: private, squash
    /// and merge, auto-merge, branches kept, the person may push.
    pub facts: Mutex<RepoFacts>,
    /// Pull requests turned ready, in order.
    pub readied: Mutex<Vec<u64>>,
    /// `(number, merge)` of every merge that went through.
    pub merges: Mutex<Vec<(u64, PrMerge)>>,
    /// Comments by pull request number.
    pub comments: Mutex<BTreeMap<u64, Vec<PrComment>>>,
    /// `(number, comment, body)` of every reply posted.
    pub replies: Mutex<Vec<(u64, String, String)>>,
    /// Numbers of the pull requests whose queued merge was turned off.
    pub cancelled: Mutex<Vec<u64>>,
    /// While set, each `view` waits for a permit of it first: a test
    /// lets work happen while a status read is out.
    pub hold_views: Mutex<Option<std::sync::Arc<tokio::sync::Semaphore>>>,
    /// The same for each `merge`, before the server acts.
    pub hold_merges: Mutex<Option<std::sync::Arc<tokio::sync::Semaphore>>>,
    /// While set, `fetch` and `push` fail (`Offline`), as with no network.
    pub offline: Mutex<bool>,
    /// While set, each `push` waits for a permit of it first.
    pub hold_pushes: Mutex<Option<std::sync::Arc<tokio::sync::Semaphore>>>,
    /// The same for each `reply`, before it is posted.
    pub hold_replies: Mutex<Option<std::sync::Arc<tokio::sync::Semaphore>>>,
}

impl Default for MemoryForge {
    fn default() -> Self {
        Self {
            gh: Mutex::new(GhStatus {
                kind: ForgeKind::Github,
                installed: true,
                version: Some("2.60.0".into()),
                host: Some("github.com".into()),
                repo: Some(Self::REPO.into()),
                login: Some("octo".into()),
                signed_in: true,
            }),
            asked: Mutex::default(),
            branches: Mutex::default(),
            pushed: Mutex::default(),
            created: Mutex::default(),
            pulls: Mutex::default(),
            logs: Mutex::default(),
            issues: Mutex::default(),
            labels: Mutex::default(),
            refuse_reads: Mutex::default(),
            refuse_create: Mutex::default(),
            lose_create: Mutex::default(),
            cloned: Mutex::default(),
            hold_clones: Mutex::default(),
            refuse_clone: Mutex::default(),
            messages: Mutex::default(),
            facts: Mutex::new(RepoFacts {
                private: true,
                methods: vec![MergeMethod::Squash, MergeMethod::Merge],
                auto_merge: true,
                deletes_branch: false,
                can_push: true,
            }),
            readied: Mutex::default(),
            merges: Mutex::default(),
            comments: Mutex::default(),
            replies: Mutex::default(),
            cancelled: Mutex::default(),
            hold_views: Mutex::default(),
            hold_merges: Mutex::default(),
            offline: Mutex::default(),
            hold_pushes: Mutex::default(),
            hold_replies: Mutex::default(),
        }
    }
}

impl MemoryForge {
    /// What a call that cannot reach `remote` fails with.
    fn no_network(&self, remote: &str) -> ProtocolError {
        ProtocolError::new(
            ErrorCode::Offline,
            format!("git push failed: fatal: unable to access {remote}: Could not resolve host"),
        )
    }

    pub const REPO: &str = "github.com/o/r";

    /// The open pull request from `remote`'s `branch`.
    fn open_from(&self, remote: &str, branch: &str) -> Option<PrInfo> {
        let created = lock(&self.created);
        let pulls = lock(&self.pulls);
        let numbers = (1..).zip(created.iter());
        let mut from = numbers.filter(|(_, d)| d.remote == remote && d.branch == branch);
        from.find_map(|(number, _)| {
            let pull = pulls.get(&number).filter(|p| p.state == PrState::Open)?;
            Some(PrInfo {
                number,
                url: pull.url.clone(),
                repo: Self::REPO.to_owned(),
            })
        })
    }
}

impl MemoryForge {
    /// What the server does with `merge` of pull request `number`.
    fn merged(&self, repo: &str, number: u64, merge: PrMerge) -> Result<Merged> {
        let mut outcome = Err(not_found(format!("pull request {number}")));
        let _ = self.with_pull(repo, number, |pull| {
            outcome = if pull.head != merge.head {
                Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    format!("pull request {number} moved to {}", pull.head),
                ))
            } else if pull.state != PrState::Open {
                Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    format!("pull request {number} is not open"),
                ))
            } else if merge.auto && any_failed(&pull.checks) {
                // GitHub refuses auto-merge while a check fails.
                Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    "checks are not passing",
                ))
            } else if merge.auto && !all_passed(&pull.checks) {
                Ok(Merged::Queued)
            } else {
                pull.state = PrState::Merged;
                Ok(Merged::Now)
            };
        });
        if outcome.is_ok() {
            lock(&self.merges).push((number, merge));
        }
        outcome
    }
}

impl MemoryForge {
    /// Changes pull request `number` of `repo`, if it is there.
    fn with_pull(&self, repo: &str, number: u64, change: impl FnOnce(&mut PrStatus)) -> Result<()> {
        let mut pulls = lock(&self.pulls);
        match pulls.get_mut(&number).filter(|_| repo == Self::REPO) {
            Some(pull) => {
                change(pull);
                Ok(())
            }
            None => Err(not_found(format!("pull request {number}"))),
        }
    }
}

fn any_failed(checks: &[PrCheck]) -> bool {
    use crate::protocol::pr::CheckState;
    checks.iter().any(|c| c.state == CheckState::Failed)
}

fn all_passed(checks: &[PrCheck]) -> bool {
    use crate::protocol::pr::CheckState;
    checks
        .iter()
        .all(|c| matches!(c.state, CheckState::Passed | CheckState::Skipped))
}

/// Answers only for [`MemoryForge::REPO`].
trait FilterRepo {
    fn filter_repo(self, repo: &str) -> Self;
}

impl<T> FilterRepo for Result<T> {
    fn filter_repo(self, repo: &str) -> Self {
        if repo == MemoryForge::REPO {
            self
        } else {
            Err(not_found(repo))
        }
    }
}

impl Forge for MemoryForge {
    fn status(&self, root: PathBuf, remote: String) -> BoxFuture<'_, Result<GhStatus>> {
        lock(&self.asked).push((root, remote));
        let gh = lock(&self.gh).clone();
        Box::pin(async move { Ok(gh) })
    }

    fn fetch(&self, _: PathBuf, remote: String, branch: String) -> BoxFuture<'_, Result<String>> {
        if *lock(&self.offline) {
            return Box::pin(async move { Err(self.no_network(&remote)) });
        }
        let found = lock(&self.branches)
            .get(&(remote.clone(), branch.clone()))
            .cloned();
        Box::pin(async move { found.ok_or_else(|| not_found(format!("{remote}/{branch}"))) })
    }

    fn heads(
        &self,
        _: PathBuf,
        remote: String,
        prefix: String,
    ) -> BoxFuture<'_, Result<Vec<(String, String)>>> {
        let heads = lock(&self.branches)
            .iter()
            .filter(|((r, b), _)| *r == remote && b.starts_with(&prefix))
            .map(|((_, b), c)| (b.clone(), c.clone()))
            .collect();
        Box::pin(async move { Ok(heads) })
    }

    fn message(&self, _: PathBuf, commit: String) -> BoxFuture<'_, Result<String>> {
        let found = lock(&self.messages).get(&commit).cloned();
        Box::pin(async move { found.ok_or_else(|| not_found(commit)) })
    }

    fn repo(&self, _: PathBuf, repo: String) -> BoxFuture<'_, Result<RepoFacts>> {
        let facts = lock(&self.facts).clone();
        Box::pin(async move { Ok(facts).filter_repo(&repo) })
    }

    fn ready(&self, _: PathBuf, repo: String, number: u64) -> BoxFuture<'_, Result<()>> {
        let result = self.with_pull(&repo, number, |pull| pull.draft = false);
        if result.is_ok() {
            lock(&self.readied).push(number);
        }
        Box::pin(async move { result })
    }

    fn merge(
        &self,
        _: PathBuf,
        repo: String,
        number: u64,
        merge: PrMerge,
    ) -> BoxFuture<'_, Result<Merged>> {
        let hold = lock(&self.hold_merges).clone();
        Box::pin(async move {
            if let Some(hold) = hold {
                let _ = hold.acquire().await;
            }
            self.merged(&repo, number, merge)
        })
    }

    fn comments(
        &self,
        _: PathBuf,
        repo: String,
        number: u64,
    ) -> BoxFuture<'_, Result<Vec<PrComment>>> {
        let found = lock(&self.comments)
            .get(&number)
            .cloned()
            .unwrap_or_default();
        Box::pin(async move { Ok(found).filter_repo(&repo) })
    }

    fn reply(
        &self,
        _: PathBuf,
        repo: String,
        number: u64,
        to: String,
        body: String,
    ) -> BoxFuture<'_, Result<()>> {
        let hold = lock(&self.hold_replies).clone();
        Box::pin(async move {
            if let Some(hold) = hold {
                let _ = hold.acquire().await;
            }
            let known = repo == Self::REPO
                && lock(&self.comments)
                    .get(&number)
                    .is_some_and(|c| c.iter().any(|c| c.id == to));
            if known {
                lock(&self.replies).push((number, to, body));
                Ok(())
            } else {
                Err(not_found(format!("comment {to}")))
            }
        })
    }

    fn delete_branch(
        &self,
        _: PathBuf,
        remote: String,
        branch: String,
        expect: String,
    ) -> BoxFuture<'_, Result<()>> {
        let mut branches = lock(&self.branches);
        let key = (remote.clone(), branch.clone());
        let result = if !branch.starts_with("ovra/") {
            Err(ProtocolError::new(
                ErrorCode::BadRequest,
                format!("{branch} is not a branch Ovra made"),
            ))
        } else if branches.get(&key) == Some(&expect) {
            branches.remove(&key);
            Ok(())
        } else {
            Err(ProtocolError::new(
                ErrorCode::Conflict,
                format!("{remote}/{branch} moved"),
            ))
        };
        Box::pin(async move { result })
    }

    fn push(
        &self,
        _: PathBuf,
        remote: String,
        commit: String,
        branch: String,
        expect: Option<String>,
    ) -> BoxFuture<'_, Result<()>> {
        let hold = lock(&self.hold_pushes).clone();
        Box::pin(async move {
            if let Some(hold) = hold {
                let _ = hold.acquire().await;
            }
            if *lock(&self.offline) {
                return Err(self.no_network(&remote));
            }
            let mut branches = lock(&self.branches);
            let key = (remote.clone(), branch.clone());
            if branches.get(&key) != expect.as_ref() {
                return Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    format!("{remote}/{branch} moved"),
                ));
            }
            branches.insert(key, commit.clone());
            drop(branches);
            // An open pull request from the branch moves with it.
            if let Some(open) = self.open_from(&remote, &branch) {
                let _ = self.with_pull(Self::REPO, open.number, |p| p.head = commit.clone());
            }
            lock(&self.pushed).push((remote, commit, branch));
            Ok(())
        })
    }

    fn create(&self, _: PathBuf, draft: PrDraft) -> BoxFuture<'_, Result<PrInfo>> {
        let head = lock(&self.branches)
            .get(&(draft.remote.clone(), draft.branch.clone()))
            .cloned();
        let open = self.open_from(&draft.remote, &draft.branch);
        let result = match head {
            _ if *lock(&self.refuse_create) => Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "gh pr create failed",
            )),
            _ if open.is_some() => Err(ProtocolError::new(
                ErrorCode::Internal,
                "gh pr create failed: a pull request for this branch already exists",
            )),
            None => Err(not_found(format!("{}/{}", draft.remote, draft.branch))),
            Some(head) => {
                let mut created = lock(&self.created);
                let number = created.len() as u64 + 1;
                let url = format!("https://github.com/o/r/pull/{number}");
                let status = PrStatus {
                    state: PrState::Open,
                    draft: draft.draft,
                    url: url.clone(),
                    head,
                    checks: Vec::new(),
                    review_decision: None,
                    merge_state: None,
                };
                lock(&self.pulls).insert(number, status);
                created.push(draft);
                if *lock(&self.lose_create) {
                    Err(ProtocolError::new(
                        ErrorCode::Unavailable,
                        "gh pr create timed out",
                    ))
                } else {
                    Ok(PrInfo {
                        number,
                        url,
                        repo: Self::REPO.to_owned(),
                    })
                }
            }
        };
        Box::pin(async move { result })
    }

    fn find(
        &self,
        _: PathBuf,
        remote: String,
        branch: String,
    ) -> BoxFuture<'_, Result<Option<PrInfo>>> {
        let open = self.open_from(&remote, &branch);
        Box::pin(async move { Ok(open) })
    }

    fn view(&self, _: PathBuf, repo: String, number: u64) -> BoxFuture<'_, Result<PrStatus>> {
        let found = lock(&self.pulls)
            .get(&number)
            .filter(|_| repo == Self::REPO)
            .cloned();
        let hold = lock(&self.hold_views).clone();
        Box::pin(async move {
            if let Some(hold) = hold {
                let _ = hold.acquire().await;
            }
            found.ok_or_else(|| not_found(format!("pull request {number}")))
        })
    }

    fn cancel_merge(&self, _: PathBuf, repo: String, number: u64) -> BoxFuture<'_, Result<()>> {
        let result = self.with_pull(&repo, number, |_| ());
        if result.is_ok() {
            lock(&self.cancelled).push(number);
        }
        Box::pin(async move { result })
    }

    fn failed_log(&self, _: PathBuf, repo: String, run: u64) -> BoxFuture<'_, Result<String>> {
        let found = lock(&self.logs)
            .get(&run)
            .filter(|_| repo == Self::REPO)
            .cloned();
        Box::pin(async move { found.ok_or_else(|| not_found(format!("run {run}"))) })
    }

    fn issues(
        &self,
        _: PathBuf,
        _: String,
        label: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<IssueSummary>>> {
        if *lock(&self.refuse_reads) {
            return Box::pin(async {
                Err(ProtocolError::new(
                    ErrorCode::Unavailable,
                    "gh issue list failed",
                ))
            });
        }
        let labels = lock(&self.labels);
        let has = |number: u64| {
            label
                .as_ref()
                .is_none_or(|l| labels.get(&number).is_some_and(|ls| ls.contains(l)))
        };
        let found = lock(&self.issues)
            .iter()
            .filter(|i| has(i.number))
            .take(30)
            .map(|i| IssueSummary {
                number: i.number,
                title: i.title.clone(),
                url: i.url.clone(),
            })
            .collect();
        Box::pin(async move { Ok(found) })
    }

    /// Every open pull request counts as the person's.
    fn my_pulls(&self, _: PathBuf, _: String) -> BoxFuture<'_, Result<Vec<MyPull>>> {
        if *lock(&self.refuse_reads) {
            return Box::pin(async {
                Err(ProtocolError::new(
                    ErrorCode::Unavailable,
                    "gh pr list failed",
                ))
            });
        }
        let found = lock(&self.pulls)
            .iter()
            .filter(|(_, p)| p.state == PrState::Open)
            .map(|(number, p)| MyPull {
                number: *number,
                head: p.head.clone(),
                repo: Self::REPO.to_owned(),
                checks: p.checks.clone(),
            })
            .collect();
        Box::pin(async move { Ok(found) })
    }

    fn issue(&self, _: PathBuf, _: String, number: u64) -> BoxFuture<'_, Result<Issue>> {
        let found = lock(&self.issues)
            .iter()
            .find(|i| i.number == number)
            .cloned();
        Box::pin(async move { found.ok_or_else(|| not_found(format!("issue {number}"))) })
    }

    fn clone_repo(
        &self,
        id: CloneId,
        url: String,
        dest: PathBuf,
        sink: EventSink,
        cancel: CloneCancel,
    ) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            if lock(&self.cloned).iter().any(|(_, d)| *d == dest) {
                return Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    "a folder by that name is there already",
                ));
            }
            if let Some(refused) = lock(&self.refuse_clone).clone() {
                return Err(refused);
            }
            let stage = CloneStage::Receiving;
            sink.emit(ProjectsEvent::CloneProgress {
                id,
                stage,
                percent: 50,
            });
            if *lock(&self.hold_clones) {
                cancel.cancelled().await;
            }
            if cancel.is_cancelled() {
                return Err(ProtocolError::new(ErrorCode::Conflict, "cancelled"));
            }
            lock(&self.cloned).push((url, dest));
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_push_moves_the_branch_only_from_where_it_was_expected() {
        let forge = MemoryForge::default();
        let root = PathBuf::from("/p");
        let (remote, branch) = ("origin".to_owned(), "ovra/t1/w".to_owned());
        let push = |commit: &str, expect: Option<&str>| {
            forge.push(
                root.clone(),
                remote.clone(),
                commit.into(),
                branch.clone(),
                expect.map(str::to_owned),
            )
        };
        assert!(push("c1", None).await.is_ok());
        assert!(push("c2", Some("c1")).await.is_ok());
        let moved = push("c3", Some("c1")).await;
        assert_eq!(moved.err().map(|e| e.code), Some(ErrorCode::Conflict));
        let head = forge
            .fetch(root.clone(), remote.clone(), branch.clone())
            .await;
        assert_eq!(head.ok().as_deref(), Some("c2"));

        let draft = PrDraft {
            remote,
            base: "main".into(),
            branch,
            title: "t".into(),
            body: "b".into(),
            draft: true,
        };
        let (remote, branch) = (draft.remote.clone(), draft.branch.clone());
        let info = forge.create(root.clone(), draft.clone()).await;
        assert_eq!(info.map(|i| i.number).ok(), Some(1));
        let again = forge.create(root.clone(), draft).await;
        assert!(again.is_err());
        let found = forge.find(root.clone(), remote, branch).await;
        assert_eq!(found.ok().flatten().map(|i| i.number), Some(1));
        let elsewhere = forge.view(root.clone(), "github.com/up/r".into(), 1).await;
        assert!(elsewhere.is_err());
        let view = forge.view(root, MemoryForge::REPO.into(), 1).await;
        assert_eq!(
            view.map(|v| (v.head, v.draft)).ok(),
            Some(("c2".into(), true))
        );
    }

    #[tokio::test]
    async fn a_merge_takes_only_the_head_it_was_given() {
        let forge = MemoryForge::default();
        let root = PathBuf::from("/p");
        let repo = || MemoryForge::REPO.to_owned();
        lock(&forge.pulls).insert(
            3,
            PrStatus {
                state: PrState::Open,
                draft: true,
                url: "u".into(),
                head: "c2".into(),
                checks: vec![],
                review_decision: None,
                merge_state: None,
            },
        );
        assert!(forge.ready(root.clone(), repo(), 3).await.is_ok());
        assert_eq!(*lock(&forge.readied), vec![3]);
        let merge = |head: &str| PrMerge {
            method: MergeMethod::Squash,
            head: head.into(),
            auto: false,
        };
        let stale = forge.merge(root.clone(), repo(), 3, merge("c1")).await;
        assert_eq!(stale.err().map(|e| e.code), Some(ErrorCode::Conflict));
        let done = forge.merge(root.clone(), repo(), 3, merge("c2")).await;
        assert_eq!(done.ok(), Some(Merged::Now));
        let again = forge.merge(root, repo(), 3, merge("c2")).await;
        assert!(again.is_err());
        assert_eq!(
            forge.gh.lock().map(|g| g.kind).ok(),
            Some(ForgeKind::Github)
        );
    }

    #[tokio::test]
    async fn auto_merge_waits_for_running_checks_and_refuses_a_failed_one() {
        use crate::protocol::pr::{CheckState, PrCheck};
        let forge = MemoryForge::default();
        let root = PathBuf::from("/p");
        let pull = |state| PrStatus {
            state: PrState::Open,
            draft: false,
            url: "u".into(),
            head: "c2".into(),
            checks: vec![PrCheck {
                name: "test".into(),
                state,
                url: None,
                run: None,
            }],
            review_decision: None,
            merge_state: None,
        };
        let auto = PrMerge {
            method: MergeMethod::Squash,
            head: "c2".into(),
            auto: true,
        };
        lock(&forge.pulls).insert(3, pull(CheckState::Pending));
        let queued = forge.merge(root.clone(), MemoryForge::REPO.into(), 3, auto.clone());
        assert_eq!(queued.await.ok(), Some(Merged::Queued));
        lock(&forge.pulls).insert(3, pull(CheckState::Failed));
        let failed = forge.merge(root, MemoryForge::REPO.into(), 3, auto).await;
        assert_eq!(failed.err().map(|e| e.code), Some(ErrorCode::Conflict));
        assert_eq!(lock(&forge.merges).len(), 1);
    }

    #[tokio::test]
    async fn only_ovras_own_branches_are_deleted_and_only_where_it_left_them() {
        let forge = MemoryForge::default();
        let root = PathBuf::from("/p");
        for branch in ["main", "ovra/t1/w"] {
            let key = ("origin".to_owned(), branch.to_owned());
            lock(&forge.branches).insert(key, "c1".into());
        }
        let delete = |branch: &str, expect: &str| {
            forge.delete_branch(root.clone(), "origin".into(), branch.into(), expect.into())
        };
        let theirs = delete("main", "c1").await;
        assert_eq!(theirs.err().map(|e| e.code), Some(ErrorCode::BadRequest));
        let moved = delete("ovra/t1/w", "c0").await;
        assert_eq!(moved.err().map(|e| e.code), Some(ErrorCode::Conflict));
        assert!(delete("ovra/t1/w", "c1").await.is_ok());
        let left: Vec<String> = lock(&forge.branches).keys().map(|k| k.1.clone()).collect();
        assert_eq!(left, ["main"]);
    }
}
