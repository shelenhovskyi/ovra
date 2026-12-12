//! The GitLab twin of every forge call (ADR 0045, `docs/specs/pr-first.md`,
//! "The forge for each host"), through the person's own `glab`: the API
//! through `glab api`, which signs in by itself. Ovra never reads glab's
//! configuration and never passes `--show-token`. Every value from a
//! person or an agent goes as `-f name=value` (a string); `-F` (which
//! reads `@file`) carries only Ovra's own constants and numbers. A
//! project is named by its path, its parts checked plain, so the path in
//! a URL needs no escaping beyond its slashes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ovra_services::Result;
use ovra_services::protocol::pr::{
    CheckState, ForgeKind, GhStatus, MergeMethod, Merged, PrCheck, PrComment, PrDraft, PrInfo,
    PrMerge, PrState, PrStatus, RepoFacts,
};
use ovra_services::protocol::{ErrorCode, ProtocolError};
use serde_json::Value;

use crate::GhForge;
use crate::parse::{self, scrub};
use crate::run::{GH_TIMEOUT, Output, failed, run};

/// The longest comment body kept, in bytes; the rest is cut.
const COMMENT_BYTES: usize = 8 * 1024;
/// The most comment authors whose access is looked up; others read as
/// without write access.
const MAX_AUTHORS: usize = 20;
/// GitLab's Developer access level: may push.
const DEVELOPER: u64 = 30;

fn garbled(what: &str) -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Internal,
        format!("could not read what {what} said"),
    )
}

/// A field of a `glab api` call.
#[derive(Clone, Copy)]
enum Field<'a> {
    /// Text from anyone: `-f`, always a string.
    Text(&'a str, &'a str),
    /// Ovra's own constant (a boolean or a number): `-F`, typed. Only a
    /// `&'static str` fits, so no person's or agent's text reaches `-F`
    /// (which would read `@file`).
    Typed(&'static str, &'static str),
}

/// A failed `glab api` call: 404 is `NotFound`, 409 `Conflict`, else
/// [`failed`].
fn api_failed(output: &Output) -> ProtocolError {
    let says = |code: &str| output.stderr.contains(&format!("HTTP {code}"));
    if says("404") || output.stderr.contains("404 Not Found") {
        return ProtocolError::new(ErrorCode::NotFound, "glab api: not found");
    }
    if says("409") || output.stderr.contains("409 Conflict") {
        return ProtocolError::new(
            ErrorCode::Conflict,
            "GitLab refused: the merge request changed",
        );
    }
    failed("glab api", output)
}

/// `HOST` and the project's API path, `projects/GROUP%2FPROJECT`.
fn project(repo: &str) -> Result<(&str, String)> {
    parse::project_name(repo)?;
    let (host, path) = repo.split_once('/').unwrap_or_default();
    Ok((host, format!("projects/{}", path.replace('/', "%2F"))))
}

/// `text` cut to `bytes` at a character boundary.
fn cut(mut text: String, bytes: usize) -> String {
    let mut end = text.len().min(bytes);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text
}

/// What a comment's id names: GitLab's discussion (40 hex digits) and
/// the note in it.
fn note_id(id: &str) -> Option<(&str, u64)> {
    let (discussion, note) = id.strip_prefix("note:")?.split_once(':')?;
    let hex = discussion.len() == 40 && discussion.bytes().all(|b| b.is_ascii_hexdigit());
    let digits = !note.is_empty() && note.bytes().all(|b| b.is_ascii_digit());
    (hex && digits).then(|| note.parse().ok().map(|n| (discussion, n)))?
}

impl GhForge {
    pub(crate) fn glab(&self) -> Result<PathBuf> {
        self.programs().glab.ok_or_else(|| {
            ProtocolError::new(
                ErrorCode::Unavailable,
                "Install GitLab CLI (glab) and run `glab auth login` in a terminal",
            )
        })
    }

    /// `glab api --hostname HOST -X METHOD PATH FIELDS...`.
    async fn glab_api(
        &self,
        root: &Path,
        host: &str,
        method: &str,
        path: &str,
        fields: &[Field<'_>],
    ) -> Result<Output> {
        let glab = self.glab()?;
        let fields: Vec<(&str, String)> = fields
            .iter()
            .map(|field| match field {
                Field::Text(k, v) => ("-f", format!("{k}={v}")),
                Field::Typed(k, v) => ("-F", format!("{k}={v}")),
            })
            .collect();
        let mut args = vec!["api", "--hostname", host, "-X", method, path];
        for (flag, field) in &fields {
            args.extend([*flag, field.as_str()]);
        }
        let out = run(&glab, root, "glab api", &args, None, GH_TIMEOUT).await?;
        if !out.success {
            return Err(api_failed(&out));
        }
        Ok(out)
    }

    async fn glab_json(
        &self,
        root: &Path,
        host: &str,
        method: &str,
        path: &str,
        fields: &[Field<'_>],
    ) -> Result<Value> {
        let out = self.glab_api(root, host, method, path, fields).await?;
        serde_json::from_str(&out.stdout).map_err(|_| garbled("glab api"))
    }

    /// `glab --version` and `glab auth status --hostname HOST`: only the
    /// login line is read (never the token line, which stays masked).
    pub(crate) async fn glab_status(&self, root: &Path, host: Option<String>) -> Result<GhStatus> {
        let mut status = GhStatus {
            kind: ForgeKind::Gitlab,
            host: host.clone(),
            ..GhStatus::default()
        };
        let Some(glab) = self.programs().glab else {
            return Ok(status);
        };
        let version = run(
            &glab,
            root,
            "glab --version",
            &["--version"],
            None,
            GH_TIMEOUT,
        )
        .await?;
        status.installed = true;
        status.version = glab_version(&version.stdout);
        if let Some(host) = &host {
            let args = ["auth", "status", "--hostname", host];
            let auth = run(&glab, root, "glab auth status", &args, None, GH_TIMEOUT).await?;
            status.login = glab_login(&auth.stderr, host);
            status.signed_in = signed_in(&auth, host);
        }
        Ok(status)
    }

    pub(crate) async fn glab_create(
        &self,
        root: &Path,
        repo: &str,
        draft: &PrDraft,
    ) -> Result<PrInfo> {
        let (host, path) = project(repo)?;
        let title = if draft.draft {
            format!("Draft: {}", draft.title)
        } else {
            draft.title.clone()
        };
        let fields = [
            Field::Text("source_branch", &draft.branch),
            Field::Text("target_branch", &draft.base),
            Field::Text("title", &title),
            Field::Text("description", &draft.body),
        ];
        let made = format!("{path}/merge_requests");
        let json = self.glab_json(root, host, "POST", &made, &fields).await?;
        merge_request(&json, repo).ok_or_else(|| garbled("glab api"))
    }

    pub(crate) async fn glab_find(
        &self,
        root: &Path,
        repo: &str,
        branch: &str,
    ) -> Result<Option<PrInfo>> {
        let (host, path) = project(repo)?;
        let fields = [
            Field::Text("source_branch", branch),
            Field::Text("state", "opened"),
        ];
        let list = format!("{path}/merge_requests");
        let json = self.glab_json(root, host, "GET", &list, &fields).await?;
        let list = json.as_array().ok_or_else(|| garbled("glab api"))?;
        // One from a fork with a branch of the same name is not Ovra's.
        let own = list.iter().find(|mr| {
            let id = |key: &str| mr[key].as_u64();
            id("source_project_id").is_some_and(|s| Some(s) == id("target_project_id"))
        });
        Ok(own.and_then(|mr| merge_request(mr, repo)))
    }

    pub(crate) async fn glab_view(&self, root: &Path, repo: &str, number: u64) -> Result<PrStatus> {
        let (host, path) = project(repo)?;
        let mr = format!("{path}/merge_requests/{number}");
        let json = self.glab_json(root, host, "GET", &mr, &[]).await?;
        let mut status = mr_status(&json)?;
        if let Some(pipeline) = json["head_pipeline"]["id"].as_u64() {
            let jobs = format!("{path}/pipelines/{pipeline}/jobs");
            let fields = [Field::Typed("per_page", "100")];
            let jobs = self.glab_json(root, host, "GET", &jobs, &fields).await?;
            status.checks = jobs.as_array().into_iter().flatten().map(job).collect();
        }
        Ok(status)
    }

    pub(crate) async fn glab_log(&self, root: &Path, repo: &str, job: u64) -> Result<String> {
        let (host, path) = project(repo)?;
        let trace = format!("{path}/jobs/{job}/trace");
        let out = self.glab_api(root, host, "GET", &trace, &[]).await?;
        // Scrubbed whole: a cut inside a URL would hide its `://`.
        Ok(parse::log_tail(&scrub(&out.stdout)).to_owned())
    }

    pub(crate) async fn glab_repo(&self, root: &Path, repo: &str) -> Result<RepoFacts> {
        let (host, path) = project(repo)?;
        let json = self.glab_json(root, host, "GET", &path, &[]).await?;
        Ok(project_facts(&json))
    }

    /// GitLab marks a draft by its title: ready is the title without
    /// its `Draft:` mark.
    pub(crate) async fn glab_ready(&self, root: &Path, repo: &str, number: u64) -> Result<()> {
        let (host, path) = project(repo)?;
        let mr = format!("{path}/merge_requests/{number}");
        let json = self.glab_json(root, host, "GET", &mr, &[]).await?;
        if json["draft"].as_bool() == Some(false) {
            return Ok(());
        }
        let title = json["title"].as_str().ok_or_else(|| garbled("glab api"))?;
        let Some(ready) = undrafted(title) else {
            return Err(ProtocolError::new(
                ErrorCode::Internal,
                "GitLab says it is a draft, but its title has no Draft: mark to take off",
            ));
        };
        self.glab_api(root, host, "PUT", &mr, &[Field::Text("title", ready)])
            .await?;
        Ok(())
    }

    /// Merges only at `merge.head` (GitLab's `sha`, so GitLab itself
    /// refuses a branch that moved); no bypass exists in the API call.
    pub(crate) async fn glab_merge(
        &self,
        root: &Path,
        repo: &str,
        number: u64,
        merge: &PrMerge,
    ) -> Result<Merged> {
        parse::object_id(&merge.head)?;
        let (host, path) = project(repo)?;
        let squash = match merge.method {
            MergeMethod::Squash => Field::Typed("squash", "true"),
            MergeMethod::Merge => Field::Typed("squash", "false"),
            MergeMethod::Rebase => {
                return Err(ProtocolError::new(
                    ErrorCode::BadRequest,
                    "GitLab merges by its project's own method: squash or merge",
                ));
            }
        };
        let mr = format!("{path}/merge_requests/{number}");
        let now = self.glab_json(root, host, "GET", &mr, &[]).await?;
        if now["state"].as_str() != Some("opened") {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                "the merge request is not open",
            ));
        }
        if now["sha"].as_str() != Some(merge.head.as_str()) {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                "the merge request moved since it was looked at",
            ));
        }
        let auto = if merge.auto { "true" } else { "false" };
        let fields = [
            Field::Text("sha", &merge.head),
            squash,
            // The name since GitLab 17.11, and the one before it.
            Field::Typed("auto_merge", auto),
            Field::Typed("merge_when_pipeline_succeeds", auto),
        ];
        let merged = format!("{mr}/merge");
        let json = self.glab_json(root, host, "PUT", &merged, &fields).await?;
        Ok(if json["state"].as_str() == Some("merged") {
            Merged::Now
        } else {
            Merged::Queued
        })
    }

    /// The merge set to happen when the pipeline succeeds goes off.
    pub(crate) async fn glab_cancel_merge(
        &self,
        root: &Path,
        repo: &str,
        number: u64,
    ) -> Result<()> {
        let (host, path) = project(repo)?;
        let cancel = format!("{path}/merge_requests/{number}/cancel_merge_when_pipeline_succeeds");
        self.glab_api(root, host, "POST", &cancel, &[]).await?;
        Ok(())
    }

    pub(crate) async fn glab_comments(
        &self,
        root: &Path,
        repo: &str,
        number: u64,
    ) -> Result<Vec<PrComment>> {
        let (host, path) = project(repo)?;
        let list = format!("{path}/merge_requests/{number}/discussions");
        let fields = [Field::Typed("per_page", "100")];
        let json = self.glab_json(root, host, "GET", &list, &fields).await?;
        let web = format!(
            "https://{host}/{}",
            repo.split_once('/').unwrap_or_default().1
        );
        let mut found = discussions(&json, &format!("{web}/-/merge_requests/{number}"))?;
        let mut levels: HashMap<u64, bool> = HashMap::new();
        for (author, _) in &found {
            if levels.contains_key(author) || levels.len() >= MAX_AUTHORS {
                continue;
            }
            let member = format!("{path}/members/all/{author}");
            let level = match self.glab_json(root, host, "GET", &member, &[]).await {
                Ok(json) => json["access_level"].as_u64().unwrap_or(0),
                Err(e) if e.code == ErrorCode::NotFound => 0,
                Err(e) => return Err(e),
            };
            levels.insert(*author, level >= DEVELOPER);
        }
        for (author, comment) in &mut found {
            comment.can_write = levels.get(author).copied().unwrap_or(false);
        }
        Ok(found.into_iter().map(|(_, c)| c).collect())
    }

    /// A note in the discussion of comment `to`, once GitLab confirmed
    /// the note is in that discussion of this merge request.
    pub(crate) async fn glab_reply(
        &self,
        root: &Path,
        repo: &str,
        number: u64,
        to: &str,
        body: &str,
    ) -> Result<()> {
        let unknown = || ProtocolError::new(ErrorCode::NotFound, "no such comment");
        let (discussion, note) = note_id(to).ok_or_else(unknown)?;
        let (host, path) = project(repo)?;
        let thread = format!("{path}/merge_requests/{number}/discussions/{discussion}");
        let json = self.glab_json(root, host, "GET", &thread, &[]).await?;
        let notes = json["notes"].as_array().into_iter().flatten();
        if !notes.into_iter().any(|n| n["id"].as_u64() == Some(note)) {
            return Err(unknown());
        }
        // Posted as the person: a token an agent quoted is not published.
        let body = scrub(body);
        let notes = format!("{thread}/notes");
        self.glab_api(root, host, "POST", &notes, &[Field::Text("body", &body)])
            .await?;
        Ok(())
    }
}

/// Whether `glab auth status --hostname HOST` says it is signed in to
/// `host`: it succeeded and names the login there. One rule for `status`
/// and for finding which forge a host is.
pub(crate) fn signed_in(auth: &Output, host: &str) -> bool {
    auth.success && glab_login(&auth.stderr, host).is_some()
}

/// The version in `glab --version`, `glab 1.48.0 (...)` or
/// `glab version 1.36.0 (...)`.
fn glab_version(stdout: &str) -> Option<String> {
    let rest = stdout.lines().next()?.strip_prefix("glab ")?;
    let rest = rest.strip_prefix("version ").unwrap_or(rest);
    let version = rest.split_whitespace().next()?;
    Some(version.trim_start_matches('v').to_owned())
}

/// The login on `host` in `glab auth status`'s `Logged in to HOST as
/// LOGIN (...)` line; nothing else of its output is read.
fn glab_login(stderr: &str, host: &str) -> Option<String> {
    let mark = format!("Logged in to {host} as ");
    stderr.lines().find_map(|line| {
        let rest = &line[line.find(&mark)? + mark.len()..];
        let login = rest.split_whitespace().next()?;
        let plain = login
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
        (plain && !login.is_empty()).then(|| login.to_owned())
    })
}

/// A merge request's number and page.
fn merge_request(json: &Value, repo: &str) -> Option<PrInfo> {
    Some(PrInfo {
        number: json["iid"].as_u64()?,
        url: scrub(json["web_url"].as_str()?),
        repo: repo.to_owned(),
    })
}

/// A merge request's state; its checks come from its pipeline's jobs.
fn mr_status(json: &Value) -> Result<PrStatus> {
    let state = match json["state"].as_str() {
        Some("opened" | "locked") => PrState::Open,
        Some("closed") => PrState::Closed,
        Some("merged") => PrState::Merged,
        _ => return Err(garbled("glab api")),
    };
    let text = |key: &str| {
        json[key]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    Ok(PrStatus {
        state,
        draft: json["draft"].as_bool().unwrap_or(false),
        url: text("web_url").map(|u| scrub(&u)).unwrap_or_default(),
        head: text("sha").unwrap_or_default(),
        checks: Vec::new(),
        review_decision: None,
        merge_state: text("detailed_merge_status"),
    })
}

/// A pipeline job as a check; its id is what `failed_log` reads.
fn job(item: &Value) -> PrCheck {
    let allowed = item["allow_failure"].as_bool().unwrap_or(false);
    let state = match item["status"].as_str().unwrap_or_default() {
        "success" => CheckState::Passed,
        "failed" if allowed => CheckState::Skipped,
        "failed" | "canceled" | "canceling" => CheckState::Failed,
        "skipped" | "manual" => CheckState::Skipped,
        _ => CheckState::Pending,
    };
    PrCheck {
        name: item["name"].as_str().unwrap_or_default().to_owned(),
        state,
        url: item["web_url"].as_str().map(scrub),
        run: item["id"].as_u64(),
    }
}

/// GitLab's project facts: squash per `squash_option`, push from
/// Developer up. `merge_method` (merge commit, fast-forward or rebase)
/// is the project's own and applies to every merge, so it is not a
/// method to choose: a fast-forward project refuses a branch behind its
/// base, and the core brings it in as for any refused merge.
fn project_facts(json: &Value) -> RepoFacts {
    let squash = json["squash_option"].as_str().unwrap_or("default_off");
    let methods = match squash {
        "never" => vec![MergeMethod::Merge],
        "always" => vec![MergeMethod::Squash],
        "default_on" => vec![MergeMethod::Squash, MergeMethod::Merge],
        _ => vec![MergeMethod::Merge, MergeMethod::Squash],
    };
    let level = |key: &str| {
        json["permissions"][key]["access_level"]
            .as_u64()
            .unwrap_or(0)
    };
    RepoFacts {
        private: matches!(json["visibility"].as_str(), Some("private" | "internal")),
        methods,
        auto_merge: true,
        deletes_branch: json["remove_source_branch_after_merge"]
            .as_bool()
            .unwrap_or(false),
        can_push: level("project_access").max(level("group_access")) >= DEVELOPER,
    }
}

/// `title` without GitLab's draft mark; `None` when it has none.
fn undrafted(title: &str) -> Option<&str> {
    let title = title.trim_start();
    let lower = title.to_ascii_lowercase();
    ["draft:", "[draft]", "(draft)"]
        .iter()
        .find(|mark| lower.starts_with(**mark))
        .map(|mark| title[mark.len()..].trim_start())
}

/// The notes of `discussions`, oldest first, each with its author's id
/// (whose access the caller looks up). GitLab's own system notes are
/// left out.
fn discussions(json: &Value, page: &str) -> Result<Vec<(u64, PrComment)>> {
    let list = json.as_array().ok_or_else(|| garbled("glab api"))?;
    let mut found = Vec::new();
    for discussion in list {
        let Some(thread) = discussion["id"].as_str() else {
            continue;
        };
        for note in discussion["notes"].as_array().into_iter().flatten() {
            let (Some(id), Some(author)) = (note["id"].as_u64(), note["author"]["id"].as_u64())
            else {
                continue;
            };
            if note["system"].as_bool().unwrap_or(false) {
                continue;
            }
            let position = &note["position"];
            let line = position["new_line"]
                .as_u64()
                .or_else(|| position["old_line"].as_u64());
            let path = position["new_path"]
                .as_str()
                .or_else(|| position["old_path"].as_str());
            let at = note["created_at"].as_str().unwrap_or_default().to_owned();
            let comment = PrComment {
                id: format!("note:{thread}:{id}"),
                author: note["author"]["username"]
                    .as_str()
                    .unwrap_or("ghost")
                    .to_owned(),
                can_write: false,
                path: path.map(str::to_owned),
                line: line.and_then(|l| u32::try_from(l).ok()),
                body: cut(
                    scrub(note["body"].as_str().unwrap_or_default().trim()),
                    COMMENT_BYTES,
                ),
                url: Some(format!("{page}#note_{id}")),
                resolved: note["resolved"].as_bool().unwrap_or(false),
            };
            found.push((at, author, comment));
        }
    }
    // GitLab's times are all in one format and zone: they sort as text.
    found.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(found.into_iter().map(|(_, a, c)| (a, c)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_and_login_are_read_from_glabs_own_lines() {
        assert_eq!(
            glab_version("glab 1.48.0 (2024-10-30)\n").as_deref(),
            Some("1.48.0")
        );
        assert_eq!(
            glab_version("glab version 1.36.0 (2024-01-01)").as_deref(),
            Some("1.36.0")
        );
        assert_eq!(glab_version("other"), None);
        let auth = "gitlab.com\n  \u{2713} Logged in to gitlab.com as octo (/home/o/.config/glab-cli/config.yml)\n  \
                    \u{2713} Token: **************************\n";
        assert_eq!(glab_login(auth, "gitlab.com").as_deref(), Some("octo"));
        assert_eq!(glab_login(auth, "gitlab.example.com"), None);
        assert_eq!(
            glab_login("x Logged in to gitlab.com as  ", "gitlab.com"),
            None
        );
    }

    #[test]
    fn note_ids_name_a_discussion_and_a_note_only() {
        let hex = "a".repeat(40);
        assert_eq!(note_id(&format!("note:{hex}:12")), Some((hex.as_str(), 12)));
        for no in [
            format!("note:{hex}:"),
            format!("note:{hex}:1/2"),
            format!("note:{}:1", "a".repeat(39)),
            format!("note:../{}:1", "a".repeat(37)),
            format!("line:{hex}:1"),
            "comment:5".to_owned(),
        ] {
            assert_eq!(note_id(&no), None, "{no}");
        }
    }

    #[test]
    fn project_facts_follow_the_squash_option_and_access_level() {
        let json: Value = serde_json::from_str(
            r#"{"visibility":"private","squash_option":"default_on",
                "remove_source_branch_after_merge":true,
                "permissions":{"project_access":null,"group_access":{"access_level":30}}}"#,
        )
        .unwrap_or_default();
        let facts = project_facts(&json);
        assert_eq!(facts.methods, [MergeMethod::Squash, MergeMethod::Merge]);
        assert!(facts.private && facts.deletes_branch && facts.can_push);
        let json: Value = serde_json::from_str(
            r#"{"visibility":"public","squash_option":"never",
                "permissions":{"project_access":{"access_level":20}}}"#,
        )
        .unwrap_or_default();
        let facts = project_facts(&json);
        assert_eq!(facts.methods, [MergeMethod::Merge]);
        assert!(!facts.private && !facts.can_push);
        let silent: Value = serde_json::from_str("{}").unwrap_or_default();
        assert!(!project_facts(&silent).private);
    }

    #[test]
    fn a_draft_mark_is_taken_off_the_title_only_at_its_start() {
        assert_eq!(undrafted("Draft: Fix login"), Some("Fix login"));
        assert_eq!(undrafted("[Draft] Fix"), Some("Fix"));
        assert_eq!(undrafted("(draft)Fix"), Some("Fix"));
        assert_eq!(undrafted("  Draft: Fix"), Some("Fix"));
        assert_eq!(undrafted("Fix the Draft: parser"), None);
    }

    #[test]
    fn a_merge_requests_jobs_map_to_checks() {
        let jobs: Value = serde_json::from_str(
            r#"[{"id":1,"name":"test","status":"failed","web_url":"https://u:t@gitlab.com/g/p/-/jobs/1"},
                {"id":2,"name":"lint","status":"success"},
                {"id":3,"name":"flaky","status":"failed","allow_failure":true},
                {"id":4,"name":"e2e","status":"running"},
                {"id":5,"name":"deploy","status":"manual"},
                {"id":6,"name":"old","status":"canceled"}]"#,
        )
        .unwrap_or_default();
        let checks: Vec<PrCheck> = jobs.as_array().into_iter().flatten().map(job).collect();
        insta::assert_json_snapshot!(checks);
        let mr: Value = serde_json::from_str(
            r#"{"state":"opened","draft":true,"web_url":"https://gitlab.com/g/p/-/merge_requests/4",
                "sha":"abc","detailed_merge_status":"ci_still_running"}"#,
        )
        .unwrap_or_default();
        let status = mr_status(&mr).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!((status.state, status.draft), (PrState::Open, true));
        assert_eq!(status.merge_state.as_deref(), Some("ci_still_running"));
        assert!(mr_status(&Value::Null).is_err());
    }

    #[test]
    fn discussions_read_oldest_first_without_system_notes() {
        let hex = "b".repeat(40);
        let json: Value = serde_json::from_str(&format!(
            r#"[{{"id":"{hex}","notes":[
                {{"id":7,"author":{{"id":3,"username":"rev"}},"body":"Rename https://x:tok@h.example/a",
                  "created_at":"2026-12-11T10:00:02Z","resolved":true,
                  "position":{{"new_path":"src/a.rs","new_line":4}}}},
                {{"id":8,"author":{{"id":1,"username":"gitlab"}},"body":"added 1 commit","system":true,
                  "created_at":"2026-12-11T10:00:03Z"}}]}},
              {{"id":"{}","notes":[
                {{"id":9,"author":{{"id":4,"username":"me"}},"body":"Looks good",
                  "created_at":"2026-12-11T10:00:01Z"}}]}}]"#,
            "c".repeat(40)
        ))
        .unwrap_or_default();
        let found = discussions(&json, "https://gitlab.com/g/p/-/merge_requests/4");
        let found = found.unwrap_or_else(|e| panic!("{e:?}"));
        let authors: Vec<u64> = found.iter().map(|(a, _)| *a).collect();
        assert_eq!(authors, [4, 3]);
        let comments: Vec<PrComment> = found.into_iter().map(|(_, c)| c).collect();
        insta::assert_json_snapshot!(comments);
    }
}
