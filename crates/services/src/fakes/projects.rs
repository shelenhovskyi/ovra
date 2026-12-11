//! [`MemoryProjects`]: the project list in memory.

#[allow(clippy::wildcard_imports)]
use super::*;
use crate::protocol::agents::{AgentSettings, ProjectAgentConfig};
use crate::protocol::catalog::ServerPins;
use crate::protocol::netproxy::Allowlist;
use crate::protocol::policy::Policy;
use crate::protocol::projects::{Groups, Project, ProjectId, ProjectState, ProjectStatePatch};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::{ProjectStore, Result};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

/// Projects kept in memory; ids are `p1`, `p2`, ... and time is a counter.
#[derive(Debug, Default)]
pub struct MemoryProjects {
    state: Mutex<(Vec<Project>, u64)>,
    saved: Mutex<BTreeMap<ProjectId, ProjectState>>,
    settings: Mutex<AgentSettings>,
    trusted: Mutex<BTreeMap<ProjectId, ProjectAgentConfig>>,
    policies: Mutex<BTreeMap<ProjectId, Policy>>,
    allowlists: Mutex<BTreeMap<ProjectId, Allowlist>>,
    servers: Mutex<BTreeMap<ProjectId, ServerPins>>,
    groups: Mutex<Groups>,
    /// Projects ever added, so ids are never reused.
    added: Mutex<u64>,
    /// Where `add` finds a folder really is, as a link would point.
    pub links: Mutex<BTreeMap<String, String>>,
    /// What `checkout` reads at a folder: none unless a test puts it here.
    pub checkouts: Mutex<BTreeMap<String, crate::Checkout>>,
}

impl ProjectStore for MemoryProjects {
    fn list(&self) -> Result<Vec<Project>> {
        let mut list = lock(&self.state).0.clone();
        list.sort_by_key(|p| std::cmp::Reverse(p.last_opened_ms));
        Ok(list)
    }

    fn add(&self, root: &Path) -> Result<Project> {
        let mut state = lock(&self.state);
        let root = root.to_string_lossy().into_owned();
        let root = lock(&self.links).get(&root).cloned().unwrap_or(root);
        if let Some(existing) = state.0.iter().find(|p| p.root == root) {
            return Ok(existing.clone());
        }
        let mut added = lock(&self.added);
        *added += 1;
        // The folder's name on every platform (`\` separates on Windows).
        let name = Path::new(&root)
            .file_name()
            .map_or_else(|| root.clone(), |n| n.to_string_lossy().into_owned());
        let project = Project {
            id: ProjectId(format!("p{added}")),
            name,
            parent: None,
            root,
            last_opened_ms: None,
            trusted: false,
        };
        state.0.push(project.clone());
        Ok(project)
    }

    fn remove(&self, id: &ProjectId) -> Result<()> {
        let mut state = lock(&self.state);
        let before = state.0.len();
        state.0.retain(|p| &p.id != id);
        if state.0.len() == before {
            return Err(not_found(&id.0));
        }
        lock(&self.saved).remove(id);
        lock(&self.trusted).remove(id);
        Ok(())
    }

    fn get(&self, id: &ProjectId) -> Result<Project> {
        lock(&self.state)
            .0
            .iter()
            .find(|p| &p.id == id)
            .cloned()
            .ok_or_else(|| not_found(&id.0))
    }

    fn touch(&self, id: &ProjectId) -> Result<Project> {
        let mut state = lock(&self.state);
        state.1 += 1;
        let now = state.1;
        let project = state
            .0
            .iter_mut()
            .find(|p| &p.id == id)
            .ok_or_else(|| not_found(&id.0))?;
        project.last_opened_ms = Some(now);
        Ok(project.clone())
    }

    fn state(&self, id: &ProjectId) -> Result<ProjectState> {
        self.get(id)?;
        Ok(lock(&self.saved).get(id).cloned().unwrap_or_default())
    }

    fn update_state(&self, id: &ProjectId, patch: ProjectStatePatch) -> Result<()> {
        self.get(id)?;
        patch.apply(lock(&self.saved).entry(id.clone()).or_default());
        Ok(())
    }

    fn set_trusted(&self, id: &ProjectId, trusted: Option<ProjectAgentConfig>) -> Result<Project> {
        let mut state = lock(&self.state);
        let project = state
            .0
            .iter_mut()
            .find(|p| &p.id == id)
            .ok_or_else(|| not_found(&id.0))?;
        project.trusted = trusted.is_some();
        let project = project.clone();
        let mut configs = lock(&self.trusted);
        match trusted {
            Some(config) => configs.insert(id.clone(), config),
            None => configs.remove(id),
        };
        Ok(project)
    }

    fn trusted_config(&self, id: &ProjectId) -> Result<Option<ProjectAgentConfig>> {
        self.get(id)?;
        Ok(lock(&self.trusted).get(id).cloned())
    }

    fn agent_settings(&self) -> Result<AgentSettings> {
        Ok(lock(&self.settings).clone())
    }

    fn policy(&self, id: &ProjectId) -> Result<Policy> {
        self.get(id)?;
        Ok(lock(&self.policies).get(id).cloned().unwrap_or_default())
    }

    fn set_policy(&self, id: &ProjectId, policy: &Policy) -> Result<()> {
        self.get(id)?;
        lock(&self.policies).insert(id.clone(), policy.clone());
        Ok(())
    }

    fn set_agent_settings(&self, settings: AgentSettings) -> Result<()> {
        *lock(&self.settings) = settings;
        Ok(())
    }

    fn allowlist(&self, id: &ProjectId) -> Result<Allowlist> {
        self.get(id)?;
        Ok(lock(&self.allowlists).get(id).cloned().unwrap_or_default())
    }

    fn set_allowlist(&self, id: &ProjectId, allowlist: &Allowlist) -> Result<()> {
        self.get(id)?;
        lock(&self.allowlists).insert(id.clone(), allowlist.clone());
        Ok(())
    }

    fn servers(&self, id: &ProjectId) -> Result<ServerPins> {
        self.get(id)?;
        Ok(lock(&self.servers).get(id).cloned().unwrap_or_default())
    }

    fn set_servers(&self, id: &ProjectId, servers: &ServerPins) -> Result<()> {
        self.get(id)?;
        lock(&self.servers).insert(id.clone(), servers.clone());
        Ok(())
    }

    fn groups(&self) -> Result<Groups> {
        Ok(lock(&self.groups).clone())
    }

    fn set_groups(&self, groups: &Groups) -> Result<()> {
        *lock(&self.groups) = groups.clone();
        Ok(())
    }

    fn rename(&self, id: &ProjectId, name: &str) -> Result<Project> {
        let mut state = lock(&self.state);
        let project = state
            .0
            .iter_mut()
            .find(|p| &p.id == id)
            .ok_or_else(|| not_found(&id.0))?;
        name.clone_into(&mut project.name);
        Ok(project.clone())
    }

    fn checkout(&self, root: &Path) -> Option<crate::Checkout> {
        lock(&self.checkouts)
            .get(root.to_string_lossy().as_ref())
            .cloned()
    }

    fn relocate(&self, id: &ProjectId, root: &Path) -> Result<Project> {
        let mut state = lock(&self.state);
        let root = root.to_string_lossy().into_owned();
        if !state.0.iter().any(|p| &p.id == id) {
            return Err(not_found(&id.0));
        }
        if state.0.iter().any(|p| p.root == root && &p.id != id) {
            return Err(ProtocolError::new(
                ErrorCode::BadRequest,
                format!("{root} is another project's folder"),
            ));
        }
        let Some(project) = state.0.iter_mut().find(|p| &p.id == id) else {
            return Err(not_found(&id.0));
        };
        project.root = root;
        Ok(project.clone())
    }
}
