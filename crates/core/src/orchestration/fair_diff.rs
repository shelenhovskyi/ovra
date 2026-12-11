//! A diff cut to fit a message, fairly between its files: each file gets
//! an equal share of the room, and what a small file leaves goes to the
//! bigger ones. Cut from the start instead, one generated file (a
//! lockfile, a snapshot) took the whole room and the files after it were
//! lost (Orca's `allocateBudgetFairly`, item G8 of the 2026-12-11
//! comparison).

/// `diff` (git's patch text) cut so that its cost, counted by `cost` per
/// character, fits in `room`; a file cut short ends with a line that says
/// so. A file's part starts at its `diff --git` line; text before the
/// first one counts as a file of its own.
pub(super) fn cut(diff: &str, room: usize, cost: impl Fn(char) -> usize) -> String {
    let files = split(diff);
    let costs: Vec<usize> = files.iter().map(|f| f.chars().map(&cost).sum()).collect();
    if costs.iter().sum::<usize>() <= room {
        return diff.to_owned();
    }
    let shares = shares(&costs, room.saturating_sub(files.len() * CUT.len()));
    let mut out = String::with_capacity(room);
    for (file, share) in files.iter().zip(shares) {
        let mut used = 0;
        let end = file
            .char_indices()
            .find(|(_, c)| {
                used += cost(*c);
                used > share
            })
            .map(|(at, _)| at);
        match end {
            None => out.push_str(file),
            Some(at) => {
                // Whole lines only, so no line reads as another.
                let at = file[..at].rfind('\n').map_or(0, |n| n + 1);
                out.push_str(&file[..at]);
                out.push_str(CUT);
            }
        }
    }
    out
}

/// What ends a file's part that was cut short.
const CUT: &str = "(this file's diff cut short)\n";

/// Each file's part of git's patch text, in order.
fn split(diff: &str) -> Vec<&str> {
    let mut starts: Vec<usize> = diff
        .match_indices("diff --git ")
        .map(|(at, _)| at)
        .filter(|at| *at == 0 || diff[..*at].ends_with('\n'))
        .collect();
    if starts.first() != Some(&0) {
        starts.insert(0, 0);
    }
    starts
        .iter()
        .zip(starts.iter().skip(1).chain([&diff.len()]))
        .map(|(a, b)| &diff[*a..*b])
        .filter(|part| !part.is_empty())
        .collect()
}

/// Max-min fair shares of `room` for parts that need `costs`: the smallest
/// first, each given what it needs up to an equal part of what is left.
fn shares(costs: &[usize], room: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..costs.len()).collect();
    order.sort_by_key(|i| costs[*i]);
    let mut shares = vec![0; costs.len()];
    let mut left = room;
    for (done, i) in order.iter().enumerate() {
        let equal = left / (costs.len() - done);
        shares[*i] = costs[*i].min(equal);
        left -= shares[*i];
    }
    shares
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, lines: usize) -> String {
        let mut text =
            format!("diff --git a/{name} b/{name}\n--- a/{name}\n+++ b/{name}\n@@ -0,0 +1 @@\n");
        for n in 0..lines {
            text.push_str(&format!("+line {n} of {name}\n"));
        }
        text
    }

    #[test]
    fn one_huge_file_leaves_the_small_ones_whole() {
        let diff = format!(
            "{}{}{}",
            file("a.rs", 3),
            file("Cargo.lock", 5000),
            file("b.rs", 3)
        );
        let out = cut(&diff, 4000, char::len_utf8);
        assert!(out.len() <= 4000, "{}", out.len());
        assert!(out.contains(&file("a.rs", 3)), "{out}");
        assert!(out.contains(&file("b.rs", 3)), "{out}");
        assert!(out.contains("+line 0 of Cargo.lock"), "{out}");
        assert_eq!(out.matches(CUT).count(), 1, "{out}");
    }

    #[test]
    fn what_fits_stays_as_it_was() {
        let diff = format!("{}{}", file("a.rs", 3), file("b.rs", 3));
        assert_eq!(cut(&diff, 10_000, char::len_utf8), diff);
    }

    #[test]
    fn equal_big_files_share_equally_and_keep_whole_lines() {
        let diff = format!("{}{}", file("a.rs", 400), file("b.rs", 400));
        let out = cut(&diff, 3000, char::len_utf8);
        let a = out.find("diff --git a/b.rs").unwrap_or(0);
        let (first, second) = out.split_at(a);
        assert!(
            first.len().abs_diff(second.len()) < 64,
            "{} {}",
            first.len(),
            second.len()
        );
        assert!(
            out.lines()
                .all(|l| l.starts_with(['d', '-', '+', '@', '('])),
            "{out}"
        );
    }

    #[test]
    fn shares_never_exceed_the_room() {
        let costs = [10, 7000, 300, 0, 50];
        for room in [0, 5, 100, 1000, 8000] {
            assert!(shares(&costs, room).iter().sum::<usize>() <= room);
        }
        assert_eq!(shares(&costs, 8000), costs.to_vec());
    }
}
