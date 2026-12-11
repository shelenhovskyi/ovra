//! Which forge a host is (`docs/specs/pr-first.md`, "The forge for each
//! host"): `github.com` is GitHub and `gitlab.com` GitLab; any other host
//! is the one whose CLI is signed in to it (`gh` asked first, then
//! `glab`), remembered for the run. A host neither knows is GitHub's, as
//! before GitLab: its calls fail as `gh` answers them.

use std::path::Path;

use ovra_services::Result;
use ovra_services::protocol::pr::ForgeKind;
use ovra_services::protocol::{ErrorCode, ProtocolError};

use crate::run::run_without;
use crate::{GhForge, parse, remote_url};

/// Tokens the environment may hold for any host. A question about a
/// host Ovra does not know yet runs without them: glab or gh would check
/// such a token against that host, which may be no forge of theirs.
const HOST_TOKENS: [&str; 5] = [
    "GH_ENTERPRISE_TOKEN",
    "GITHUB_ENTERPRISE_TOKEN",
    "GITLAB_TOKEN",
    "GITLAB_ACCESS_TOKEN",
    "OAUTH_TOKEN",
];

impl GhForge {
    /// The forge `host` is; `None` when no CLI is signed in to it, or
    /// when `host` is no plain host name (never passed to a CLI then).
    /// Both answers are remembered for the run; `fresh` (a `status`
    /// call, which the person's sign-in prompts) asks again about a host
    /// that was no forge's.
    pub(crate) async fn kind_of(&self, root: &Path, host: &str, fresh: bool) -> Option<ForgeKind> {
        // Callers pass checked hosts; this keeps the rule here as well.
        if !parse::host_name(host) || !host.contains('.') {
            return None;
        }
        match host {
            "github.com" => return Some(ForgeKind::Github),
            "gitlab.com" => return Some(ForgeKind::Gitlab),
            _ => {}
        }
        if let Some(known) = self.kinds.lock().ok()?.get(host).copied()
            && (known.is_some() || !fresh)
        {
            return known;
        }
        let programs = self.programs();
        let mut found = None;
        if let Some(gh) = &programs.gh {
            let args = [
                "auth",
                "status",
                "--active",
                "--hostname",
                host,
                "--json",
                "hosts",
            ];
            let asked = run_without(gh, root, "gh auth status", &args, &HOST_TOKENS).await;
            if asked.is_ok_and(|out| parse::gh_auth(&out.stdout, host).1) {
                found = Some(ForgeKind::Github);
            }
        }
        if let (None, Some(glab)) = (found, &programs.glab) {
            let args = ["auth", "status", "--hostname", host];
            let asked = run_without(glab, root, "glab auth status", &args, &HOST_TOKENS).await;
            if asked.is_ok_and(|out| crate::gitlab::signed_in(&out, host)) {
                found = Some(ForgeKind::Gitlab);
            }
        }
        if let Ok(mut kinds) = self.kinds.lock() {
            kinds.insert(host.to_owned(), found);
        }
        found
    }

    /// The forge of a repository named `HOST/...`, once the name was
    /// checked: nothing unchecked reaches a CLI.
    pub(crate) async fn repo_kind(&self, root: &Path, repo: &str) -> Result<ForgeKind> {
        // A GitHub name is also a valid GitLab one: the call checks its own.
        parse::project_name(repo)?;
        let host = repo.split('/').next().unwrap_or_default();
        Ok(self.kind_of(root, host, false).await.unwrap_or_default())
    }

    /// The GitLab project `remote`'s URL names, when its host is GitLab;
    /// `None` for any other forge.
    pub(crate) async fn gitlab_project(&self, root: &Path, remote: &str) -> Result<Option<String>> {
        parse::remote(remote)?;
        let url = remote_url(&self.git()?, root, remote).await?;
        let Some(host) = url.as_deref().and_then(parse::host) else {
            return Ok(None);
        };
        if self.kind_of(root, &host, false).await != Some(ForgeKind::Gitlab) {
            return Ok(None);
        }
        url.as_deref()
            .and_then(parse::project)
            .map(Some)
            .ok_or_else(|| {
                ProtocolError::new(
                    ErrorCode::BadRequest,
                    "the remote's URL names no project, such as gitlab.com/group/project",
                )
            })
    }

    /// Refuses a call GitLab does not have in this round (issues and
    /// event schedules).
    pub(crate) async fn github_only(&self, root: &Path, remote: &str) -> Result<()> {
        if self.gitlab_project(root, remote).await?.is_some() {
            return Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "issues and schedules work with GitHub only for now",
            ));
        }
        Ok(())
    }
}
