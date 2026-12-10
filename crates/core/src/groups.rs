//! Groups of projects (ADR 0038, `docs/specs/project-groups.md`): the open
//! projects the person keeps together. A group only unites them; each
//! project keeps its own Coordinator and tasks.

use std::path::Path;

use crate::protocol::projects::{Group, GroupId, Groups, Project, ProjectId};
use crate::protocol::{ErrorCode, ProtocolError};

/// The longest name a project or a group may have, in characters.
const MAX_NAME: usize = 80;

/// A name as kept: trimmed, one line, not empty, not overlong.
pub(crate) fn checked_name(name: &str) -> Result<String, ProtocolError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(bad("a name cannot be empty"));
    }
    if name.chars().count() > MAX_NAME {
        return Err(bad(&format!("a name has at most {MAX_NAME} characters")));
    }
    if name.chars().any(char::is_control) {
        return Err(bad("a name is one line of plain text"));
    }
    Ok(name.to_owned())
}

fn bad(message: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, message)
}

fn unknown(id: &GroupId) -> ProtocolError {
    ProtocolError::new(ErrorCode::NotFound, format!("group {} not found", id.0))
}

/// Leaves out projects not in `known` and groups left empty.
pub(crate) fn pruned(mut groups: Groups, known: &[ProjectId]) -> Groups {
    for group in &mut groups.list {
        group.projects.retain(|p| known.contains(p));
        let projects = group.projects.clone();
        group.read_only.retain(|p| projects.contains(p));
    }
    groups.list.retain(|g| !g.projects.is_empty());
    groups
}

/// Whether agents only read project `id` (ADR 0038).
pub(crate) fn is_read_only(groups: &Groups, id: &ProjectId) -> bool {
    groups.list.iter().any(|g| g.read_only.contains(id))
}

/// The group project `id` is in: its side of the wall between groups
/// (ADR 0038, amendment 2026-12-10). The projects in no group share one
/// side.
pub(crate) fn group_of<'a>(groups: &'a Groups, id: &ProjectId) -> Option<&'a GroupId> {
    groups
        .list
        .iter()
        .find(|g| g.projects.contains(id))
        .map(|g| &g.id)
}

/// Whether projects `a` and `b` are on two sides of the wall: no agent
/// carries text or work from one to the other by itself.
pub(crate) fn apart(groups: &Groups, a: &ProjectId, b: &ProjectId) -> bool {
    group_of(groups, a) != group_of(groups, b)
}

/// The folders agents on `side` never read or write: those of every
/// project on another side, but for `except` (projects the person joined
/// to the task, `docs/specs/multi-repo.md`) and a folder that holds one
/// of `kept` (the folders this agent works in or reads) or an excepted
/// project's: walling it would wall the agent off its own work, so the
/// sandbox alone keeps that one.
pub(crate) fn walled_roots(
    groups: &Groups,
    projects: &[Project],
    side: Option<&GroupId>,
    kept: &[&Path],
    except: &[ProjectId],
) -> Vec<String> {
    let mut kept: Vec<&Path> = kept.to_vec();
    kept.extend(
        projects
            .iter()
            .filter(|p| except.contains(&p.id))
            .map(|p| Path::new(&p.root)),
    );
    projects
        .iter()
        .filter(|p| group_of(groups, &p.id) != side && !except.contains(&p.id))
        .filter(|p| {
            !kept
                .iter()
                .any(|k| crate::policy::inside(Path::new(&p.root), k).is_some())
        })
        .map(|p| p.root.clone())
        .collect()
}

/// [`walled_roots`] for a session of `project` working in `kept`, from the store
/// alone. Groups that cannot be read wall nothing, as they hold no read
/// only project either: the list then shows no groups at all.
pub(crate) fn walled_for(
    store: &dyn crate::services::ProjectStore,
    project: &ProjectId,
    kept: &[&Path],
    except: &[ProjectId],
) -> Vec<String> {
    let (Ok(projects), Ok(groups)) = (store.list(), store.groups()) else {
        tracing::warn!("the groups could not be read: no project is walled off");
        return Vec::new();
    };
    let known: Vec<ProjectId> = projects.iter().map(|p| p.id.clone()).collect();
    let groups = pruned(groups, &known);
    let side = group_of(&groups, project).cloned();
    walled_roots(&groups, &projects, side.as_ref(), kept, except)
}

/// Sets project `id` of its group to read only, or back.
pub(crate) fn set_read_only(
    groups: &mut Groups,
    id: &ProjectId,
    read_only: bool,
) -> Result<(), ProtocolError> {
    let group = groups
        .list
        .iter_mut()
        .find(|g| g.projects.contains(id))
        .ok_or_else(|| ProtocolError::new(ErrorCode::NotFound, "the project is in no group"))?;
    group.read_only.retain(|p| p != id);
    if read_only {
        group.read_only.push(id.clone());
    }
    Ok(())
}

/// Takes `id` out of whatever group holds it; a group left empty goes.
fn take_out(groups: &mut Groups, id: &ProjectId) {
    for group in &mut groups.list {
        group.projects.retain(|p| p != id);
        group.read_only.retain(|p| p != id);
    }
    groups.list.retain(|g| !g.projects.is_empty());
}

/// A new group of `projects`, each taken out of its old group.
pub(crate) fn create(
    groups: &mut Groups,
    name: &str,
    projects: Vec<ProjectId>,
) -> Result<Group, ProtocolError> {
    let name = checked_name(name)?;
    let mut members: Vec<ProjectId> = Vec::new();
    for p in projects {
        if !members.contains(&p) {
            members.push(p);
        }
    }
    if members.is_empty() {
        return Err(bad("a group needs at least one project"));
    }
    for p in &members {
        take_out(groups, p);
    }
    groups.next += 1;
    let group = Group {
        id: GroupId(format!("g{}", groups.next)),
        name,
        projects: members,
        read_only: Vec::new(),
    };
    groups.list.push(group.clone());
    Ok(group)
}

pub(crate) fn rename(groups: &mut Groups, id: &GroupId, name: &str) -> Result<(), ProtocolError> {
    let name = checked_name(name)?;
    let group = groups
        .list
        .iter_mut()
        .find(|g| &g.id == id)
        .ok_or_else(|| unknown(id))?;
    group.name = name;
    Ok(())
}

pub(crate) fn ungroup(groups: &mut Groups, id: &GroupId) -> Result<(), ProtocolError> {
    let before = groups.list.len();
    groups.list.retain(|g| &g.id != id);
    if groups.list.len() == before {
        return Err(unknown(id));
    }
    Ok(())
}

/// Puts `id` into `into` before `before` (at its end without it), or out
/// of any group.
pub(crate) fn move_project(
    groups: &mut Groups,
    id: &ProjectId,
    into: Option<&GroupId>,
    before: Option<&ProjectId>,
) -> Result<(), ProtocolError> {
    if let Some(into) = into
        && !groups.list.iter().any(|g| &g.id == into)
    {
        return Err(unknown(into));
    }
    // Empty groups go only after it is in place, so moving the last project
    // of a group within that group keeps the group.
    for group in &mut groups.list {
        group.projects.retain(|p| p != id);
    }
    if let Some(into) = into
        && let Some(group) = groups.list.iter_mut().find(|g| &g.id == into)
    {
        let at = before
            .and_then(|b| group.projects.iter().position(|p| p == b))
            .unwrap_or(group.projects.len());
        group.projects.insert(at, id.clone());
    }
    // Read only stays with the project within its group, and goes when it
    // leaves the group.
    for group in &mut groups.list {
        let projects = group.projects.clone();
        group.read_only.retain(|p| projects.contains(p));
    }
    groups.list.retain(|g| !g.projects.is_empty());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_only_stays_with_the_project_in_its_group() {
        let p = |s: &str| ProjectId(s.into());
        let mut groups = Groups::default();
        let g = create(&mut groups, "spark", vec![p("a"), p("b")])
            .expect("group")
            .id;
        assert_eq!(
            set_read_only(&mut groups, &p("c"), true)
                .expect_err("refused")
                .code,
            ErrorCode::NotFound
        );
        set_read_only(&mut groups, &p("b"), true).expect("read only");
        assert!(is_read_only(&groups, &p("b")) && !is_read_only(&groups, &p("a")));
        // Moving it within its group keeps it read only.
        move_project(&mut groups, &p("b"), Some(&g), Some(&p("a"))).expect("move");
        assert!(is_read_only(&groups, &p("b")));
        // Pruned away or out of the group, it is no longer.
        assert!(!is_read_only(&pruned(groups.clone(), &[p("a")]), &p("b")));
        move_project(&mut groups, &p("b"), None, None).expect("out");
        assert!(!is_read_only(&groups, &p("b")));
        set_read_only(&mut groups, &p("a"), true).expect("read only");
        set_read_only(&mut groups, &p("a"), false).expect("back");
        assert!(!is_read_only(&groups, &p("a")));
    }

    #[test]
    fn the_wall_keeps_each_group_and_the_loose_projects_to_themselves() {
        let project = |id: &str, root: &str| Project {
            id: p(id),
            name: id.into(),
            root: root.into(),
            parent: None,
            last_opened_ms: None,
            trusted: false,
        };
        let projects = [
            project("a", "/w/spark/ios"),
            project("b", "/w/spark/api"),
            project("c", "/w/tgym"),
            project("loose", "/w/notes"),
            project("parent", "/w"),
        ];
        let mut groups = Groups::default();
        let spark = create(&mut groups, "spark", vec![p("a"), p("b")])
            .expect("group")
            .id;
        let tgym = create(&mut groups, "tgym", vec![p("c")]).expect("group").id;
        let walled = |side: Option<&GroupId>, own: Option<&str>, except: &[ProjectId]| {
            walled_roots(
                &groups,
                &projects,
                side,
                &own.map(Path::new).into_iter().collect::<Vec<_>>(),
                except,
            )
        };
        // Spark's agents read spark, never tgym or the loose projects; a
        // loose folder that holds their own stays the sandbox's to keep.
        assert_eq!(
            walled(Some(&spark), Some("/w/spark/ios"), &[]),
            ["/w/tgym", "/w/notes"]
        );
        assert_eq!(
            walled(Some(&tgym), Some("/w/tgym"), &[]),
            ["/w/spark/ios", "/w/spark/api", "/w/notes"]
        );
        // Loose projects, and Home, read one another but no group.
        assert_eq!(
            walled(None, Some("/w/notes"), &[]),
            ["/w/spark/ios", "/w/spark/api", "/w/tgym"]
        );
        assert_eq!(
            walled(None, None, &[p("c")]),
            ["/w/spark/ios", "/w/spark/api"]
        );
        // A loose project inside a group's folder opens that folder to
        // its own session only, not to every loose one.
        let mut inside = projects.to_vec();
        inside.push(project("tools", "/w/tgym/tools"));
        let walled_from = |own: &str| walled_roots(&groups, &inside, None, &[Path::new(own)], &[]);
        assert!(walled_from("/x/other").contains(&"/w/tgym".to_owned()));
        assert!(!walled_from("/w/tgym/tools").contains(&"/w/tgym".to_owned()));
        assert!(apart(&groups, &p("a"), &p("c")) && apart(&groups, &p("a"), &p("loose")));
        assert!(!apart(&groups, &p("a"), &p("b")) && !apart(&groups, &p("loose"), &p("parent")));
    }

    fn p(id: &str) -> ProjectId {
        ProjectId(id.into())
    }

    fn members(groups: &Groups) -> Vec<(String, Vec<String>)> {
        groups
            .list
            .iter()
            .map(|g| {
                (
                    g.name.clone(),
                    g.projects.iter().map(|p| p.0.clone()).collect(),
                )
            })
            .collect()
    }

    #[test]
    fn a_project_is_in_at_most_one_group() {
        let mut groups = Groups::default();
        let spark = create(&mut groups, " spark ", vec![p("a"), p("b"), p("a")]).expect("spark");
        assert_eq!((spark.id.0.as_str(), spark.name.as_str()), ("g1", "spark"));
        create(&mut groups, "gym", vec![p("b"), p("c")]).expect("gym");
        assert_eq!(
            members(&groups),
            [
                ("spark".to_owned(), vec!["a".to_owned()]),
                ("gym".to_owned(), vec!["b".to_owned(), "c".to_owned()])
            ]
        );
        // The last project leaving takes the group with it; its id is not reused.
        create(&mut groups, "solo", vec![p("a")]).expect("solo");
        assert_eq!(
            groups
                .list
                .iter()
                .map(|g| g.id.0.as_str())
                .collect::<Vec<_>>(),
            ["g2", "g3"]
        );
    }

    #[test]
    fn moves_keep_the_order_asked() {
        let mut groups = Groups::default();
        let g = create(&mut groups, "spark", vec![p("a"), p("b")])
            .expect("group")
            .id;
        move_project(&mut groups, &p("c"), Some(&g), Some(&p("b"))).expect("in");
        move_project(&mut groups, &p("a"), Some(&g), None).expect("to the end");
        assert_eq!(members(&groups)[0].1, ["c", "b", "a"]);
        move_project(&mut groups, &p("b"), None, None).expect("out");
        assert_eq!(members(&groups)[0].1, ["c", "a"]);
        // The last project moving within its own group keeps the group.
        let solo = create(&mut groups, "solo", vec![p("d")]).expect("solo").id;
        move_project(&mut groups, &p("d"), Some(&solo), None).expect("same place");
        assert_eq!(members(&groups)[1].1, ["d"]);
        let gone = GroupId("g9".into());
        let err = move_project(&mut groups, &p("a"), Some(&gone), None).expect_err("refused");
        assert_eq!(err.code, ErrorCode::NotFound);
    }

    #[test]
    fn names_are_checked_and_removed_projects_left_out() {
        let mut groups = Groups::default();
        for name in ["", "  ", "a\nb", &"x".repeat(81)] {
            let err = create(&mut groups, name, vec![p("a")]).expect_err("refused");
            assert_eq!(err.code, ErrorCode::BadRequest, "{name:?}");
        }
        assert_eq!(
            create(&mut groups, "none", vec![])
                .expect_err("refused")
                .code,
            ErrorCode::BadRequest
        );
        let g = create(&mut groups, "spark", vec![p("a"), p("b")])
            .expect("group")
            .id;
        rename(&mut groups, &g, "Spark").expect("rename");
        let left = pruned(groups.clone(), &[p("b")]);
        assert_eq!(members(&left), [("Spark".to_owned(), vec!["b".to_owned()])]);
        assert!(pruned(groups.clone(), &[]).list.is_empty());
        ungroup(&mut groups, &g).expect("ungroup");
        assert_eq!(
            ungroup(&mut groups, &g).expect_err("refused").code,
            ErrorCode::NotFound
        );
    }
}
