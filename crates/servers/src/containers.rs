//! The person's own docker, read only ([`Containers`]): every few seconds
//! `docker ps` lists the compose containers started from a project's
//! folder, and `docker logs -f` follows each running one. Ovra never
//! starts, stops or runs anything in them, and never reads the project's
//! compose files (`docs/specs/logs.md`, containers).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{ContainerInfo, ContainerSink, Containers, Result};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::Command;
use tokio::task::JoinHandle;

/// How often the list is read.
const EVERY: Duration = Duration::from_secs(3);
/// How long a list waits after docker failed (its daemon is not running).
const AFTER_FAILURE: Duration = Duration::from_secs(30);
/// The longest `docker ps` may take.
const PS_TIMEOUT: Duration = Duration::from_secs(10);
/// Lines a container's log starts with the first time it is followed.
const FIRST_LINES: u32 = 200;
/// A longer line is cut here; the log cuts it shorter still.
const MAX_LINE: usize = 64 * 1024;

const FORMAT: &str = "{{.Names}}\t{{.Label \"com.docker.compose.service\"}}\t{{.Label \"com.docker.compose.project.working_dir\"}}\t{{.State}}";

/// [`Containers`] over the `docker` found on `PATH`.
#[derive(Debug)]
pub struct DockerContainers {
    docker: Option<PathBuf>,
    every: Duration,
    watched: Mutex<BTreeSet<PathBuf>>,
}

impl Default for DockerContainers {
    fn default() -> Self {
        Self::with(on_path("docker"), EVERY)
    }
}

impl DockerContainers {
    fn with(docker: Option<PathBuf>, every: Duration) -> Self {
        Self {
            docker,
            every,
            watched: Mutex::new(BTreeSet::new()),
        }
    }
}

impl Containers for DockerContainers {
    fn watch(&self, root: &Path, sink: Arc<dyn ContainerSink>) -> Result<()> {
        let Some(docker) = self.docker.clone() else {
            return Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "docker is not on PATH",
            ));
        };
        let runtime = tokio::runtime::Handle::try_current()
            .map_err(|e| ProtocolError::new(ErrorCode::Internal, e.to_string()))?;
        let fresh = self
            .watched
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(root.to_owned());
        if fresh {
            runtime.spawn(run(docker, root.to_owned(), sink, self.every));
        }
        Ok(())
    }
}

fn on_path(name: &str) -> Option<PathBuf> {
    let names = if cfg!(windows) {
        vec![format!("{name}.exe")]
    } else {
        vec![name.to_owned()]
    };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .flat_map(|dir| names.iter().map(move |n| dir.join(n)))
        .find(|path| path.is_file())
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

async fn run(docker: PathBuf, root: PathBuf, sink: Arc<dyn ContainerSink>, every: Duration) {
    let mut shown: Option<Vec<ContainerInfo>> = None;
    let mut followed: BTreeMap<String, JoinHandle<()>> = BTreeMap::new();
    // When a container's following ended, so taking it up again goes on
    // from there instead of repeating its last lines.
    let mut ended: BTreeMap<String, u64> = BTreeMap::new();
    loop {
        followed.retain(|name, follow| {
            if follow.is_finished() {
                ended.insert(name.clone(), now_secs());
            }
            !follow.is_finished()
        });
        let wait = match ps(&docker, &root).await {
            Some(list) => {
                if shown.as_ref() != Some(&list) {
                    sink.containers(list.clone());
                }
                for c in list.iter().filter(|c| c.running) {
                    if !followed.contains_key(&c.name) {
                        let since = ended.get(&c.name).copied();
                        let follow = follow(docker.clone(), c.name.clone(), since, sink.clone());
                        followed.insert(c.name.clone(), tokio::spawn(follow));
                    }
                }
                shown = Some(list);
                every
            }
            None => every.max(AFTER_FAILURE),
        };
        tokio::time::sleep(wait).await;
    }
}

/// The compose containers of `root` and the folders inside it; `None` when
/// docker failed.
async fn ps(docker: &Path, root: &Path) -> Option<Vec<ContainerInfo>> {
    let mut command = Command::new(docker);
    command
        .args(["ps", "-a", "--filter", "label=com.docker.compose.project"])
        .args(["--format", FORMAT])
        .stdin(Stdio::null())
        .kill_on_drop(true);
    let out = tokio::time::timeout(PS_TIMEOUT, command.output())
        .await
        .ok()?
        .ok()?;
    out.status
        .success()
        .then(|| parse(&String::from_utf8_lossy(&out.stdout), root))
}

/// `docker ps` lines of [`FORMAT`], those of `root` and below, by name.
fn parse(listed: &str, root: &Path) -> Vec<ContainerInfo> {
    let mut list: Vec<ContainerInfo> = listed
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let (name, service, dir, state) = (
                fields.next()?,
                fields.next()?,
                fields.next()?,
                fields.next()?,
            );
            (!dir.is_empty() && Path::new(dir).starts_with(root)).then(|| ContainerInfo {
                name: name.to_owned(),
                service: service.to_owned(),
                running: state == "running",
            })
        })
        .collect();
    list.sort_by(|a, b| a.name.cmp(&b.name));
    list
}

/// Follows a container's output and errors until it stops.
async fn follow(docker: PathBuf, name: String, since: Option<u64>, sink: Arc<dyn ContainerSink>) {
    let mut command = Command::new(&docker);
    command.args(["logs", "--follow"]);
    match since {
        Some(at) => command.args(["--since", &at.to_string()]),
        None => command.args(["--tail", &FIRST_LINES.to_string()]),
    };
    command
        .arg(&name)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let Ok(mut child) = command.spawn() else {
        return;
    };
    let errors = child.stderr.take().map(|e| {
        let (name, sink) = (name.clone(), sink.clone());
        tokio::spawn(async move { lines(e, &name, sink).await })
    });
    if let Some(out) = child.stdout.take() {
        lines(out, &name, sink).await;
    }
    if let Some(errors) = errors {
        let _ = errors.await;
    }
    let _ = child.wait().await;
}

async fn lines(stream: impl AsyncRead + Unpin, name: &str, sink: Arc<dyn ContainerSink>) {
    let mut reader = BufReader::new(stream);
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line).await {
            Ok(0) | Err(_) => return,
            Ok(_) => {
                line.truncate(MAX_LINE);
                let text = String::from_utf8_lossy(&line);
                sink.output(name, text.trim_end_matches(['\n', '\r']).to_owned());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_projects_containers_are_listed_by_name() {
        let listed = "b-web-1\tweb\t/work/b\trunning\n\
                      a-web-1\tweb\t/work/a\trunning\n\
                      a-db-1\tdb\t/work/a/docker\texited\n\
                      ab-1\tx\t/work/ab\trunning\n\
                      bad line\n";
        let list = parse(listed, Path::new("/work/a"));
        let shown: Vec<(&str, &str, bool)> = list
            .iter()
            .map(|c| (c.name.as_str(), c.service.as_str(), c.running))
            .collect();
        assert_eq!(shown, [("a-db-1", "db", false), ("a-web-1", "web", true)]);
    }

    #[test]
    fn without_docker_watching_is_refused() {
        let containers = DockerContainers::with(None, EVERY);
        let sink: Arc<dyn ContainerSink> = Arc::new(Seen::default());
        let refused = containers.watch(Path::new("/work/a"), sink);
        assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::Unavailable));
    }

    #[derive(Debug, Default)]
    struct Seen {
        lists: Mutex<Vec<Vec<ContainerInfo>>>,
        lines: Mutex<Vec<(String, String)>>,
    }

    impl ContainerSink for Seen {
        fn containers(&self, list: Vec<ContainerInfo>) {
            self.lists.lock().expect("lists").push(list);
        }
        fn output(&self, name: &str, line: String) {
            self.lines
                .lock()
                .expect("lines")
                .push((name.to_owned(), line));
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn running_containers_are_listed_once_and_followed() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().expect("dir");
        let root = dir.path().join("app");
        let docker = dir.path().join("docker");
        let script = format!(
            "#!/bin/sh\ncase \"$1\" in\n\
             ps) printf 'app-db-1\\tdb\\t{root}\\trunning\\nother-1\\tweb\\t/elsewhere\\trunning\\n' ;;\n\
             logs) echo \"$*\"; echo 'oops' >&2; exec sleep 5 ;;\n\
             esac\n",
            root = root.display()
        );
        std::fs::write(&docker, script).expect("script");
        std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).expect("mode");
        let containers = DockerContainers::with(Some(docker), Duration::from_millis(20));
        let seen = Arc::new(Seen::default());
        containers.watch(&root, seen.clone()).expect("watch");
        containers.watch(&root, seen.clone()).expect("watch again");
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while seen.lines.lock().expect("lines").len() < 2 {
            assert!(tokio::time::Instant::now() < deadline, "no lines");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        // A few more rounds: the same list is not told again, the same
        // container not followed twice.
        tokio::time::sleep(Duration::from_millis(100)).await;
        let lists = seen.lists.lock().expect("lists").clone();
        assert_eq!(lists.len(), 1);
        assert_eq!(
            lists[0].iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
            ["app-db-1"]
        );
        let mut lines = seen.lines.lock().expect("lines").clone();
        lines.sort();
        assert_eq!(
            lines,
            [
                (
                    "app-db-1".to_owned(),
                    "logs --follow --tail 200 app-db-1".to_owned()
                ),
                ("app-db-1".to_owned(), "oops".to_owned()),
            ]
        );
    }
}
