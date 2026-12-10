//! Properties of the glob matching every rule uses: the linear matcher
//! agrees with the plain recursive one on small inputs, and stays fast on
//! patterns of many stars, which made the recursive one hang.

use proptest::prelude::*;

use super::{segment, segments};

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

/// The matcher as first written: tries every split, exponential in stars.
fn plain(p: &[char], n: &[char]) -> bool {
    match p.split_first() {
        None => n.is_empty(),
        Some(('*', rest)) => (0..=n.len()).any(|skip| plain(rest, &n[skip..])),
        Some(('?', rest)) => !n.is_empty() && plain(rest, &n[1..]),
        Some((c, rest)) => n.first() == Some(c) && plain(rest, &n[1..]),
    }
}

fn plain_segments(pattern: &[&str], path: &[&str]) -> bool {
    match pattern.split_first() {
        None => path.is_empty(),
        Some((&"**", rest)) => (0..=path.len()).any(|skip| plain_segments(rest, &path[skip..])),
        Some((first, rest)) => match path.split_first() {
            Some((name, more)) => segment(first, name) && plain_segments(rest, more),
            None => false,
        },
    }
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn a_segment_matches_as_the_plain_matcher_does(pattern in "[ab*?]{0,8}", name in "[ab]{0,8}") {
        let (p, n): (Vec<char>, Vec<char>) = (pattern.chars().collect(), name.chars().collect());
        prop_assert_eq!(segment(&pattern, &name), plain(&p, &n));
    }

    #[test]
    fn a_path_matches_as_the_plain_matcher_does(
        pattern in proptest::collection::vec(prop_oneof![Just("**"), Just("*"), Just("a"), Just("a*"), Just("b")], 0..6),
        path in proptest::collection::vec(prop_oneof![Just("a"), Just("ab"), Just("b")], 0..6),
    ) {
        prop_assert_eq!(segments(&pattern, &path), plain_segments(&pattern, &path));
    }
}

/// What the fuzz target found hanging (2026-12-10): fifty substitutions,
/// each read as a `*`, against a long name. The plain matcher would not
/// end before the test runner's 3 s limit.
#[test]
fn many_stars_match_at_once() {
    let pattern = format!("{}z", "*a".repeat(60));
    assert!(!segment(&pattern, &"a".repeat(200)));
    let mut globs = vec!["**", "a"];
    globs.extend(["**"; 30]);
    globs.push("b");
    assert!(!segments(&globs, &["a"; 60]));
}
