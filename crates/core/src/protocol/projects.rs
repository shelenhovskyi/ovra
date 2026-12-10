//! `projects.*`: the list of projects and the active one.

use serde::{Deserialize, Serialize};

use crate::protocol::agents::SessionId;

/// Stable project id assigned by the project store.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProjectId(pub String);

/// Stable group id assigned by the core (ADR 0038).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GroupId(pub String);

/// Open projects the person keeps together (ADR 0038). Each keeps its own
/// Coordinator and tasks; a project is in at most one group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub id: GroupId,
    pub name: String,
    /// In the order the list shows them.
    pub projects: Vec<ProjectId>,
    /// Those of `projects` agents only read: no task or agent starts in
    /// them and no agent changes them (ADR 0038).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub read_only: Vec<ProjectId>,
}

/// The groups as kept, with the next id to hand out so a removed group's
/// id is never reused.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Groups {
    pub next: u64,
    pub list: Vec<Group>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub id: ProjectId,
    /// Display name, by default the folder name.
    pub name: String,
    /// Absolute path of the project root.
    pub root: String,
    /// The git repository the project's folder sits inside, by its folder
    /// name, when the folder is a part of a bigger repository (`tgym` for
    /// `tgym/ios`). Shown before the name, as the name alone is ambiguous.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// Unix time in milliseconds when the project was last opened.
    pub last_opened_ms: Option<u64>,
    /// Whether the user trusts the project's own agent configuration (its
    /// `.claude/` settings, hooks, agents and skills) to load. It loads only
    /// while it is unchanged since the user trusted it.
    #[serde(default)]
    pub trusted: bool,
}

/// What a project looked like when it was last left, restored when it is
/// opened again. Paths are relative to the project root.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectState {
    /// Open tabs, in tab order.
    pub open_files: Vec<String>,
    /// The focused tab, if any.
    pub active_file: Option<String>,
    /// Expanded folders in the file tree.
    pub expanded_dirs: Vec<String>,
    /// Pinned tabs, a subset of `open_files`; they sit first and stay open
    /// when others are closed.
    pub pinned_files: Vec<String>,
    /// The editor group on the right, if the main area was split.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub second_group: Option<EditorGroup>,
}

/// The tabs of the second editor group, as [`ProjectState`] keeps the first's.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditorGroup {
    pub open_files: Vec<String>,
    pub active_file: Option<String>,
    pub pinned_files: Vec<String>,
}

/// A partial [`ProjectState`]: only the fields present are written, so panels
/// can save their part without overwriting each other's.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectStatePatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_files: Option<Vec<String>>,
    /// `null` clears the active file; leaving the field out keeps it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub active_file: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expanded_dirs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_files: Option<Vec<String>>,
    /// The second editor group as a whole; one without open files closes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_group: Option<EditorGroup>,
}

impl ProjectStatePatch {
    /// Writes the present fields into `state`.
    pub fn apply(self, state: &mut ProjectState) {
        if let Some(open_files) = self.open_files {
            state.open_files = open_files;
        }
        if let Some(active_file) = self.active_file {
            state.active_file = active_file;
        }
        if let Some(expanded_dirs) = self.expanded_dirs {
            state.expanded_dirs = expanded_dirs;
        }
        if let Some(pinned_files) = self.pinned_files {
            state.pinned_files = pinned_files;
        }
        if let Some(group) = self.second_group {
            state.second_group = (!group.open_files.is_empty()).then_some(group);
        }
    }
}

/// Tells a present field (even `null`) from a missing one.
fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

/// What a window shows (`projects.set_shown`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shown {
    /// The projects open in it, in its order.
    pub projects: Vec<ProjectId>,
    /// Sessions it hid: archived tasks and their parts.
    pub hidden: Vec<SessionId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum ProjectsRequest {
    /// All projects, most recently opened first.
    #[serde(rename = "projects.list")]
    List,
    /// Registers a folder as a project; returns the existing one if already added.
    #[serde(rename = "projects.add")]
    Add { root: String },
    /// Forgets a project. Files on disk are untouched.
    #[serde(rename = "projects.remove")]
    Remove { id: ProjectId },
    /// Makes a project the active one and starts watching it.
    #[serde(rename = "projects.open")]
    Open { id: ProjectId },
    /// Trusts or stops trusting the project's own agent configuration.
    /// Sessions started afterwards load it or not; running ones keep theirs.
    /// Trusting needs the `fingerprint` of the configuration the user
    /// reviewed (`agents.project_config`); `conflict` if it changed since.
    #[serde(rename = "projects.trust")]
    Trust {
        id: ProjectId,
        trusted: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fingerprint: Option<String>,
    },
    /// What the window shows (its project blocks and the tasks it hid),
    /// for the phone to show the same. Kept until the next one, not saved.
    /// Answers `ok`; `projects.shown` follows.
    #[serde(rename = "projects.set_shown")]
    SetShown { shown: Shown },
    /// What the window last said it shows; `null` before it said anything.
    #[serde(rename = "projects.shown")]
    Shown,
    /// The saved state of a project; empty if none was saved.
    #[serde(rename = "projects.get_state")]
    GetState { id: ProjectId },
    /// Writes the fields present in `state`, keeping the others. Answers `ok`.
    #[serde(rename = "projects.set_state")]
    SetState {
        id: ProjectId,
        state: ProjectStatePatch,
    },
    /// The folders inside the absolute `path`, or inside the home folder
    /// when it is absent: for choosing a project where the window has no
    /// system folder dialog (headless mode, a remote machine's window).
    /// Hidden folders are left out.
    #[serde(rename = "projects.folders")]
    Folders {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
    },
    /// "Start a new project": makes the empty folder `name` inside the
    /// absolute `parent` and adds it as a project. `bad_request` for a name
    /// that is not one plain folder name, `conflict` when something by that
    /// name is there already. Answers `projects.project`.
    #[serde(rename = "projects.create")]
    Create { parent: String, name: String },
    /// "Clone from URL": copies the repository at `url` into the new folder
    /// `name` inside the absolute `parent` with the person's own git and
    /// sign-in, then adds it as a project the person does not trust yet.
    /// Only `https://` and ssh addresses (`ssh://host/path`,
    /// `user@host:path`); no hook runs and no submodule is fetched.
    /// Answers `projects.clone_started` at once; `projects.clone_progress`
    /// and one `projects.clone_done` follow. `bad_request` for a name that
    /// is not one plain folder name.
    #[serde(rename = "projects.clone")]
    Clone {
        url: String,
        parent: String,
        name: String,
    },
    /// Stops a clone and removes its folder; `projects.clone_done` with
    /// `cancelled` follows unless it already ended. Answers `ok`, also for
    /// a clone that ended.
    #[serde(rename = "projects.clone_cancel")]
    CloneCancel { id: CloneId },
    /// The groups, each with its projects in order; a project no longer
    /// known is left out and a group left empty is gone.
    #[serde(rename = "projects.groups")]
    Groups,
    /// Makes a group of `projects`, taking each out of the group it was in.
    /// `bad_request` for an empty or overlong name or no projects. Answers
    /// `projects.group`.
    #[serde(rename = "projects.group")]
    Group {
        name: String,
        projects: Vec<ProjectId>,
    },
    /// Answers `ok`.
    #[serde(rename = "projects.rename_group")]
    RenameGroup { id: GroupId, name: String },
    /// Sets a project of a group to read only, or back. `not_found` when it
    /// is in no group. Answers `ok`.
    #[serde(rename = "projects.set_read_only")]
    SetReadOnly { id: ProjectId, read_only: bool },
    /// Removes the group; its projects stay, with their tasks. Answers `ok`.
    #[serde(rename = "projects.ungroup")]
    Ungroup { id: GroupId },
    /// Puts the project into `group` before `before` (at the end without
    /// it), or out of any group without `group`. A group left with no
    /// project is gone. Answers `ok`.
    #[serde(rename = "projects.move")]
    Move {
        id: ProjectId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        group: Option<GroupId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<ProjectId>,
    },
    /// Ovra's display name for the project; its folder keeps its own.
    /// Answers `projects.project`.
    #[serde(rename = "projects.rename")]
    Rename { id: ProjectId, name: String },
    /// Points the project at another folder, as after an import whose
    /// folder is elsewhere on this computer. `bad_request` when `root` is
    /// not a folder or is another project's. Answers `projects.project`.
    #[serde(rename = "projects.relocate")]
    Relocate { id: ProjectId, root: String },
}

/// Assigned by the core when a clone starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CloneId(pub u64);

/// What a running clone does now, as git reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloneStage {
    /// Reaching the host and signing in; no count yet.
    Connecting,
    /// Downloading the repository's objects.
    Receiving,
    /// Working out the downloaded objects.
    Resolving,
    /// Writing the files of the default branch.
    CheckingOut,
}

/// The answer to `projects.folders`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderListing {
    /// The absolute path that was listed.
    pub path: String,
    /// The folder above it; `None` at the top of the file system.
    pub parent: Option<String>,
    /// Sorted by name, ignoring case. At most [`FolderListing::MAX`].
    pub folders: Vec<Folder>,
    /// Whether some folders were left out to stay within the limit.
    pub truncated: bool,
}

impl FolderListing {
    /// The most folders one answer lists.
    pub const MAX: usize = 1000;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub name: String,
    /// Whether the folder holds a git repository (`.git` inside it).
    pub git: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum ProjectsResponse {
    #[serde(rename = "projects.list")]
    List(Vec<Project>),
    #[serde(rename = "projects.project")]
    Project(Project),
    #[serde(rename = "projects.state")]
    State(ProjectState),
    #[serde(rename = "projects.folders")]
    Folders(FolderListing),
    #[serde(rename = "projects.clone_started")]
    CloneStarted { id: CloneId },
    #[serde(rename = "projects.shown")]
    Shown(Option<Shown>),
    #[serde(rename = "projects.groups")]
    Groups(Vec<Group>),
    #[serde(rename = "projects.group")]
    Group(Group),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum ProjectsEvent {
    /// The list or the set of open projects changed; clients should
    /// re-fetch. `open` lists the projects some client has open (each
    /// connection holds the project it opened last), sorted by id.
    #[serde(rename = "projects.changed")]
    Changed { open: Vec<ProjectId> },
    /// A window said what it shows now (`projects.set_shown`).
    #[serde(rename = "projects.shown")]
    Shown(Shown),
    /// How far a clone is; `percent` of the stage, 0 to 100.
    #[serde(rename = "projects.clone_progress")]
    CloneProgress {
        id: CloneId,
        stage: CloneStage,
        percent: u8,
    },
    /// A clone ended: with the new `project`, with an `error` (its folder
    /// removed), or `cancelled` (its folder removed).
    #[serde(rename = "projects.clone_done")]
    CloneDone {
        id: CloneId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<Project>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<crate::protocol::ProtocolError>,
        cancelled: bool,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_wire_format_is_stable() {
        let listing = FolderListing {
            path: "/home/ada".into(),
            parent: Some("/home".into()),
            folders: vec![Folder {
                name: "app".into(),
                git: true,
            }],
            truncated: false,
        };
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                ProjectsRequest::Folders { path: None },
                ProjectsRequest::Folders { path: Some("/srv".into()) },
                ProjectsRequest::Create {
                    parent: "/home/ada".into(),
                    name: "app".into(),
                },
            ],
            "response": ProjectsResponse::Folders(listing),
        }));
    }

    #[test]
    fn shown_wire_format_is_stable() {
        let shown = Shown {
            projects: vec![ProjectId("p2".into()), ProjectId("p1".into())],
            hidden: vec![SessionId("s4".into())],
        };
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                ProjectsRequest::SetShown { shown: shown.clone() },
                ProjectsRequest::Shown,
            ],
            "responses": [ProjectsResponse::Shown(None), ProjectsResponse::Shown(Some(shown.clone()))],
            "event": ProjectsEvent::Shown(shown),
        }));
    }

    #[test]
    fn groups_wire_format_is_stable() {
        let group = Group {
            id: GroupId("g1".into()),
            name: "spark".into(),
            projects: vec![ProjectId("p1".into()), ProjectId("p2".into())],
            read_only: vec![ProjectId("p2".into())],
        };
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                ProjectsRequest::Groups,
                ProjectsRequest::Group {
                    name: "spark".into(),
                    projects: group.projects.clone(),
                },
                ProjectsRequest::RenameGroup {
                    id: group.id.clone(),
                    name: "Spark".into(),
                },
                ProjectsRequest::Ungroup { id: group.id.clone() },
                ProjectsRequest::Move {
                    id: ProjectId("p3".into()),
                    group: Some(group.id.clone()),
                    before: Some(ProjectId("p2".into())),
                },
                ProjectsRequest::Move {
                    id: ProjectId("p3".into()),
                    group: None,
                    before: None,
                },
                ProjectsRequest::Rename {
                    id: ProjectId("p1".into()),
                    name: "app".into(),
                },
                ProjectsRequest::Relocate {
                    id: ProjectId("p1".into()),
                    root: "/work/app".into(),
                },
                ProjectsRequest::SetReadOnly {
                    id: ProjectId("p2".into()),
                    read_only: true,
                },
            ],
            "responses": [
                ProjectsResponse::Groups(vec![group.clone()]),
                ProjectsResponse::Group(group),
            ],
        }));
    }

    #[test]
    fn clone_wire_format_is_stable() {
        let id = CloneId(3);
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                ProjectsRequest::Clone {
                    url: "https://github.com/o/r.git".into(),
                    parent: "/home/ada".into(),
                    name: "r".into(),
                },
                ProjectsRequest::CloneCancel { id },
            ],
            "response": ProjectsResponse::CloneStarted { id },
            "events": [
                ProjectsEvent::CloneProgress {
                    id,
                    stage: CloneStage::CheckingOut,
                    percent: 40,
                },
                ProjectsEvent::CloneDone {
                    id,
                    project: None,
                    error: Some(crate::protocol::ProtocolError::new(
                        crate::protocol::ErrorCode::NotFound,
                        "no repository there",
                    )),
                    cancelled: false,
                },
            ],
        }));
    }
}
