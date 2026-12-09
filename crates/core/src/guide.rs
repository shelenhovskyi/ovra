//! Ovra's user guide (`docs/guide/`), built in, so an agent asked about
//! Ovra itself ("where do I turn on the sandbox?", "why does my task
//! wait?") answers from it instead of guessing (`docs/specs/about-ovra.md`).
//! Workers and leads look it up with the `about_ovra` tool; the
//! Coordinator, which has no Ovra tools, asks for it with a `GUIDE` line
//! (`orchestration/answer.rs`).

use crate::protocol::ProtocolError;
use crate::protocol::policy::AccessLevel;
use crate::services::ToolCaller;

/// Every page of the guide, in its index's order.
const PAGES: [&str; 7] = [
    include_str!("../../../docs/guide/first-task.md"),
    include_str!("../../../docs/guide/task-modes.md"),
    include_str!("../../../docs/guide/safety.md"),
    include_str!("../../../docs/guide/keep-and-undo.md"),
    include_str!("../../../docs/guide/groups.md"),
    include_str!("../../../docs/guide/window.md"),
    include_str!("../../../docs/guide/settings.md"),
];

/// Most characters of the guide one answer carries: about 2,000 tokens.
pub(crate) const MOST: usize = 8_000;

/// Most bytes of a query that count: a longer one is cut, so a look-up
/// stays quick whatever an agent sends.
const QUERY: usize = 200;

/// Words that say nothing about where to look.
const SKIP: &[&str] = &[
    "the", "and", "for", "how", "what", "where", "when", "why", "who", "which", "does", "doesn",
    "can", "could", "should", "would", "will", "with", "this", "that", "there", "here", "from",
    "into", "about", "ovra", "ovra's", "is", "are", "was", "you", "your", "my", "me", "we", "do",
    "it", "its", "an", "to", "in", "on", "of", "at", "or", "if", "be", "so", "by", "up", "no",
    "not", "i'm", "want", "need", "find",
];

/// One `##` section of a page; a page's lead text is a section with no
/// heading of its own.
struct Section {
    page: &'static str,
    heading: &'static str,
    text: &'static str,
}

fn sections() -> Vec<Section> {
    let mut out = Vec::new();
    for page in PAGES {
        let (title, rest) = page.split_once('\n').unwrap_or((page, ""));
        let title = title.trim_start_matches('#').trim();
        let mut parts = rest.split("\n## ");
        let lead = parts.next().unwrap_or("").trim();
        if !lead.is_empty() {
            out.push(Section {
                page: title,
                heading: "",
                text: lead,
            });
        }
        for part in parts {
            let (heading, text) = part.split_once('\n').unwrap_or((part, ""));
            out.push(Section {
                page: title,
                heading: heading.trim(),
                text: text.trim(),
            });
        }
    }
    out
}

/// The query's words that may name a place: lower case, without
/// punctuation or a plural `s`, without [`SKIP`].
fn words(query: &str) -> Vec<String> {
    let mut out: Vec<String> = cut(query, QUERY)
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .map(|w| w.trim_matches('\'').to_lowercase())
        .filter(|w| w.chars().count() > 1 && !SKIP.contains(&w.as_str()))
        .map(|w| match w.strip_suffix('s') {
            Some(stem) if stem.len() > 3 && !stem.ends_with('s') => stem.to_owned(),
            _ => w,
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// How well `section` matches `words`: a word in its heading or page
/// title counts three, one in its text one.
fn score(section: &Section, words: &[String]) -> usize {
    let heading = format!("{} {}", section.page, section.heading).to_lowercase();
    let text = section.text.to_lowercase();
    words
        .iter()
        .map(|w| {
            if heading.contains(w.as_str()) {
                3
            } else {
                usize::from(text.contains(w.as_str()))
            }
        })
        .sum()
}

/// The guide's pages and sections, one line each: what to ask for.
pub(crate) fn contents() -> String {
    let mut out = String::from("Ovra's guide. Ask about_ovra with a section's words.\n");
    let mut page = "";
    for section in sections() {
        if section.page != page {
            page = section.page;
            out.push_str(&format!("\n{page}\n"));
        }
        if !section.heading.is_empty() {
            out.push_str(&format!("- {}\n", section.heading));
        }
    }
    out
}

/// The sections that best match `query`, best first, as Markdown, within
/// `most` characters; `None` when no section has any of its words.
pub(crate) fn look_up(query: &str, most: usize) -> Option<String> {
    let words = words(query);
    let mut found: Vec<(usize, Section)> = sections()
        .into_iter()
        .map(|s| (score(&s, &words), s))
        .filter(|(score, _)| *score > 0)
        .collect();
    // Best first; among equals, the guide's own order.
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    let best = found.first()?.0;
    let mut out = String::new();
    for (score, section) in found {
        // Only sections near the best: a stray word pulls in nothing.
        if score * 2 < best {
            break;
        }
        let title = if section.heading.is_empty() {
            section.page.to_owned()
        } else {
            format!("{} > {}", section.page, section.heading)
        };
        let block = format!("## {title}\n\n{}\n\n", section.text);
        if out.len() + block.len() > most {
            if out.is_empty() {
                out.push_str(cut(&block, most));
            }
            break;
        }
        out.push_str(&block);
    }
    Some(out.trim_end().to_owned())
}

/// `text` cut to at most `most` bytes, at a character's edge.
fn cut(text: &str, most: usize) -> &str {
    let mut end = most.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn level_name(level: AccessLevel) -> &'static str {
    match level {
        AccessLevel::AskFirst => "Ask first",
        AccessLevel::EditFiles => "Edit files",
        AccessLevel::WorkAlone => "Work alone",
        AccessLevel::Auto => "Auto",
        AccessLevel::Bypass => "Bypass",
    }
}

impl crate::Core {
    /// `about_ovra`: the guide's sections on `query`, or its contents
    /// without one, and what holds for the caller now: its task's level,
    /// the project's level for new tasks and whether a sandbox works here.
    pub fn about_ovra(
        &self,
        caller: &ToolCaller,
        query: Option<&str>,
    ) -> Result<String, ProtocolError> {
        let found = match query.map(str::trim).filter(|q| !q.is_empty()) {
            None => contents(),
            Some(query) => look_up(query, MOST)
                .unwrap_or_else(|| format!("Nothing in Ovra's guide matches that. {}", contents())),
        };
        let mut now = String::from("\n\nNow:\n");
        if let Some(level) = crate::agents::decides_at(self, &caller.session) {
            now.push_str(&format!("- This task runs at {}.\n", level_name(level)));
        }
        if let Ok(policy) = self.project_store().policy(&caller.project) {
            let level = crate::policy::access::level(&policy);
            now.push_str(&format!(
                "- New tasks in this project start at {} (Settings > Access).\n",
                level_name(level)
            ));
        }
        let sandbox = self.sandbox().is_some_and(|s| {
            matches!(s.status(), crate::services::SandboxStatus::Available { .. })
        });
        now.push_str(if sandbox {
            "- A sandbox works on this computer (Settings > Access > Sandbox).\n"
        } else {
            "- No sandbox works on this computer now (Settings > Access > Sandbox).\n"
        });
        Ok(found + &now)
    }
}

#[cfg(test)]
mod tests;
