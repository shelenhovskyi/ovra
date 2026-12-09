//! Groups of projects (ADR 0038, `docs/specs/project-groups.md`): the open
//! projects the person keeps together. A group only unites them; each
//! project keeps its own Coordinator and tasks.

use crate::protocol::projects::{Group, GroupId, Groups, ProjectId};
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
    }
    groups.list.retain(|g| !g.projects.is_empty());
    groups
}

/// Takes `id` out of whatever group holds it; a group left empty goes.
fn take_out(groups: &mut Groups, id: &ProjectId) {
    for group in &mut groups.list {
        group.projects.retain(|p| p != id);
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
    groups.list.retain(|g| !g.projects.is_empty());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
