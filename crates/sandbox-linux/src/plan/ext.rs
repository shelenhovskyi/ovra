//! What one background run of an extension shows
//! (`docs/specs/extensions.md`, "Background extensions"): the system
//! read-only, its folder and the interpreter's install folders read-only,
//! its own data folder the only writable one besides private temporary
//! folders, nothing of any home folder, of [`PRIVATE`] or of any project,
//! and the network only through its own netproxy.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ovra_core::protected::{AGENT_STATE_IN_HOME, KEYS_IN_HOME};
use ovra_core::services::{ExtProfile, ProfileNetwork, Result};

use super::server::NEVER_READ;
use super::{Kind, Mount, NEVER_BOUND, Plan, real};
use crate::{Setup, invalid};

/// System folders that hold people's or services' files, hidden from a
/// background run besides every home folder: a run needs none of them,
/// and a `read` folder in one is bound back.
pub(crate) const PRIVATE: [&str; 7] = [
    "/home",
    "/root",
    "/srv",
    "/opt",
    "/var/mail",
    "/var/spool",
    "/var/log",
];

impl Plan {
    /// The sandbox of one background run. Refuses an open network or a
    /// proxy that adds secrets, an extension folder outside Ovra's
    /// `extensions` folder, a data folder outside its `ext-data` folder,
    /// and a `read` folder that holds the home folder, is in or holds
    /// Ovra's data, a project or a path of keys or an agent's state.
    pub(crate) fn ext(setup: &Setup, profile: &ExtProfile) -> Result<Self> {
        match &profile.network {
            ProfileNetwork::Blocked => {}
            ProfileNetwork::Proxy {
                ca_bundle: None,
                variables,
                ..
            } if variables.is_empty() => {}
            _ => {
                return Err(invalid(
                    "an extension reaches the network only through its own proxy, which adds no secrets",
                ));
            }
        }
        let home = real(&setup.home)?;
        let data = real(&setup.data_dir)?;
        let inside = |path: &Path, of: &str| {
            let of = data.join(of);
            path.starts_with(&of) && path != of
        };
        let folder = real(&profile.folder)?;
        if !folder.is_dir() || !inside(&folder, "extensions") {
            return Err(invalid(format!(
                "an extension's folder {} must be in Ovra's extensions folder",
                folder.display()
            )));
        }
        let own = real(&profile.data_dir)?;
        if !own.is_dir() || !inside(&own, "ext-data") {
            return Err(invalid(format!(
                "an extension's data folder {} must be in Ovra's ext-data folder",
                own.display()
            )));
        }
        // Projects outside the home folder would show through the system's
        // folders; those in it are hidden with it.
        let projects: Vec<PathBuf> = profile.hide.iter().filter_map(|p| real(p).ok()).collect();
        let secret: Vec<PathBuf> = KEYS_IN_HOME
            .iter()
            .chain(&AGENT_STATE_IN_HOME)
            .chain(&NEVER_BOUND)
            .chain(&NEVER_READ)
            .map(|name| home.join(name))
            .collect();
        let meets = |a: &Path, b: &Path| a.starts_with(b) || b.starts_with(a);
        let mut read = Vec::new();
        for path in &profile.read {
            let Ok(path) = real(path) else { continue };
            let refuse = |why: &str| {
                Err(invalid(format!(
                    "the sandbox does not let an extension read {}: {why}",
                    path.display()
                )))
            };
            if home.starts_with(&path) {
                return refuse("it holds the home folder");
            }
            if meets(&path, &data) || setup.hidden.iter().any(|h| meets(&path, h)) {
                return refuse("it is Ovra's");
            }
            if projects.iter().any(|p| meets(&path, p)) {
                return refuse("it is a project's");
            }
            if secret.iter().any(|s| meets(&path, s)) {
                return refuse("it holds keys or an agent's settings");
            }
            read.push(path);
        }
        let mut plan = Self {
            home: home.clone(),
            mounts: Vec::new(),
            writable: vec!["/tmp".into(), "/dev".into()],
            network: profile.network.clone(),
            forward: Vec::new(),
            path: OsString::new(),
            temporary: Vec::new(),
            bound_made: Vec::new(),
            record: None,
            agent_state: None,
            work_env: None,
            kind: Kind::Ext { data: own.clone() },
        };
        plan.hide(setup, &home);
        // Every person's home: the folder that holds this one, when it is
        // a `home` folder somewhere else than `/home`.
        let homes = home.parent().filter(|p| p.ends_with("home"));
        let private = PRIVATE.iter().map(Path::new).chain(homes);
        for path in private.filter_map(|p| real(p).ok()) {
            let covered = plan
                .mounts
                .iter()
                .any(|m| matches!(m, Mount::Tmpfs(t) if path.starts_with(t)));
            if path.is_dir() && !covered {
                plan.mounts.push(Mount::Tmpfs(path));
            }
        }
        for project in projects {
            let covered = plan
                .mounts
                .iter()
                .any(|m| matches!(m, Mount::Tmpfs(t) if project.starts_with(t)));
            if project.is_dir() && !covered && !home.starts_with(&project) {
                plan.mounts.push(Mount::Tmpfs(project));
            }
        }
        plan.path = path(setup, &home, &read);
        plan.mounts.extend(read.into_iter().map(Mount::Ro));
        plan.mounts.push(Mount::Ro(folder));
        plan.rw(own);
        // The socket of its own netproxy, which the helper bridges.
        if let ProfileNetwork::Proxy { address, .. } = &profile.network {
            plan.mounts.push(Mount::Ro(real(Path::new(address))?));
        }
        Ok(plan)
    }
}

/// The run's `PATH`: Ovra's absolute entries outside the home folder, and
/// those in a folder it reads.
fn path(setup: &Setup, home: &Path, read: &[PathBuf]) -> OsString {
    let kept: Vec<PathBuf> = std::env::split_paths(&setup.path)
        .filter(|entry| {
            entry.is_absolute()
                && (!entry.starts_with(home) || read.iter().any(|r| entry.starts_with(r)))
                && !home.starts_with(entry)
        })
        .collect();
    std::env::join_paths(kept).unwrap_or_default()
}
