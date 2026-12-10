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
    wildcard(&p, &n, |c| *c == '*', |c, x| *c == '?' || c == x)
}

/// Whether `pattern` matches all of `items`, where an item `star` says is
/// any run of items and every other matches one item as `one` says. It
/// goes back only to the last star, so it takes at most pattern times
/// items steps: a pattern of many stars (`*a*a*a…`, a command's
/// substitutions read as `*`) cannot make a check hang, as a recursive
/// try of every split did.
pub fn wildcard<P, T>(
    pattern: &[P],
    items: &[T],
    star: impl Fn(&P) -> bool,
    one: impl Fn(&P, &T) -> bool,
) -> bool {
    let (mut p, mut i) = (0, 0);
    // The last star seen and the first item it has not taken yet.
    let mut back: Option<(usize, usize)> = None;
    while i < items.len() {
        if pattern.get(p).is_some_and(&star) {
            back = Some((p, i));
            p += 1;
        } else if pattern.get(p).is_some_and(|x| one(x, &items[i])) {
            p += 1;
            i += 1;
        } else if let Some((at, taken)) = back {
            // The star takes one more item, and the rest tries again.
            back = Some((at, taken + 1));
            p = at + 1;
            i = taken + 1;
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(star)
}
