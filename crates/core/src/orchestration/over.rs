//! The Coordinator over several projects (ADR 0038): a group's, keyed
//! `group:<id>`, and Home's, keyed `home`, which is over all projects. It
//! has no tasks and only reads: it answers from what the projects show,
//! or hands each part of an ask to the project's own Coordinator, which
//! answers it as it would the person's line. Its conversation and notes
//! are kept like a project's, under its key.

use super::{answer, coordinator};
use crate::Core;
use crate::protocol::coordinator::Said;
use crate::protocol::projects::{Project, ProjectId};
use crate::provenance::escaped;

/// What it is told before the facts and the message.
const PROMPT: &str = include_str!("../../../../agents/roles/coordinator-over.md");

/// The key of Home's conversation.
pub(crate) const HOME: &str = "home";

/// What starts a group's key.
const GROUP: &str = "group:";

/// The answer's label that hands what follows to a project's Coordinator.
const HAND: &str = "HAND";

/// How many of each project's latest agents the facts list.
const TASKS: usize = 5;

/// The most asks one answer hands on.
const HANDS: usize = 8;

/// The longest ask handed on, in characters.
const HANDED: usize = 4_000;

/// Whether `key` is a conversation over several projects, not a project's.
pub(crate) fn is_over(key: &ProjectId) -> bool {
    key.0 == HOME || key.0.starts_with(GROUP)
}

/// Its name and the projects it is over, in their order; `None` when the
/// group is gone, or `key` is a project's.
pub(crate) fn members(core: &Core, key: &ProjectId) -> Option<(String, Vec<Project>)> {
    let store = core.project_store();
    if key.0 == HOME {
        return Some(("Home".to_owned(), store.list().ok()?));
    }
    let id = key.0.strip_prefix(GROUP)?;
    let groups = core.groups().ok()?;
    let group = groups.list.into_iter().find(|g| g.id.0 == id)?;
    let projects = group
        .projects
        .iter()
        .filter_map(|p| store.get(p).ok())
        .collect();
    Some((group.name, projects))
}

/// Whether the conversation `key` is kept: Home's always; a group's while
/// the group is there, and while the groups cannot be read.
pub(super) fn kept(core: &Core, key: &ProjectId) -> bool {
    let Some(id) = key.0.strip_prefix(GROUP) else {
        return key.0 == HOME;
    };
    core.groups()
        .map(|groups| groups.list.iter().any(|g| g.id.0 == id))
        .unwrap_or(true)
}

/// Answers the person's line in the conversation over several projects.
pub(super) async fn answer(
    core: &Core,
    message: answer::Message,
    stops: tokio::sync::watch::Receiver<u64>,
) {
    let key = message.project.clone();
    let reply_to = message.reply_to;
    let Some((name, projects)) = members(core, &key) else {
        let said = Said::NotStarted {
            reply_to,
            message: "the group is gone".into(),
        };
        coordinator::say(core, &key, said);
        return;
    };
    if projects.is_empty() {
        let text = "There are no projects here yet. Open a folder first.".to_owned();
        coordinator::say(core, &key, Said::Reply { reply_to, text });
        return;
    }
    let (reads, walled) = sides(core, &key, &projects);
    let Some(first) = reads.first().or(projects.first()) else {
        return;
    };
    // Home over groups alone answers from the facts, in a folder of its own.
    let cwd = if reads.is_empty() {
        let Some(folder) = neutral(core) else {
            let said = Said::NotStarted {
                reply_to,
                message: "Home has no folder of its own to answer in".into(),
            };
            coordinator::say(core, &key, said);
            return;
        };
        Some(folder)
    } else {
        None
    };
    let prompt = prompt(core, &key, &name, &projects, reply_to, &message.text).await;
    let ctx = core.agents_ctx();
    // It runs in the first project's folder it reads and reads the others'
    // too.
    let also = reads
        .iter()
        .skip(1)
        .map(|p| std::path::PathBuf::from(&p.root))
        .collect();
    let said = tokio::select! {
        biased;
        () = answer::stopped(stops) => {
            coordinator::answered_by_what_follows(core, &key, reply_to);
            return;
        }
        said = crate::agents::answer_over(
            &ctx,
            &first.id,
            also,
            (cwd, walled),
            message.account.as_deref(),
            prompt,
        ) => said,
    };
    let said = match said {
        Ok(said) => said,
        Err(error) => {
            let said = Said::NotStarted {
                reply_to,
                message: format!("the Coordinator could not answer: {}", error.message),
            };
            coordinator::say(core, &key, said);
            return;
        }
    };
    let (said, notes) = answer::remembered(&said);
    for (kind, subject, text) in notes {
        coordinator::remember(core, &key, kind, subject.as_deref(), &text, reply_to);
    }
    let (reply, hands) = hands(&said);
    // The person's own words in the line, not Ovra's note about it (a yes
    // quotes the Coordinator's answer).
    let person = match (&message.task_words, &message.words) {
        (Some((words, _)), _) | (None, Some((words, _))) => words.as_str(),
        (None, None) if message.text.contains("<ovra-note>") => "",
        (None, None) => message.text.as_str(),
    };
    if let Some(text) = reply.as_deref().and_then(answer::parsed) {
        coordinator::say(core, &key, Said::Reply { reply_to, text });
    }
    for (to, text) in hands {
        let project = match target(&projects, &to) {
            Ok(project) => project,
            Err(message) => {
                coordinator::say(core, &key, Said::NotStarted { reply_to, message });
                continue;
            }
        };
        let said = Said::HandedTo {
            reply_to,
            project: project.id.clone(),
            text: text.clone(),
        };
        coordinator::say(core, &key, said);
        coordinator::handed(
            core,
            &project.id,
            &key,
            &name,
            text,
            person,
            message.access,
            message.phone,
        );
    }
    // Nothing said at all: the person's line still counts as answered.
    coordinator::answered_by_what_follows(core, &key, reply_to);
}

/// The projects whose files the conversation `key` reads, and, for Home,
/// the folders it never reads (ADR 0038, amendment 2026-12-10): a group's
/// Coordinator reads its own projects, on its side of the wall; Home,
/// over every side, reads only the projects in no group, and knows the
/// groups' projects by their facts alone. With no such project its folder
/// is a group's, walled off too, so it answers from the facts.
fn sides(
    core: &Core,
    key: &ProjectId,
    projects: &[Project],
) -> (Vec<Project>, Option<Vec<std::path::PathBuf>>) {
    if key.0 != HOME {
        return (projects.to_vec(), None);
    }
    let Ok(groups) = core.groups() else {
        tracing::warn!("the groups could not be read: Home reads no project's files");
        let all = projects.iter().map(|p| p.root.clone().into()).collect();
        return (Vec::new(), Some(all));
    };
    let loose: Vec<Project> = projects
        .iter()
        .filter(|p| crate::groups::group_of(&groups, &p.id).is_none())
        .cloned()
        .collect();
    let reads: Vec<&std::path::Path> = loose
        .iter()
        .map(|p| std::path::Path::new(&p.root))
        .collect();
    let walled = crate::groups::walled_roots(&groups, projects, None, &reads, &[])
        .into_iter()
        .map(Into::into)
        .collect();
    (loose, Some(walled))
}

/// Where Home answers when it reads no project's files: its own empty
/// folder in Ovra's data, so no group's folder, its `CLAUDE.md` or its
/// git state, reaches it. `None` without one: it then does not answer.
fn neutral(core: &Core) -> Option<std::path::PathBuf> {
    let home = ProjectId(HOME.to_owned());
    core.attachments().make_folder(&home).ok()?;
    core.attachments().folder(&home)
}

/// A project as the task list names it: with the repository it sits in
/// (`tgym / ios`), as two projects may share a name.
fn title(project: &Project) -> String {
    match &project.parent {
        Some(parent) => format!("{parent} / {}", project.name),
        None => project.name.clone(),
    }
}

/// The project `to` names: by its name as the facts give it, its folder,
/// or its own name when only one project has it.
fn target<'a>(projects: &'a [Project], to: &str) -> Result<&'a Project, String> {
    let by = |matches: &dyn Fn(&Project) -> bool| -> Vec<&'a Project> {
        projects.iter().filter(|p| matches(p)).collect()
    };
    let mut named = by(&|p| title(p).eq_ignore_ascii_case(to) || p.root == to);
    if named.is_empty() {
        named = by(&|p| p.name.eq_ignore_ascii_case(to));
    }
    match named[..] {
        [project] => Ok(project),
        [] => Err(format!("there is no project called {to} here")),
        _ => Err(format!("more than one project is called {to}")),
    }
}

/// The answer split into what it says to the person and the asks it hands
/// on, by project name, at most [`HANDS`] of them.
fn hands(answer: &str) -> (Option<String>, Vec<(String, String)>) {
    let mut reply = String::new();
    let mut hands: Vec<(String, String)> = Vec::new();
    let mut fenced = false;
    for line in answer.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        let bare = line.trim().trim_matches('`');
        let to = (!fenced)
            .then(|| bare.strip_prefix(HAND))
            .flatten()
            .filter(|rest| rest.starts_with(' '))
            .map(str::trim)
            .filter(|to| !to.is_empty());
        match (to, hands.last_mut()) {
            (Some(to), _) => hands.push((to.to_owned(), String::new())),
            (None, Some((_, text))) => {
                text.push_str(line);
                text.push('\n');
            }
            (None, None) => {
                reply.push_str(line);
                reply.push('\n');
            }
        }
    }
    let hands = hands
        .into_iter()
        .filter_map(|(to, text)| {
            let text = text.trim();
            (!text.is_empty()).then(|| (to, text.chars().take(HANDED).collect()))
        })
        .take(HANDS)
        .collect();
    let reply = reply.trim();
    ((!reply.is_empty()).then(|| reply.to_owned()), hands)
}

/// The whole prompt: instructions, each project's facts, its notes, the
/// conversation so far and the message.
async fn prompt(
    core: &Core,
    key: &ProjectId,
    name: &str,
    projects: &[Project],
    reply_to: u64,
    text: &str,
) -> String {
    let mut out = PROMPT.to_owned();
    let notes = answer::notes_lines(core, key);
    if !notes.is_empty() {
        out.push_str(&format!("\n<notes>\n{notes}</notes>\n"));
    }
    let over = if key.0 == HOME {
        "Home: all of the person's projects".to_owned()
    } else {
        format!("Group: {}", escaped(name))
    };
    out.push_str(&format!("\n<ovra-facts>\n{over}\n"));
    let groups = core.groups().ok();
    for project in projects {
        let in_group = groups
            .as_ref()
            .is_none_or(|g| crate::groups::group_of(g, &project.id).is_some());
        out.push_str(&facts(core, project, key.0 == HOME, in_group).await);
    }
    out.push_str("</ovra-facts>\n");
    let conversation = answer::conversation(core, key, reply_to);
    out.push_str(&format!(
        "\n<conversation>\n{conversation}</conversation>\n\n<message>\n{text}\n</message>\n"
    ));
    out
}

/// One project's lines: its name, folder, git state and latest tasks.
async fn facts(core: &Core, project: &Project, home: bool, in_group: bool) -> String {
    let read_only = if core.read_only(&project.id) {
        " (read only: agents only read it; hand it nothing)"
    } else {
        ""
    };
    let walled = if home && in_group {
        " (in a group: Home does not read its files; hand questions about them to it)"
    } else {
        ""
    };
    let mut out = format!(
        "\nProject: {}{read_only}{walled}\nFolder: {}\n",
        escaped(&title(project)),
        escaped(&project.root)
    );
    out.push_str(&answer::git_line(core, &project.root).await);
    let sessions = core.sessions().list(&project.id);
    let leads: Vec<_> = sessions.iter().rev().take(TASKS).collect();
    if leads.is_empty() {
        out.push_str("Agents: none\n");
    } else {
        out.push_str("Latest agents, newest first:\n");
        for info in leads {
            let title = crate::untrusted::untrusted("agent", &info.title);
            out.push_str(&format!("- {title}: {}\n", answer::words(&info.status)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hand_finds_a_shared_name_by_its_repository_or_folder() {
        let project = |id: &str, name: &str, root: &str, parent: Option<&str>| Project {
            id: ProjectId(id.into()),
            name: name.into(),
            root: root.into(),
            parent: parent.map(Into::into),
            last_opened_ms: None,
            trusted: false,
        };
        let projects = [
            project("p1", "ios", "/tgym/ios", Some("tgym")),
            project("p2", "ios", "/spark/ios", Some("spark")),
            project("p3", "api", "/a/api", None),
            project("p4", "api", "/b/api", None),
            project("p5", "web", "/web", None),
        ];
        let id = |to: &str| target(&projects, to).map(|p| p.id.0.clone());
        assert_eq!(id("tgym / ios"), Ok("p1".into()));
        assert_eq!(id("Spark / iOS"), Ok("p2".into()));
        assert_eq!(id("/b/api"), Ok("p4".into()));
        assert_eq!(id("web"), Ok("p5".into()));
        assert!(id("ios").is_err_and(|e| e.contains("more than one")));
        assert!(id("android").is_err_and(|e| e.contains("no project called")));
    }

    #[test]
    fn hands_split_the_answer_by_project() {
        let (reply, handed) = hands(
            "Two parts.\nHAND ios\nAdd the button.\n\nHAND backend\nAdd the endpoint.\n```\nHAND x\n```\n",
        );
        assert_eq!(reply.as_deref(), Some("Two parts."));
        assert_eq!(
            handed,
            [
                ("ios".to_owned(), "Add the button.".to_owned()),
                (
                    "backend".to_owned(),
                    "Add the endpoint.\n```\nHAND x\n```".to_owned()
                ),
            ]
        );
        let (reply, handed) = hands("Just an answer.\nHANDLE it.");
        assert_eq!(
            (reply.as_deref(), handed.len()),
            (Some("Just an answer.\nHANDLE it."), 0)
        );
        assert!(hands_of("HAND ios\n").is_empty());
    }

    fn hands_of(answer: &str) -> Vec<(String, String)> {
        hands(answer).1
    }

    #[test]
    fn keys_tell_groups_and_home_from_projects() {
        assert!(is_over(&ProjectId("group:g1".into())));
        assert!(is_over(&ProjectId(HOME.into())));
        assert!(!is_over(&ProjectId("p1".into())));
    }
}
