//! What an import adds to the agent settings and groups
//! (`docs/specs/export-import.md`): what is here wins, and only the
//! imported projects' own choices come in.

use std::collections::BTreeMap;

use crate::protocol::agents::AgentSettings;
use crate::protocol::projects::{Groups, ProjectId};
use crate::protocol::schedules::ScheduleId;

/// Adds the export's templates not here by name, and the imported
/// projects' schedules (paused, without full access, numbered here) and
/// per-project choices.
/// Accounts, agent paths, limits and switches stay this computer's.
pub(super) fn agents(here: &mut AgentSettings, from: AgentSettings, added: &[ProjectId]) {
    for template in from.templates {
        if !here.templates.iter().any(|t| t.name == template.name) {
            here.templates.push(template);
        }
    }
    for mut schedule in from.schedules {
        if !added.contains(&schedule.project) {
            continue;
        }
        here.schedules_made += 1;
        schedule.id = ScheduleId(format!("sc{}", here.schedules_made));
        schedule.paused = true;
        // Full access is granted here, not brought in.
        schedule.draft.bypass = false;
        schedule.next_ms = None;
        schedule.last = None;
        schedule.last_session = None;
        schedule.seen = None;
        here.schedules.push(schedule);
    }
    add_for(&mut here.decides, from.decides, added);
    add_for(&mut here.plans, from.plans, added);
    add_for(&mut here.team, from.team, added);
    add_for(&mut here.pace, from.pace, added);
}

fn add_for<V>(
    here: &mut BTreeMap<ProjectId, V>,
    from: BTreeMap<ProjectId, V>,
    added: &[ProjectId],
) {
    for (project, value) in from {
        if added.contains(&project) {
            here.entry(project).or_insert(value);
        }
    }
}

/// Each export group's imported projects as a new group here, with its
/// name; a group with none of them stays out.
pub(super) fn groups(here: &mut Groups, from: Groups, added: &[ProjectId]) {
    for group in from.list {
        let projects: Vec<ProjectId> = group
            .projects
            .into_iter()
            .filter(|p| added.contains(p))
            .collect();
        if projects.is_empty() {
            continue;
        }
        let read_only = group
            .read_only
            .into_iter()
            .filter(|p| projects.contains(p))
            .collect();
        if let Ok(made) = crate::groups::create(here, &group.name, projects)
            && let Some(kept) = here.list.iter_mut().find(|g| g.id == made.id)
        {
            kept.read_only = read_only;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::projects::{Group, GroupId};
    use crate::protocol::schedules::Schedule;

    fn id(s: &str) -> ProjectId {
        ProjectId(s.to_owned())
    }

    fn schedule(id: &str, project: &str) -> Schedule {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "project": project,
            "name": "Nightly",
            "prompt": "check",
            "bypass": true,
            "next_ms": 5,
        }))
        .unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn only_the_imported_projects_own_choices_come_in() {
        let mut here = AgentSettings {
            max_working: Some(2),
            schedules_made: 4,
            ..AgentSettings::default()
        };
        here.decides.insert(id("here"), Default::default());
        let mut from = AgentSettings {
            max_working: Some(8),
            schedules: vec![schedule("sc1", "new"), schedule("sc2", "here")],
            ..AgentSettings::default()
        };
        from.plans.insert(id("new"), true);
        from.plans.insert(id("here"), true);
        agents(&mut here, from, &[id("new")]);
        assert_eq!(here.max_working, Some(2));
        assert_eq!(here.plans, BTreeMap::from([(id("new"), true)]));
        assert_eq!(here.schedules.len(), 1);
        let kept = &here.schedules[0];
        assert_eq!(kept.id, ScheduleId("sc5".into()));
        assert!(kept.paused && !kept.draft.bypass);
        assert_eq!(kept.next_ms, None);
    }

    #[test]
    fn a_group_comes_in_with_its_imported_projects_only() {
        let mut here = Groups {
            next: 1,
            list: vec![Group {
                id: GroupId("g1".into()),
                name: "Mine".into(),
                projects: vec![id("here")],
                read_only: Vec::new(),
            }],
        };
        let from = Groups {
            next: 2,
            list: vec![
                Group {
                    id: GroupId("g1".into()),
                    name: "Work".into(),
                    projects: vec![id("a"), id("here"), id("b")],
                    read_only: vec![id("b"), id("here")],
                },
                Group {
                    id: GroupId("g2".into()),
                    name: "Old".into(),
                    projects: vec![id("here")],
                    read_only: Vec::new(),
                },
            ],
        };
        groups(&mut here, from, &[id("a"), id("b")]);
        assert_eq!(here.list.len(), 2);
        assert_eq!(here.list[0].projects, [id("here")]);
        let work = &here.list[1];
        assert_eq!((work.id.0.as_str(), work.name.as_str()), ("g2", "Work"));
        assert_eq!(work.projects, [id("a"), id("b")]);
        assert_eq!(work.read_only, [id("b")]);
    }
}
