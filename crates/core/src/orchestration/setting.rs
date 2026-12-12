//! The setup changed in words (`docs/specs/coordinator-setup.md` section
//! 7): the Coordinator ends its answer with `SET <key> <value>` lines,
//! Ovra shows them as one card, and the person's Apply makes them as the
//! setup page would. The Coordinator never changes a setting itself.

use super::{Result, conflict, coordinator, not_found};
use crate::Core;
use crate::protocol::coordinator::{CoordinatorRequest, Decides, Said};
use crate::protocol::projects::ProjectId;
use crate::protocol::team::{
    AfterKeep, Computer, Lands, MergeRule, Pace, QuietHours, Reports, Setting, Setup, TeamRequest,
};
use crate::protocol::{Request, Response};

/// The label of a proposed change.
pub(super) const SET: &str = "SET ";

/// The most changes one answer proposes.
const PER_ANSWER: usize = 8;

/// `answer` without its `SET` lines, and the changes they propose. A line
/// with an unknown key or value stays in the answer, as does one quoted in
/// a code block.
pub(super) fn proposed(answer: &str) -> (String, Vec<Setting>) {
    let mut changes = Vec::new();
    let mut kept = Vec::new();
    let mut fenced = false;
    for line in answer.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        let bare = line.trim().trim_matches('`');
        let change = (!fenced)
            .then(|| bare.strip_prefix(SET))
            .flatten()
            .and_then(parse);
        match change {
            Some(change) if changes.len() < PER_ANSWER => changes.push(change),
            Some(_) => {}
            None => kept.push(line),
        }
    }
    let answer = if changes.is_empty() {
        answer.to_owned()
    } else {
        kept.join("\n").trim().to_owned()
    };
    (answer, changes)
}

/// `<key> <value>`, as the role text lists them.
fn parse(line: &str) -> Option<Setting> {
    let (key, value) = line.trim().split_once(' ')?;
    let value = value.trim();
    let off = |v: &str| matches!(v, "off" | "none");
    let template = |v: &str| -> Option<Option<String>> {
        let ok = !v.is_empty()
            && v.len() <= 40
            && v.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        ok.then(|| Some(v.to_owned()))
    };
    let number = |v: &str, allowed: &[u8]| -> Option<Option<u8>> {
        if off(v) {
            return Some(None);
        }
        let n: u8 = v.trim_end_matches(['%', 'h']).parse().ok()?;
        allowed.contains(&n).then_some(Some(n))
    };
    Some(match key {
        "decides" => Setting::Decides {
            decides: match value {
                "asks" => Decides::Asks,
                "balanced" => Decides::Balanced,
                "alone" => Decides::Alone,
                _ => return None,
            },
        },
        "pace" => Setting::Pace {
            pace: match value {
                "lite" => Pace::Lite,
                "economy" => Pace::Economy,
                "standard" => Pace::Standard,
                "max" => Pace::Max,
                "ultra" => Pace::Ultra,
                _ => return None,
            },
        },
        "computer" => Setting::Computer {
            computer: match value {
                "light" => Computer::Light,
                "balanced" => Computer::Balanced,
                "most" => Computer::Most,
                _ => return None,
            },
        },
        "parts" => Setting::Parts {
            template: if value == "claude" {
                None
            } else {
                template(value)?
            },
        },
        "checks" => Setting::Checks {
            template: if off(value) { None } else { template(value)? },
        },
        "reports" => Setting::Reports {
            reports: match value {
                "steps" => Reports::Steps,
                "ends" => Reports::Ends,
                "daily" => Reports::Daily,
                _ => return None,
            },
        },
        "quiet" => Setting::Quiet {
            quiet: if off(value) {
                None
            } else {
                let (from, to) = value.split_once('-')?;
                let (from, to) = (from.trim(), to.trim());
                let times = crate::schedules::time::parse;
                (times(from).is_some() && times(to).is_some() && from != to)
                    .then(|| QuietHours {
                        from: from.to_owned(),
                        to: to.to_owned(),
                    })?
                    .into()
            },
        },
        "check_in" => Setting::CheckIn {
            hours: number(value, &[1, 2, 4])?,
        },
        "leave_for_me" => Setting::LeaveForMe {
            percent: number(value, &[10, 20, 30])?,
        },
        "after_keep" => Setting::AfterKeep {
            after_keep: match value {
                "nothing" => AfterKeep::Nothing,
                "commit" => AfterKeep::Commit,
                "push" => AfterKeep::Push,
                "pull_request" => AfterKeep::PullRequest,
                _ => return None,
            },
        },
        "lands" => Setting::Lands {
            lands: match value {
                "default" => None,
                "auto" => Some(Lands::Auto),
                "pull_request" => Some(Lands::PullRequest),
                "keep" => Some(Lands::Keep),
                _ => return None,
            },
        },
        "merge" => Setting::Merge {
            merge: match value {
                "ask" => MergeRule::Ask,
                "unless_risky" => MergeRule::UnlessRisky,
                "when_green" => MergeRule::WhenGreen,
                _ => return None,
            },
        },
        "at_limit" => Setting::AtLimit {
            template: if value == "wait" {
                None
            } else {
                template(value)?
            },
        },
        _ => return None,
    })
}

/// The person's Apply on line `id`: every change at once, or none when the
/// setup page would refuse one.
pub(super) async fn apply(
    core: &Core,
    project: &ProjectId,
    id: u64,
    time_zone: Option<String>,
) -> Result<()> {
    let entries = coordinator::entries(core, project);
    let applied = |id: u64| {
        entries
            .iter()
            .any(|e| matches!(e.said, Said::Applied { settings } if settings == id))
    };
    // A skill drafted by Home's or a group's Coordinator: saved as the
    // person's own, only as a new one (`docs/specs/settings-requests.md`).
    let skill = entries.iter().find_map(|e| match &e.said {
        Said::Skill {
            project,
            name,
            text,
            ..
        } if e.id == id => Some((project.clone(), name.clone(), text.clone())),
        _ => None,
    });
    if let Some((account_of, name, text)) = skill {
        if applied(id) {
            return Err(conflict("this skill was saved already"));
        }
        let write = crate::protocol::catalog::CatalogRequest::WritePersonal {
            project: account_of,
            path: format!("skills/{name}/SKILL.md"),
            text,
            expected_mtime_ms: None,
            create: true,
        };
        send(core, Request::Catalog(write)).await?;
        coordinator::say(core, project, Said::Applied { settings: id });
        return Ok(());
    }
    let changes = entries
        .iter()
        .find_map(|e| match &e.said {
            Said::Settings { changes, .. } if e.id == id => Some(changes.clone()),
            _ => None,
        })
        .ok_or_else(|| not_found("no proposed change on that line"))?;
    if applied(id) {
        return Err(conflict("these changes were applied already"));
    }
    let setup = match send(
        core,
        Request::Team(TeamRequest::Get {
            project: project.clone(),
        }),
    )
    .await?
    {
        Response::Team(crate::protocol::team::TeamResponse::Setup(setup)) => setup,
        _ => return Err(not_found("the project's setup")),
    };
    let Setup {
        mut steps,
        mut more,
        ..
    } = setup.clone();
    let mut rest = Vec::new();
    for change in changes {
        match change {
            Setting::Parts { template } => steps.parts = template,
            Setting::Checks { template } => steps.checks = template,
            Setting::Reports { reports } => more.reports = reports,
            Setting::Quiet { quiet } => more.quiet = quiet,
            Setting::CheckIn { hours } => more.check_in_after = hours,
            Setting::LeaveForMe { percent } => more.leave_for_me = percent,
            Setting::AfterKeep { after_keep } => more.after_keep = after_keep,
            Setting::Lands { lands } => more.lands = lands,
            Setting::Merge { merge } => more.merge = Some(merge),
            Setting::AtLimit { template } => more.at_limit = template,
            other => rest.push(other),
        }
    }
    let zoned = more.reports == Reports::Daily || more.quiet.is_some();
    if zoned && more.time_zone.is_none() {
        more.time_zone = time_zone;
    }
    // The ones that can be refused first, so a refusal changes nothing.
    if steps != setup.steps {
        send(
            core,
            Request::Team(TeamRequest::SetSteps {
                project: project.clone(),
                steps,
            }),
        )
        .await?;
    }
    if more != setup.more {
        send(
            core,
            Request::Team(TeamRequest::SetMore {
                project: project.clone(),
                more,
            }),
        )
        .await?;
    }
    for change in rest {
        let request = match change {
            Setting::Pace { pace } => Request::Team(TeamRequest::SetPace {
                project: project.clone(),
                pace,
            }),
            Setting::Computer { computer } => Request::Team(TeamRequest::SetComputer { computer }),
            Setting::Decides { decides } => Request::Coordinator(CoordinatorRequest::SetDecides {
                project: project.clone(),
                decides,
            }),
            _ => continue,
        };
        send(core, request).await?;
    }
    coordinator::say(core, project, Said::Applied { settings: id });
    Ok(())
}

/// A request as the person's own, from inside one.
async fn send(core: &Core, request: Request) -> Result<Response> {
    Box::pin(core.handle(request)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_lines_leave_the_answer_and_unknown_ones_stay() {
        let (answer, changes) = proposed(
            "I would split it.\nSET pace max\n`SET parts builder`\nSET quiet 22:00-08:00\n\
             SET check_in 2h\nSET pace fastest\nSET model haiku",
        );
        assert_eq!(
            answer,
            "I would split it.\nSET pace fastest\nSET model haiku"
        );
        assert_eq!(
            changes,
            [
                Setting::Pace { pace: Pace::Max },
                Setting::Parts {
                    template: Some("builder".into())
                },
                Setting::Quiet {
                    quiet: Some(QuietHours {
                        from: "22:00".into(),
                        to: "08:00".into()
                    })
                },
                Setting::CheckIn { hours: Some(2) },
            ]
        );
        let quoted = "Write:\n```\nSET pace max\n```";
        assert_eq!(proposed(quoted), (quoted.to_owned(), Vec::new()));
        for bad in [
            "SET parts ../x",
            "SET quiet 22:00-22:00",
            "SET leave_for_me 50",
        ] {
            assert!(proposed(bad).1.is_empty(), "{bad}");
        }
        assert_eq!(
            proposed("SET checks off\nSET at_limit wait").1,
            [
                Setting::Checks { template: None },
                Setting::AtLimit { template: None }
            ]
        );
    }

    #[test]
    fn where_tasks_land_is_said_in_one_set_line() {
        assert_eq!(
            proposed("SET lands pull_request\nSET lands default\nSET lands keep").1,
            [
                Setting::Lands {
                    lands: Some(Lands::PullRequest)
                },
                Setting::Lands { lands: None },
                Setting::Lands {
                    lands: Some(Lands::Keep)
                },
            ]
        );
        assert!(proposed("SET lands github").1.is_empty());
    }

    #[test]
    fn the_merge_agreement_is_said_in_one_set_line() {
        assert_eq!(
            proposed("SET merge unless_risky\nSET merge ask").1,
            [
                Setting::Merge {
                    merge: MergeRule::UnlessRisky
                },
                Setting::Merge {
                    merge: MergeRule::Ask
                },
            ]
        );
        assert!(proposed("SET merge always").1.is_empty());
    }
}
