//! A solo task's branch starts as the placeholder `ovra/<task>/agent`: the
//! task has no name yet when its copy is made. Once it has one (the
//! agent's from its first turn, or the person's own), the branch takes it,
//! once: `ovra/t12/fix-safari-export`, which is what a pull request or the
//! person's branch list then shows. Never a branch that was pushed or
//! published (its name is known elsewhere), never a lead's part (the lead
//! named those) and never a branch that is not the placeholder: the
//! person's own branches are never touched (from Orca's first-work branch
//! rename, item G1 of the 2026-12-11 comparison).

use std::path::PathBuf;

use super::tasks::SOLO;
use crate::Core;
use crate::protocol::agents::SessionId;
use crate::protocol::orchestration::{OrchestrationEvent, TaskId};

/// The longest name part a branch takes from a title.
const MAX_SLUG: usize = 40;

/// What a solo task's branch is called until its task has a name.
pub(super) fn placeholder(task: &TaskId) -> String {
    format!("ovra/{}/{SOLO}", task.0)
}

/// `session`'s task got the name `title`: its branch takes it, if it is a
/// solo task whose branch is still the placeholder and was never pushed.
/// Runs in the background; any doubt leaves the branch as it is.
pub(crate) fn named(core: &Core, session: &SessionId, title: &str) {
    let Some(slug) = slug(title) else { return };
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let (core, session) = (core.downgrade(), session.clone());
    runtime.spawn(async move {
        if let Some(core) = core.upgrade() {
            rename(&core, &session, &slug).await;
        }
    });
}

async fn rename(core: &Core, session: &SessionId, slug: &str) {
    let found = {
        let state = core.orchestration_state();
        let guard = state.lock();
        guard.tasks.iter().find_map(|t| {
            let w = t.workers.iter().find(|w| &w.session == session)?;
            let ours = t.solo && w.name == SOLO && w.branch == placeholder(&t.id);
            // Anything of it on a remote: its name is known there.
            let pushed = guard.reviews.iter().any(|r| {
                &r.session == session
                    && (r.pull_request.is_some()
                        || r.published_from.is_some()
                        || r.pending_push.is_some()
                        || r.agent_pushed.is_some())
            });
            (ours && !pushed && !t.cleaned.contains(session)).then(|| {
                (
                    t.project.clone(),
                    t.id.clone(),
                    w.branch.clone(),
                    PathBuf::from(&w.worktree),
                )
            })
        })
    };
    let Some((project, task, from, dir)) = found else {
        return;
    };
    let Ok(root) = core.root(&project) else {
        return;
    };
    let to = format!("ovra/{}/{slug}", task.0);
    let renamed = core
        .worktrees()
        .rename_branch(root, dir, from.clone(), to.clone())
        .await;
    if let Err(e) = renamed {
        tracing::info!(task = %task.0, "the task's branch keeps its first name: {}", e.message);
        return;
    }
    let state = core.orchestration_state();
    let mut guard = state.lock();
    let Some(worker) = guard
        .tasks
        .iter_mut()
        .find(|t| t.id == task)
        .and_then(|t| t.workers.iter_mut().find(|w| &w.session == session))
    else {
        return;
    };
    if worker.branch == from {
        worker.branch = to;
        state.save(&guard);
        drop(guard);
        core.emit(OrchestrationEvent::Changed { project, task });
    }
}

/// `title` as a branch name's last part: lowercase ASCII words joined by
/// `-`, Cyrillic written in Latin letters, at most [`MAX_SLUG`] characters
/// cut between words; `None` when nothing is left.
pub(super) fn slug(title: &str) -> Option<String> {
    let mut out = String::new();
    for c in title.chars().flat_map(char::to_lowercase) {
        match latin(c) {
            Some(l) => out.push_str(l),
            None if c.is_ascii_alphanumeric() => out.push(c),
            // Apostrophes join a word (in Ukrainian as in English `don't`).
            None if matches!(c, '\'' | '\u{2019}' | '\u{2bc}') => {}
            None => out.push('-'),
        }
    }
    let words: Vec<&str> = out.split('-').filter(|w| !w.is_empty()).collect();
    let mut slug = String::new();
    for word in words {
        let more = usize::from(!slug.is_empty()) + word.len();
        if slug.len() + more > MAX_SLUG {
            if slug.is_empty() {
                slug.push_str(&word[..MAX_SLUG]);
            }
            break;
        }
        if !slug.is_empty() {
            slug.push('-');
        }
        slug.push_str(word);
    }
    // A name Ovra uses itself, or one git would read otherwise.
    let ours = matches!(
        slug.as_str(),
        "agent" | "person" | "coordinator" | "ovra" | "you"
    );
    (!slug.is_empty() && !ours).then_some(slug)
}

/// Ukrainian and Russian letters in Latin ones (Ukraine's 2010 table,
/// simplified: no rules by position).
fn latin(c: char) -> Option<&'static str> {
    const FROM_A: [&str; 32] = [
        "a", "b", "v", "h", "d", "e", "zh", "z", "y", "i", "k", "l", "m", "n", "o", "p", "r", "s",
        "t", "u", "f", "kh", "ts", "ch", "sh", "shch", "", "y", "", "e", "iu", "ia",
    ];
    match c {
        '\u{430}'..='\u{44f}' => FROM_A.get(c as usize - 0x430).copied(),
        '\u{451}' => Some("e"),
        '\u{454}' => Some("ie"),
        '\u{456}' | '\u{457}' => Some("i"),
        '\u{491}' => Some("g"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_become_short_branch_names() {
        assert_eq!(
            slug("Fix the Safari export button").as_deref(),
            Some("fix-the-safari-export-button")
        );
        // "Fix the export button" in Ukrainian.
        let uk = "\u{412}\u{438}\u{43f}\u{440}\u{430}\u{432}\u{438}\u{442}\u{438} \u{43a}\u{43d}\u{43e}\u{43f}\u{43a}\u{443} \u{435}\u{43a}\u{441}\u{43f}\u{43e}\u{440}\u{442}\u{443}";
        assert_eq!(slug(uk).as_deref(), Some("vypravyty-knopku-eksportu"));
        assert_eq!(
            slug("  Don't   break: v2.1!  ").as_deref(),
            Some("dont-break-v2-1")
        );
        let long = slug("Move every setting of the access page into one shared place");
        assert_eq!(
            long.as_deref(),
            Some("move-every-setting-of-the-access-page")
        );
        assert!(long.is_some_and(|s| s.len() <= MAX_SLUG));
    }

    #[test]
    fn nothing_usable_or_ovras_own_words_keep_the_placeholder() {
        for title in ["", "!!!", "\u{4f60}\u{597d}", "Agent", "you"] {
            assert_eq!(slug(title), None, "{title}");
        }
    }
}
