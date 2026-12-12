//! The GitLab twin of each forge call against a fake `glab`: what each
//! passes to `glab api`, and how a host is found to be GitLab's.

use std::path::Path;
use std::process::Command;

use ovra_services::Forge;
use ovra_services::protocol::ErrorCode;
use ovra_services::protocol::pr::{
    CheckState, ForgeKind, MergeMethod, Merged, PrDraft, PrMerge, PrState,
};

use crate::GhForge;
use crate::fake::{FakeCli, ok};
use crate::run::Programs;

const REPO: &str = "gitlab.com/g/sub/p";
const MR: &str = "projects/g%2Fsub%2Fp/merge_requests/4";

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| (*a).to_owned()).collect()
}

/// `glab api` on gitlab.com: method, path, then the fields as passed.
fn api(method: &str, path: &str, fields: &[&str]) -> Vec<String> {
    let mut call = strings(&["api", "--hostname", "gitlab.com", "-X", method, path]);
    call.extend(strings(fields));
    call
}

/// A folder with a git repository whose `origin` is `url`.
fn checkout(url: &str) -> tempfile::TempDir {
    let dir = ok(tempfile::tempdir());
    for args in [&["init", "-q"][..], &["remote", "add", "origin", url]] {
        let out = ok(Command::new("git")
            .args(args)
            .current_dir(dir.path())
            .output());
        assert!(out.status.success(), "git {args:?}");
    }
    dir
}

fn head() -> String {
    "a".repeat(40)
}

#[tokio::test]
async fn status_asks_glab_for_a_gitlab_remote_and_reads_only_the_login() {
    let dir = checkout("https://x:glpat-SECRET@gitlab.com/g/sub/p.git");
    let fake = FakeCli::glab("");
    fake.answer(2, "", 0);
    fake.write(
        "err.2",
        "gitlab.com\n  \u{2713} Logged in to gitlab.com as octo (keyring)\n  \u{2713} Token: ****\n",
    );
    let status = ok(fake
        .forge(true)
        .status(dir.path().into(), "origin".into())
        .await);
    assert_eq!(status.kind, ForgeKind::Gitlab);
    assert_eq!(
        (
            status.installed,
            status.version.as_deref(),
            status.host.as_deref()
        ),
        (true, Some("1.48.0"), Some("gitlab.com"))
    );
    assert_eq!(
        (status.login.as_deref(), status.signed_in),
        (Some("octo"), true)
    );
    // Nested groups kept, the token in the URL never.
    assert_eq!(status.repo.as_deref(), Some(REPO));
    assert_eq!(
        fake.calls(),
        [
            strings(&["--version"]),
            strings(&["auth", "status", "--hostname", "gitlab.com"])
        ]
    );
    let env = fake.read("env");
    assert!(env.lines().any(|l| l == "NO_PROMPT=1"), "{env}");
}

#[tokio::test]
async fn create_and_find_name_the_project_of_the_remote() {
    let dir = checkout("git@gitlab.com:g/sub/p.git");
    let fake =
        FakeCli::glab(r#"{"iid":4,"web_url":"https://gitlab.com/g/sub/p/-/merge_requests/4"}"#);
    let draft = PrDraft {
        remote: "origin".into(),
        base: "main".into(),
        branch: "ovra/t1/fix".into(),
        title: "--fix the login".into(),
        body: "@why -F x=y".into(),
        draft: true,
    };
    let forge = fake.forge(true);
    let made = ok(forge.create(dir.path().into(), draft).await);
    assert_eq!((made.number, made.repo.as_str()), (4, REPO));
    let list = r#"[
        {"iid":5,"web_url":"https://gitlab.com/g/sub/p/-/merge_requests/5",
         "source_project_id":9,"target_project_id":1},
        {"iid":4,"web_url":"https://gitlab.com/g/sub/p/-/merge_requests/4",
         "source_project_id":1,"target_project_id":1}]"#;
    fake.write("out", list);
    let found = forge
        .find(dir.path().into(), "origin".into(), "ovra/t1/fix".into())
        .await;
    assert_eq!(ok(found).map(|p| p.number), Some(4));
    let mrs = "projects/g%2Fsub%2Fp/merge_requests";
    assert_eq!(
        fake.calls(),
        [
            api(
                "POST",
                mrs,
                &[
                    "-f",
                    "source_branch=ovra/t1/fix",
                    "-f",
                    "target_branch=main",
                    "-f",
                    "title=Draft: --fix the login",
                    "-f",
                    "description=@why -F x=y"
                ]
            ),
            api(
                "GET",
                mrs,
                &["-f", "source_branch=ovra/t1/fix", "-f", "state=opened"]
            ),
        ]
    );
}

#[tokio::test]
async fn view_reads_the_pipelines_jobs_as_checks_and_the_log_from_a_job() {
    let dir = ok(tempfile::tempdir());
    let fake = FakeCli::glab("");
    fake.answer(
        1,
        r#"{"state":"merged","draft":false,"web_url":"https://gitlab.com/g/sub/p/-/merge_requests/4",
            "sha":"abc","head_pipeline":{"id":77}}"#,
        0,
    );
    fake.answer(2, r#"[{"id":12,"name":"test","status":"failed"}]"#, 0);
    let forge = fake.forge(false);
    let view = ok(forge.view(dir.path().into(), REPO.into(), 4).await);
    assert_eq!(view.state, PrState::Merged);
    assert_eq!(view.checks.len(), 1);
    assert_eq!(
        (view.checks[0].state, view.checks[0].run),
        (CheckState::Failed, Some(12))
    );
    let log: String = (0..300)
        .map(|i| format!("https://u:tok@h.example/{i}\n"))
        .collect();
    fake.write("out", &log);
    let tail = ok(forge.failed_log(dir.path().into(), REPO.into(), 12).await);
    assert_eq!(tail.lines().count(), 200);
    assert!(!tail.contains("tok"), "{tail}");
    assert_eq!(
        fake.calls(),
        [
            api("GET", MR, &[]),
            api(
                "GET",
                "projects/g%2Fsub%2Fp/pipelines/77/jobs",
                &["-F", "per_page=100"]
            ),
            api("GET", "projects/g%2Fsub%2Fp/jobs/12/trace", &[]),
        ]
    );
}

fn open_at(head: &str) -> String {
    format!(r#"{{"state":"opened","sha":"{head}","title":"Draft: Fix"}}"#)
}

async fn merged(fake: &FakeCli, method: MergeMethod, auto: bool) -> Result<Merged, ErrorCode> {
    let dir = ok(tempfile::tempdir());
    let merge = PrMerge {
        method,
        head: head(),
        auto,
    };
    let forge = fake.forge(false);
    let done = forge.merge(dir.path().into(), REPO.into(), 4, merge).await;
    done.map_err(|e| e.code)
}

#[tokio::test]
async fn a_queued_merge_is_cancelled_on_its_merge_request() {
    let dir = ok(tempfile::tempdir());
    let fake = FakeCli::glab("{}");
    let forge = fake.forge(false);
    ok(forge.cancel_merge(dir.path().into(), REPO.into(), 4).await);
    let cancel = format!("{MR}/cancel_merge_when_pipeline_succeeds");
    assert_eq!(fake.calls(), [api("POST", &cancel, &[])]);
}

#[tokio::test]
async fn a_merge_names_the_head_it_looked_at() {
    let fake = FakeCli::glab("");
    fake.answer(1, &open_at(&head()), 0);
    fake.answer(2, r#"{"state":"merged"}"#, 0);
    assert_eq!(
        merged(&fake, MergeMethod::Squash, false).await,
        Ok(Merged::Now)
    );
    let sha = format!("sha={}", head());
    let put = |squash: &str, auto: &str| {
        api(
            "PUT",
            &format!("{MR}/merge"),
            &[
                "-f",
                &sha,
                "-F",
                &format!("squash={squash}"),
                "-F",
                &format!("auto_merge={auto}"),
                "-F",
                &format!("merge_when_pipeline_succeeds={auto}"),
            ],
        )
    };
    assert_eq!(fake.calls(), [api("GET", MR, &[]), put("true", "false")]);

    let fake = FakeCli::glab("");
    fake.answer(1, &open_at(&head()), 0);
    fake.answer(
        2,
        r#"{"state":"opened","merge_when_pipeline_succeeds":true}"#,
        0,
    );
    assert_eq!(
        merged(&fake, MergeMethod::Merge, true).await,
        Ok(Merged::Queued)
    );
    assert_eq!(fake.calls()[1], put("false", "true"));

    // Moved, closed, moved between the look and the merge (GitLab's 409),
    // a method GitLab does not take: nothing merges.
    let fake = FakeCli::glab(&open_at(&"b".repeat(40)));
    assert_eq!(
        merged(&fake, MergeMethod::Squash, false).await,
        Err(ErrorCode::Conflict)
    );
    assert_eq!(fake.calls().len(), 1);
    let fake = FakeCli::glab(r#"{"state":"closed"}"#);
    assert_eq!(
        merged(&fake, MergeMethod::Squash, false).await,
        Err(ErrorCode::Conflict)
    );
    let fake = FakeCli::glab("");
    fake.answer(1, &open_at(&head()), 0);
    fake.fail(
        2,
        "glab: SHA does not match HEAD of source branch (HTTP 409)",
    );
    assert_eq!(
        merged(&fake, MergeMethod::Squash, false).await,
        Err(ErrorCode::Conflict)
    );
    let fake = FakeCli::glab("");
    assert_eq!(
        merged(&fake, MergeMethod::Rebase, false).await,
        Err(ErrorCode::BadRequest)
    );
    assert!(fake.calls().is_empty());
}

#[tokio::test]
async fn ready_takes_the_draft_mark_off_the_title_and_repo_reads_the_project() {
    let dir = ok(tempfile::tempdir());
    let fake = FakeCli::glab(&open_at(&head()));
    let forge = fake.forge(false);
    ok(forge.ready(dir.path().into(), REPO.into(), 4).await);
    assert_eq!(
        fake.calls(),
        [api("GET", MR, &[]), api("PUT", MR, &["-f", "title=Fix"])]
    );
    fake.write("out", r#"{"state":"opened","draft":false,"title":"Fix"}"#);
    ok(forge.ready(dir.path().into(), REPO.into(), 4).await);
    assert_eq!(fake.calls().len(), 3);
    fake.write(
        "out",
        r#"{"visibility":"internal","squash_option":"always"}"#,
    );
    let facts = ok(forge.repo(dir.path().into(), REPO.into()).await);
    assert_eq!(facts.methods, [MergeMethod::Squash]);
    assert!(facts.private && !facts.can_push);
    assert_eq!(fake.calls()[3], api("GET", "projects/g%2Fsub%2Fp", &[]));
}

#[tokio::test]
async fn comments_say_who_may_push_and_a_reply_goes_to_a_known_note() {
    let dir = ok(tempfile::tempdir());
    let hex = "d".repeat(40);
    let fake = FakeCli::glab("");
    fake.answer(
        1,
        &format!(
            r#"[{{"id":"{hex}","notes":[
              {{"id":7,"author":{{"id":3,"username":"dev"}},"body":"one","created_at":"1"}},
              {{"id":8,"author":{{"id":5,"username":"guest"}},"body":"two","created_at":"2"}},
              {{"id":9,"author":{{"id":3,"username":"dev"}},"body":"three","created_at":"3"}}]}}]"#
        ),
        0,
    );
    fake.answer(2, r#"{"access_level":40}"#, 0);
    fake.fail(3, "glab: 404 Not Found (HTTP 404)");
    let forge = fake.forge(false);
    let found = ok(forge.comments(dir.path().into(), REPO.into(), 4).await);
    let who: Vec<(&str, bool)> = found
        .iter()
        .map(|c| (c.author.as_str(), c.can_write))
        .collect();
    assert_eq!(who, [("dev", true), ("guest", false), ("dev", true)]);
    assert_eq!(
        found[0].url.as_deref(),
        Some("https://gitlab.com/g/sub/p/-/merge_requests/4#note_7")
    );
    let members = "projects/g%2Fsub%2Fp/members/all";
    assert_eq!(
        fake.calls()[1..],
        [
            api("GET", &format!("{members}/3"), &[]),
            api("GET", &format!("{members}/5"), &[])
        ]
    );

    let fake = FakeCli::glab(r#"{"notes":[{"id":7},{"id":9}]}"#);
    let thread = format!("{MR}/discussions/{hex}");
    let reply = |to: String| {
        let forge = fake.forge(false);
        let dir = dir.path().to_path_buf();
        async move {
            let body = "thanks https://u:tok@h.example/x".to_owned();
            let sent = forge.reply(dir, REPO.into(), 4, to, body);
            sent.await.map_err(|e| e.code)
        }
    };
    assert_eq!(reply(format!("note:{hex}:9")).await, Ok(()));
    assert_eq!(
        fake.calls(),
        [
            api("GET", &thread, &[]),
            api(
                "POST",
                &format!("{thread}/notes"),
                &["-f", "body=thanks https://h.example/x"]
            )
        ]
    );
    fake.write("argv", "");
    assert_eq!(
        reply(format!("note:{hex}:8")).await,
        Err(ErrorCode::NotFound)
    );
    assert_eq!(fake.calls().len(), 1);
    fake.write("argv", "");
    assert_eq!(reply("comment:9".into()).await, Err(ErrorCode::NotFound));
    assert!(fake.calls().is_empty());
}

/// A forge with both fakes and git.
fn both(gh: &FakeCli, glab: &FakeCli) -> GhForge {
    GhForge::with(Programs {
        gh: Some(gh.program()),
        glab: Some(glab.program()),
        git: Some("git".into()),
    })
}

fn view_of(dir: &Path, forge: &GhForge, repo: &str) -> impl Future<Output = bool> {
    let view = forge.view(dir.into(), repo.into(), 4);
    async move { view.await.is_ok() }
}

#[tokio::test]
async fn a_host_of_its_own_is_the_forge_whose_cli_is_signed_in_to_it() {
    let dir = checkout("https://git.example.com/g/p.git");
    let gh = FakeCli::new("");
    gh.write("code", "1");
    let glab = FakeCli::glab(r#"{"state":"opened","sha":"abc"}"#);
    glab.write(
        "err.1",
        "  \u{2713} Logged in to git.example.com as octo (config)\n",
    );
    let forge = both(&gh, &glab);
    assert!(view_of(dir.path(), &forge, "git.example.com/g/p").await);
    assert!(view_of(dir.path(), &forge, "git.example.com/g/p").await);
    let gh_ask = strings(&[
        "auth",
        "status",
        "--active",
        "--hostname",
        "git.example.com",
        "--json",
        "hosts",
    ]);
    let glab_ask = strings(&["auth", "status", "--hostname", "git.example.com"]);
    // gh asked once, then remembered as GitLab's.
    assert_eq!(gh.calls(), std::slice::from_ref(&gh_ask));
    let glab_calls = glab.calls();
    assert_eq!(glab_calls[0], glab_ask);
    assert_eq!(glab_calls.len(), 3);
    assert!(glab_calls[1..].iter().all(|c| c[0] == "api"));
    // Issues are GitHub's only: a GitLab remote is refused before any call.
    let issues = forge.issues(dir.path().into(), "origin".into(), None).await;
    assert_eq!(issues.err().map(|e| e.code), Some(ErrorCode::Unavailable));
    assert_eq!(gh.calls().len(), 1);
}

#[tokio::test]
async fn a_host_no_cli_names_its_login_on_stays_githubs_and_is_asked_once() {
    let dir = checkout("https://ghe.example.com/o/r.git");
    // Exits 0 but names no login on that host: not signed in.
    let gh = FakeCli::new(r#"{"hosts":{}}"#);
    gh.write("code", "1");
    let glab = FakeCli::glab("");
    let forge = both(&gh, &glab);
    assert!(!view_of(dir.path(), &forge, "ghe.example.com/o/r").await);
    assert!(!view_of(dir.path(), &forge, "ghe.example.com/o/r").await);
    // Asked once each; then both views went to gh, as before GitLab.
    assert_eq!(glab.calls().len(), 1);
    let gh_calls = gh.calls();
    assert_eq!(gh_calls.len(), 3);
    assert!(gh_calls[1..].iter().all(|c| c[..2] == ["pr", "view"]));
    // A status call asks again: signing in later is noticed.
    ok(forge.status(dir.path().into(), "origin".into()).await);
    assert_eq!(glab.calls().len(), 2);
    let status = ok(FakeCli::glab("")
        .forge(true)
        .status(dir.path().into(), "origin".into())
        .await);
    assert_eq!(status.kind, ForgeKind::Github);
}

#[tokio::test]
async fn a_signed_out_glab_reads_as_signed_out() {
    let dir = checkout("https://gitlab.com/g/p.git");
    let fake = FakeCli::glab("");
    fake.fail(
        2,
        "gitlab.com\n  x gitlab.com: api call failed: 401 Unauthorized\n",
    );
    let status = ok(fake
        .forge(true)
        .status(dir.path().into(), "origin".into())
        .await);
    assert_eq!(
        (
            status.kind,
            status.installed,
            status.signed_in,
            status.login
        ),
        (ForgeKind::Gitlab, true, false, None)
    );
}

#[tokio::test]
async fn ready_refuses_a_draft_whose_title_has_no_mark() {
    let dir = ok(tempfile::tempdir());
    let fake = FakeCli::glab(r#"{"state":"opened","draft":true,"title":"Fix"}"#);
    let ready = fake
        .forge(false)
        .ready(dir.path().into(), REPO.into(), 4)
        .await;
    assert_eq!(ready.err().map(|e| e.code), Some(ErrorCode::Internal));
    assert_eq!(fake.calls().len(), 1);
}
