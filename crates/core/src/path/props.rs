//! Properties of [`RelPath`] over generated input: whatever a front end
//! or an agent sends, a path that parses stays under its project.

use std::path::{Component, Path};

use proptest::prelude::*;

use super::RelPath;

/// 256 cases a run; `PROPTEST_CASES` asks for more in a longer search.
fn config() -> ProptestConfig {
    ProptestConfig {
        cases: std::env::var("PROPTEST_CASES")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(256),
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

/// Paths made of the pieces escapes are built from.
fn tricky() -> impl Strategy<Value = String> {
    let segment = prop_oneof![
        Just(String::new()),
        Just(".".to_owned()),
        Just("..".to_owned()),
        Just("...".to_owned()),
        Just("C:".to_owned()),
        Just("c:x".to_owned()),
        Just("a:b".to_owned()),
        Just("file:".to_owned()),
        Just("\\".to_owned()),
        Just("\0".to_owned()),
        Just("NUL".to_owned()),
        Just(".git".to_owned()),
        Just("GIT~1".to_owned()),
        Just("a. ".to_owned()),
        "[a-z.]{1,4}",
    ];
    (any::<bool>(), proptest::collection::vec(segment, 0..6))
        .prop_map(|(lead, parts)| format!("{}{}", if lead { "/" } else { "" }, parts.join("/")))
}

fn root() -> &'static Path {
    Path::new(if cfg!(windows) { "C:\\p" } else { "/p" })
}

/// Whether `path` names only plain names below the root, nothing that
/// climbs, restarts at a root or a drive.
fn stays_under(path: &RelPath) -> bool {
    let full = path.under(root());
    full.strip_prefix(root())
        .is_ok_and(|rest| rest.components().all(|c| matches!(c, Component::Normal(_))))
}

proptest! {
    #![proptest_config(config())]

    /// A parsed path is in its normal form, parses to itself again, and
    /// stays under the project root once joined to it.
    #[test]
    fn a_parsed_path_stays_under_the_root(raw in prop_oneof![tricky(), "\\PC{0,30}"]) {
        if let Ok(path) = RelPath::parse(&raw) {
            let text = path.as_str();
            prop_assert!(!text.starts_with('/') && !text.ends_with('/'), "{text:?}");
            prop_assert!(text.is_empty() || text.split('/').all(|s| !s.is_empty() && s != "." && s != ".."));
            prop_assert!(!text.contains('\\') && !text.contains('\0'));
            prop_assert_eq!(RelPath::parse(text), Ok(path.clone()));
            prop_assert!(stays_under(&path), "{raw:?} -> {text:?}");
        }
    }

    /// A child of a parsed path stays under the root too, whatever name
    /// it is given.
    #[test]
    fn a_joined_name_stays_under_the_root(base in tricky(), name in prop_oneof![tricky(), "\\PC{0,12}"]) {
        if let Ok(child) = RelPath::parse(&base).and_then(|path| path.join(&name)) {
            prop_assert!(stays_under(&child), "{base:?} + {name:?}");
        }
    }
}
