//! `ovra://` links (Slack, a browser, a pull request, the phone): each one
//! only opens and shows something in the main window, never starts an
//! agent, answers a request or changes a file. A clone link fills the clone
//! form, and the person presses Clone (`ui/src/outside/links.ts`).
//!
//! - `ovra://task/<session>`: the task, in its own project;
//! - `ovra://project/<project>`: a project Ovra knows;
//! - `ovra://clone?url=<https address>`: the clone form, filled in.
//!
//! Anything else, or a link longer than [`MAX_LINK`], is `Unknown`: Ovra
//! says it cannot open it, without repeating it, and the window hears
//! nothing.

use tauri::Url;

/// The longest link Ovra reads, in bytes.
const MAX_LINK: usize = 2048;

/// The longest task or project id a link may name.
const MAX_ID: usize = 128;

/// What one link opens.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Link {
    Task { id: String },
    Project { id: String },
    Clone { url: String },
    Unknown,
}

/// Whether `arg` is an `ovra:` link rather than a path.
pub(crate) fn is_link(arg: &str) -> bool {
    arg.get(..5)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("ovra:"))
}

/// What `text` opens; `Unknown` when it is not a link Ovra makes.
pub(crate) fn link(text: &str) -> Link {
    parse(text).unwrap_or(Link::Unknown)
}

fn parse(text: &str) -> Option<Link> {
    if text.len() > MAX_LINK || !is_link(text) {
        return None;
    }
    let url = Url::parse(text).ok()?;
    if url.scheme() != "ovra"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    match url.host_str()? {
        "task" if url.query().is_none() => Some(Link::Task {
            id: id(url.path())?,
        }),
        "project" if url.query().is_none() => Some(Link::Project {
            id: id(url.path())?,
        }),
        "clone" if matches!(url.path(), "" | "/") => {
            let mut pairs = url.query_pairs();
            let (key, value) = pairs.next()?;
            if key != "url" || pairs.next().is_some() || !https_address(&value) {
                return None;
            }
            Some(Link::Clone {
                url: value.into_owned(),
            })
        }
        _ => None,
    }
}

/// The one id in `path` (`/<id>`, a trailing `/` allowed): letters, digits
/// and `-_.:` only, so nothing in it reads as a path or needs decoding.
fn id(path: &str) -> Option<String> {
    let id = path.strip_prefix('/')?;
    let id = id.strip_suffix('/').unwrap_or(id);
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_.:".contains(c);
    (!id.is_empty() && id.len() <= MAX_ID && id.chars().all(plain)).then(|| id.to_owned())
}

/// An ASCII `https://HOST/PATH` address with no user part, space, control
/// character or backslash (no look-alike letters or bidi marks in the
/// form). The core checks it again before it clones (`ovra_forge`
/// `clone_url`); this only keeps the form from showing something it would
/// refuse.
fn https_address(address: &str) -> bool {
    let Some(rest) = address.strip_prefix("https://") else {
        return false;
    };
    let Some((authority, path)) = rest.split_once('/') else {
        return false;
    };
    address.len() <= MAX_LINK
        && address.is_ascii()
        && !authority.is_empty()
        && !authority.contains('@')
        && !path.trim_matches('/').is_empty()
        && !address
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: &str) -> Link {
        Link::Task { id: id.to_owned() }
    }

    #[test]
    fn a_task_link_names_its_session() {
        assert_eq!(link("ovra://task/s12"), task("s12"));
        assert_eq!(link("ovra://task/s12/"), task("s12"));
        assert_eq!(link("OVRA://task/ext-a-1"), task("ext-a-1"));
        assert_eq!(
            link("ovra://project/worktree:s3"),
            Link::Project {
                id: "worktree:s3".to_owned()
            }
        );
    }

    #[test]
    fn a_clone_link_carries_an_https_address() {
        assert_eq!(
            link("ovra://clone?url=https%3A%2F%2Fgithub.com%2Fowner%2Frepo"),
            Link::Clone {
                url: "https://github.com/owner/repo".to_owned()
            }
        );
        assert_eq!(
            link("ovra://clone/?url=https://example.com/a/b.git"),
            Link::Clone {
                url: "https://example.com/a/b.git".to_owned()
            }
        );
    }

    #[test]
    fn anything_else_is_unknown() {
        for text in [
            "ovra://",
            "ovra:task/s1",
            "ovra://task/",
            "ovra://task/s1/more",
            "ovra://task/..",
            "ovra://task/%2E%2E",
            "ovra://task/s%201",
            "ovra://task/s1?allow=1",
            "ovra://task/s1#x",
            "ovra://me@task/s1",
            "ovra://task:9/s1",
            "ovra://approve/s1",
            "ovra://start?text=rm",
            "ovra://clone",
            "ovra://clone?url=http://github.com/a/b",
            "ovra://clone?url=file:///etc",
            "ovra://clone?url=ext::sh%20-c%20x",
            "ovra://clone?url=git@github.com:a/b.git",
            "ovra://clone?url=https://me:token@github.com/a/b",
            "ovra://clone?url=https://github.com/",
            "ovra://clone?url=https://github.com/a%20b",
            "ovra://clone?url=https://g%D1%96thub.com/a/b",
            "ovra://clone?url=https://github.com/a/%E2%80%AEb",
            "ovra://clone?url=https://github.com/a/b&url=https://x.org/c",
            "ovra://clone?url=https://github.com/a/b&depth=1",
            "ovra://clone/x?url=https://github.com/a/b",
            "https://task/s1",
        ] {
            assert_eq!(link(text), Link::Unknown, "{text}");
        }
        let long = format!("ovra://task/{}", "a".repeat(MAX_ID + 1));
        assert_eq!(link(&long), Link::Unknown);
        let longer = format!(
            "ovra://clone?url=https://github.com/a/{}",
            "b".repeat(MAX_LINK)
        );
        assert_eq!(link(&longer), Link::Unknown);
    }

    #[test]
    fn only_ovra_links_are_links() {
        assert!(is_link("ovra://task/s1"));
        assert!(is_link("Ovra:x"));
        assert!(!is_link("ovra"));
        assert!(!is_link("/home/ovra://x"));
        assert!(!is_link("src/main.rs"));
    }

    #[test]
    fn a_link_goes_to_the_window_as_its_kind() {
        let sent = serde_json::to_value(task("s1")).expect("json");
        assert_eq!(sent, serde_json::json!({ "kind": "task", "id": "s1" }));
        let sent = serde_json::to_value(Link::Unknown).expect("json");
        assert_eq!(sent, serde_json::json!({ "kind": "unknown" }));
    }
}
