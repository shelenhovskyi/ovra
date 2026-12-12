//! `reply_on_pr`: an agent of a task replies to a comment Ovra handed it
//! from the task's pull request (`docs/specs/pr-first.md`, "Replies on the
//! server"). Under the project's `More.replies` Ovra posts it on the server
//! as the person, signed as an agent's, with a line in the audit log;
//! otherwise it waits on the task for the person's Post.

use serde::{Deserialize, Serialize};

use super::super::{Result, conflict, forbidden, publish};
use super::comments::SIGNED;
use super::with;
use crate::Core;
use crate::protocol::audit::AuditEvent;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::ToolCaller;

/// The longest reply, in characters.
const MAX_CHARS: usize = 8000;

/// Replies waiting for the person, the newest.
const DRAFTS: usize = 50;

/// A reply that waits for the person's Post.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(in super::super) struct Draft {
    /// The comment it answers, by the id Ovra handed the agent.
    pub(in super::super) comment: String,
    /// The reply as it would be posted, signed.
    pub(in super::super) body: String,
}

/// What became of a reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplyDone {
    /// Posted on the server.
    Posted,
    /// Waits on the task for the person's Post.
    Waits,
}

impl Core {
    /// `reply_on_pr`: replies `text` to comment `comment` of the caller's
    /// task's pull request.
    pub async fn reply_on_pr(
        &self,
        caller: &ToolCaller,
        comment: &str,
        text: &str,
    ) -> Result<ReplyDone> {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > MAX_CHARS {
            return Err(ProtocolError::new(
                ErrorCode::BadRequest,
                format!("a reply is 1 to {MAX_CHARS} characters"),
            ));
        }
        let task = self
            .orchestration_state()
            .lock()
            .tasks
            .iter()
            .find(|t| {
                t.coordinator == caller.session
                    || t.workers.iter().any(|w| w.session == caller.session)
            })
            .map(|t| t.id.clone())
            .ok_or_else(|| forbidden("only an agent of a task replies on its pull request"))?;
        let Some((landing, holder)) = super::of_task(self, &task) else {
            return Err(conflict("this task has no pull request"));
        };
        let Some(pr) = holder.pull_request.clone() else {
            return Err(conflict("this task has no pull request"));
        };
        if landing.merged {
            return Err(conflict("the task's pull request merged"));
        }
        // Only a comment that reached this task's agent.
        if !landing.comments_handed.iter().any(|c| c == comment) {
            return Err(ProtocolError::new(
                ErrorCode::NotFound,
                "no such comment: reply only to one Ovra sent you from the pull request",
            ));
        }
        let body = format!("{text}\n\n{SIGNED}");
        let posts = self
            .project_store()
            .agent_settings()
            .ok()
            .and_then(|s| s.more.get(&holder.project).map(|m| m.replies))
            .unwrap_or(false);
        if !posts {
            let first = with(self, &task, |l| {
                let first = l.reply_drafts.is_empty();
                l.reply_drafts.retain(|d| d.comment != comment);
                l.reply_drafts.push(Draft {
                    comment: comment.to_owned(),
                    body,
                });
                let over = l.reply_drafts.len().saturating_sub(DRAFTS);
                l.reply_drafts.drain(..over);
                first
            })
            .unwrap_or(false);
            if first {
                let said = format!(
                    "A reply to a comment on #{} waits for your Post.",
                    pr.number
                );
                super::super::board::record(self, &task, said);
            }
            return Ok(ReplyDone::Waits);
        }
        let root = self.root(&holder.project)?;
        self.forge()
            .reply(
                root,
                publish::repo(&pr),
                pr.number,
                comment.to_owned(),
                body,
            )
            .await?;
        let event = AuditEvent::PullRequestReplyPosted {
            review: holder.id.clone(),
            number: pr.number,
            url: pr.url.clone(),
            comment: comment.to_owned(),
        };
        crate::audit::record(self, &holder.project, Some(&caller.session), event);
        Ok(ReplyDone::Posted)
    }
}

/// The person's Post: the reply to comment `comment` that waits on task
/// `task` goes on the server as the person, only while it says `body`,
/// the words they saw; with a line in the audit log.
pub(in super::super) async fn post(
    core: &Core,
    task: &crate::protocol::orchestration::TaskId,
    comment: &str,
    body: &str,
) -> Result<()> {
    let Some((landing, holder)) = super::of_task(core, task) else {
        return Err(conflict("this task has no pull request"));
    };
    let Some(pr) = holder.pull_request.clone() else {
        return Err(conflict("this task has no pull request"));
    };
    if landing.merged {
        return Err(conflict("the task's pull request merged"));
    }
    let root = core.root(&holder.project)?;
    // Taken off the list before it goes, so two presses post it once.
    let claimed = with(core, task, |l| {
        let at = l.reply_drafts.iter().position(|d| d.comment == comment)?;
        if l.reply_drafts[at].body != body {
            return Some(Err(()));
        }
        Some(Ok(l.reply_drafts.remove(at)))
    })
    .flatten();
    let draft = match claimed {
        Some(Ok(draft)) => draft,
        Some(Err(())) => return Err(conflict("the reply changed since you read it; look again")),
        None => {
            return Err(ProtocolError::new(
                ErrorCode::NotFound,
                "no reply to this comment waits on the task",
            ));
        }
    };
    let posted = core
        .forge()
        .reply(
            root,
            publish::repo(&pr),
            pr.number,
            comment.to_owned(),
            body.to_owned(),
        )
        .await;
    if let Err(e) = posted {
        // Back for the person, unless the agent wrote a newer one meanwhile.
        with(core, task, |l| {
            if !l.reply_drafts.iter().any(|d| d.comment == comment) {
                l.reply_drafts.insert(0, draft);
            }
        });
        return Err(e);
    }
    let event = AuditEvent::PullRequestReplyPosted {
        review: holder.id.clone(),
        number: pr.number,
        url: pr.url.clone(),
        comment: comment.to_owned(),
    };
    crate::audit::record(core, &holder.project, None, event);
    Ok(())
}
