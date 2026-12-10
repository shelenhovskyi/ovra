//! Shell glob segments, as the policy and the protected paths compare them.

/// Whether the shell may expand the glob segment `glob` to `name`: `*`
/// and `?` match no leading dot unless the glob starts with one, `[` and
/// `{` are taken to match anything.
pub fn may_match(glob: &str, name: &str) -> bool {
    glob.contains(['[', '{'])
        || ((glob.starts_with('.') || !name.starts_with('.')) && segment(glob, name))
}

pub fn segment(pattern: &str, name: &str) -> bool {
    let (p, n): (Vec<char>, Vec<char>) = (pattern.chars().collect(), name.chars().collect());
    fn go(p: &[char], n: &[char]) -> bool {
        match p.split_first() {
            None => n.is_empty(),
            Some(('*', rest)) => (0..=n.len()).any(|skip| go(rest, &n[skip..])),
            Some(('?', rest)) => !n.is_empty() && go(rest, &n[1..]),
            Some((c, rest)) => n.first() == Some(c) && go(rest, &n[1..]),
        }
    }
    go(&p, &n)
}
