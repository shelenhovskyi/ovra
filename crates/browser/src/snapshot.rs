//! The accessibility tree as text (`Accessibility.getFullAXTree`), one
//! line per element: `- role "name" [ref=e12]`. An element keeps its ref
//! while it exists, across snapshots and actions; a ref is never given to
//! another element, so one of an element that is gone fails.
//!
//! The last whole tree the agent read is kept, so that an action can answer
//! what changed since ([`changes`]) instead of the whole tree again.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;

use ovra_services::Result;
use ovra_services::protocol::{ErrorCode, ProtocolError};
use serde_json::Value;

/// Names are cut to this many characters.
const NAME_LIMIT: usize = 200;
/// A snapshot is cut after this many bytes, with [`CUT`] in place of the
/// rest.
const OUTPUT_LIMIT: usize = 64 << 10;
const CUT: &str =
    "- (cut at 64 KiB: snapshot a ref, or pass a smaller depth or a query, for the rest)\n";
/// The most bytes [`changes`] answers; past it the agent reads the tree
/// again itself, with a query if it is big.
const CHANGES_LIMIT: usize = 4 << 10;
/// Refs a page remembers before it forgets them all (and numbers on).
const REFS_KEPT: usize = 50_000;

/// The refs of a page and the last whole tree the agent read.
#[derive(Debug, Default)]
pub(crate) struct Refs {
    /// Ref to the element's `backendNodeId`.
    nodes: HashMap<String, i64>,
    /// The other way round: an element seen again gets its ref back.
    by_node: HashMap<i64, String>,
    /// Ref to the element's name, or its role without one, for the person
    /// watching (`Browser::locate`).
    names: HashMap<String, String>,
    /// The number the next new ref gets, less one.
    next: u64,
    /// The last whole, uncut tree the agent read, for [`changes`].
    seen: Option<Vec<Line>>,
    /// How many documents were forgotten: a tree read across a forget is
    /// of the old document, whose ids the new one may reuse.
    documents: u64,
}

impl Refs {
    /// What the element of `target` is called; empty for an unknown ref.
    pub(crate) fn name(&self, target: &str) -> &str {
        self.names.get(target).map_or("", String::as_str)
    }

    pub(crate) fn resolve(&self, target: &str) -> Result<i64> {
        self.nodes.get(target).copied().ok_or_else(|| {
            ProtocolError::new(
                ErrorCode::BadRequest,
                format!("{target} is not a ref of this page: take a new snapshot"),
            )
        })
    }

    /// Counts forgets: read before a tree is asked for, it tells whether
    /// the tree that came back is still of the page's document.
    pub(crate) fn document(&self) -> u64 {
        self.documents
    }

    /// Whether there is a tree to compare with.
    pub(crate) fn has_seen(&self) -> bool {
        self.seen.is_some()
    }

    /// The element's ref, the one it had before if it had one.
    fn of(&mut self, backend: i64, called: &str) -> String {
        let r = match self.by_node.get(&backend) {
            Some(r) => r.clone(),
            None => {
                self.next += 1;
                let r = format!("e{}", self.next);
                self.by_node.insert(backend, r.clone());
                self.nodes.insert(r.clone(), backend);
                r
            }
        };
        // What `locate` and the delete check need; a page cannot grow it.
        self.names
            .insert(r.clone(), called.chars().take(NAME_LIMIT).collect());
        r
    }

    /// The page holds a new document: elements of the old one are gone
    /// and its process may number the new one's elements again, so no ref
    /// carries over. Numbers go on, so no ref is ever given again.
    pub(crate) fn forget(&mut self) {
        self.documents += 1;
        self.nodes.clear();
        self.by_node.clear();
        self.names.clear();
        self.seen = None;
    }
}

/// One line of a rendered tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Line {
    level: usize,
    /// The line past its indent.
    body: String,
    /// The element's ref; `None` for text.
    r: Option<String>,
}

impl Line {
    fn text(&self, base: usize) -> String {
        format!(
            "{}{}\n",
            "  ".repeat(self.level.saturating_sub(base)),
            self.body
        )
    }
}

/// A rendered tree: its lines and whether it was cut.
struct Rendered {
    lines: Vec<Line>,
    cut: bool,
}

impl Rendered {
    fn text(&self) -> String {
        let mut text: String = self.lines.iter().map(|l| l.text(0)).collect();
        if self.cut {
            text.push_str(CUT);
        }
        text
    }
}

/// Renders `nodes` below the element `root` (a `backendNodeId`; the whole
/// page if `None`) at most `depth` levels deep. The whole tree, uncut, is
/// what the next [`changes`] compares with.
pub(crate) fn render(
    nodes: &[Value],
    root: Option<i64>,
    depth: Option<u32>,
    refs: &mut Refs,
) -> Result<String> {
    let rendered = walk(nodes, root, depth, refs)?;
    if root.is_none() && depth.is_none() {
        refs.seen = (!rendered.cut).then(|| rendered.lines.clone());
    }
    Ok(rendered.text())
}

/// What changed in the page's tree since the agent last read it whole:
/// `~` elements that changed, `+ under eN:` elements that came (or moved
/// there), `- gone:` refs of elements that went, or that nothing did.
/// `None` when the agent read no whole tree since the page last changed
/// past what an answer carries; it then reads the tree itself.
pub(crate) fn changes(nodes: &[Value], refs: &mut Refs) -> Option<String> {
    let before = refs.seen.take()?;
    let after = walk(nodes, None, None, refs).ok()?;
    if after.cut {
        return None;
    }
    let text = diff(&before, &after.lines);
    if text.len() > CHANGES_LIMIT {
        return Some(format!(
            "The page changed a lot ({} lines): take browser_snapshot, with a query to read part of it.\n",
            after.lines.len()
        ));
    }
    refs.seen = Some(after.lines);
    Some(text)
}

/// Each element's own lines, by ref: its line and its text, which [`diff`]
/// compares, and the ref of the element it is in.
fn blocks(lines: &[Line]) -> HashMap<&str, (String, Option<&str>)> {
    let mut out: HashMap<&str, (String, Option<&str>)> = HashMap::new();
    // The open elements, by level.
    let mut open: Vec<(usize, &str)> = Vec::new();
    for line in lines {
        while open.last().is_some_and(|(level, _)| *level >= line.level) {
            open.pop();
        }
        match &line.r {
            Some(r) => {
                let parent = open.last().map(|(_, p)| *p);
                out.insert(r, (format!("{}\n", line.body), parent));
                open.push((line.level, r));
            }
            None => {
                if let Some((_, owner)) = open.last()
                    && let Some((own, _)) = out.get_mut(owner)
                {
                    own.push_str(&line.body);
                    own.push('\n');
                }
            }
        }
    }
    out
}

fn diff(before: &[Line], after: &[Line]) -> String {
    let old = blocks(before);
    let new = blocks(after);
    let mut text = String::new();
    // Refs whose lines are shown under an added one already.
    let mut shown: BTreeSet<&str> = BTreeSet::new();
    for (i, line) in after.iter().enumerate() {
        let Some(r) = line.r.as_deref() else { continue };
        if shown.contains(r) {
            continue;
        }
        let (own, parent) = &new[r];
        match old.get(r) {
            Some((was, was_parent)) if was_parent == parent => {
                if was != own {
                    for (n, l) in own.lines().enumerate() {
                        let mark = if n == 0 { "~ " } else { "  " };
                        let _ = writeln!(text, "{mark}{l}");
                    }
                }
            }
            _ => {
                let _ = writeln!(text, "+ under {}:", parent.unwrap_or("the page"));
                for below in after[i..]
                    .iter()
                    .take_while(|l| std::ptr::eq(*l, line) || l.level > line.level)
                {
                    text.push_str("  ");
                    text.push_str(&below.text(line.level));
                    if let Some(r) = below.r.as_deref() {
                        shown.insert(r);
                    }
                }
            }
        }
    }
    let gone: Vec<u64> = before
        .iter()
        .filter_map(|l| l.r.as_deref())
        .filter(|r| !new.contains_key(r))
        .filter_map(|r| r[1..].parse().ok())
        .collect();
    if !gone.is_empty() {
        let _ = writeln!(text, "- gone: {}", ranges(gone));
    }
    if text.is_empty() {
        text.push_str("No change in the accessibility tree.\n");
    }
    text
}

/// `e3-e5, e9` for refs 3, 4, 5 and 9.
fn ranges(mut numbers: Vec<u64>) -> String {
    numbers.sort_unstable();
    numbers.dedup();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < numbers.len() {
        let mut j = i;
        while j + 1 < numbers.len() && numbers[j + 1] == numbers[j] + 1 {
            j += 1;
        }
        out.push(if i == j {
            format!("e{}", numbers[i])
        } else {
            format!("e{}-e{}", numbers[i], numbers[j])
        });
        i = j + 1;
    }
    out.join(", ")
}

fn walk(
    nodes: &[Value],
    root: Option<i64>,
    depth: Option<u32>,
    refs: &mut Refs,
) -> Result<Rendered> {
    let by_id: HashMap<&str, &Value> = nodes
        .iter()
        .filter_map(|n| Some((n["nodeId"].as_str()?, n)))
        .collect();
    let start = match root {
        Some(backend) => nodes
            .iter()
            .find(|n| n["backendDOMNodeId"].as_i64() == Some(backend)),
        None => nodes
            .iter()
            .find(|n| n.get("parentId").is_none())
            .or(nodes.first()),
    };
    let start = start.ok_or_else(|| {
        ProtocolError::new(
            ErrorCode::NotFound,
            "that element is gone: take a new snapshot",
        )
    })?;
    // Forgotten before a walk, so no ref it prints fails at once.
    if refs.nodes.len() + nodes.len() > REFS_KEPT {
        refs.forget();
    }
    let mut walk = Walk {
        by_id,
        depth: depth.map_or(usize::MAX, |d| d as usize),
        refs,
        lines: Vec::new(),
        size: 0,
        cut: false,
    };
    walk.node(start, 0, "");
    Ok(Rendered {
        lines: walk.lines,
        cut: walk.cut,
    })
}

struct Walk<'a, 'r> {
    by_id: HashMap<&'a str, &'a Value>,
    depth: usize,
    refs: &'r mut Refs,
    lines: Vec<Line>,
    /// Bytes of the lines as text.
    size: usize,
    /// Whether a line did not fit in [`OUTPUT_LIMIT`].
    cut: bool,
}

fn value_str(v: &Value) -> Option<&str> {
    v["value"].as_str().filter(|s| !s.is_empty())
}

fn quoted(s: &str) -> String {
    let mut flat: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(NAME_LIMIT)
        .collect();
    if s.chars().count() > NAME_LIMIT {
        flat.push_str("...");
    }
    format!("\"{}\"", flat.replace('\\', "\\\\").replace('"', "\\\""))
}

/// `[checked]`, `[level=2]` and the like, from the node's properties.
fn states(node: &Value) -> String {
    let mut out = String::new();
    for property in node["properties"].as_array().into_iter().flatten() {
        let name = property["name"].as_str().unwrap_or_default();
        let value = &property["value"]["value"];
        match (name, value) {
            ("checked" | "pressed", Value::String(v)) if v == "mixed" => {
                let _ = write!(out, " [{name}=mixed]");
            }
            ("checked" | "pressed" | "disabled" | "expanded" | "selected", v)
                if v == &Value::Bool(true) || v == "true" =>
            {
                let _ = write!(out, " [{name}]");
            }
            ("level", Value::Number(n)) => {
                let _ = write!(out, " [level={n}]");
            }
            _ => {}
        }
    }
    if let Some(value) = node.get("value").and_then(value_str) {
        // Not even its length leaves the page.
        if ovra_services::masked_by_bullets(value) {
            let _ = write!(out, " [value={}]", quoted(ovra_services::FILLED_PASSWORD));
        } else {
            let _ = write!(out, " [value={}]", quoted(value));
        }
    }
    out
}

impl<'a> Walk<'a, '_> {
    fn node(&mut self, node: &'a Value, level: usize, parent_name: &str) {
        let role = node["role"]["value"].as_str().unwrap_or_default();
        let name = node.get("name").and_then(value_str).unwrap_or_default();
        let shown = !(node["ignored"].as_bool().unwrap_or(false)
            || matches!(role, "InlineTextBox" | "LineBreak")
            || (matches!(role, "generic" | "none" | "") && name.is_empty())
            || (role == "StaticText"
                && (name.is_empty()
                    || name == parent_name
                    || ovra_services::masked_by_bullets(name))));
        let mut below = level;
        if shown {
            if level >= self.depth || self.cut {
                return;
            }
            below = level + 1;
            let mut body = String::new();
            if role == "StaticText" {
                let _ = write!(body, "- text {}", quoted(name));
            } else {
                let _ = write!(body, "- {role}");
                if !name.is_empty() {
                    let _ = write!(body, " {}", quoted(name));
                }
                body.push_str(&states(node));
            }
            let backend = node["backendDOMNodeId"]
                .as_i64()
                .filter(|_| role != "StaticText");
            // The ref's own room: `e` and up to 20 digits.
            let size = 2 * level + body.len() + 1 + backend.map_or(0, |_| 28);
            if self.size + size > OUTPUT_LIMIT - CUT.len() {
                self.cut = true;
                return;
            }
            let r = backend.map(|backend| {
                let called = if name.is_empty() { role } else { name };
                let r = self.refs.of(backend, called);
                let _ = write!(body, " [ref={r}]");
                r
            });
            self.size += size;
            self.lines.push(Line { level, body, r });
        }
        let name = if shown { name } else { parent_name };
        for child in node["childIds"].as_array().into_iter().flatten() {
            if let Some(child) = child.as_str().and_then(|id| self.by_id.get(id).copied()) {
                self.node(child, below, name);
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    /// A small page as `Accessibility.getFullAXTree` answers it.
    pub(crate) fn tree() -> Value {
        let node = |id: &str, role: &str, name: &str, backend: i64, children: &[&str]| {
            json!({
                "nodeId": id, "ignored": false, "backendDOMNodeId": backend,
                "role": {"type": "role", "value": role},
                "name": {"type": "computedString", "value": name},
                "childIds": children,
            })
        };
        let mut heading = node("3", "heading", "Sign in", 13, &["4"]);
        heading["properties"] =
            json!([{"name": "level", "value": {"type": "integer", "value": 1}}]);
        let mut email = node("6", "textbox", "Email", 16, &[]);
        email["value"] = json!({"type": "string", "value": "a@b.c"});
        let mut save = node("7", "button", "Save \"now\"", 17, &["8"]);
        save["properties"] =
            json!([{"name": "disabled", "value": {"type": "boolean", "value": true}}]);
        let mut hidden = node("9", "generic", "", 19, &["10"]);
        hidden["ignored"] = json!(true);
        json!({"nodes": [
            node("1", "RootWebArea", "Demo", 11, &["2"]),
            node("2", "generic", "", 12, &["3", "5", "9"]),
            heading,
            node("4", "StaticText", "Sign in", 14, &[]),
            node("5", "form", "", 15, &["6", "7"]),
            email,
            save,
            node("8", "StaticText", "Save \"now\"", 18, &[]),
            hidden,
            node("10", "link", "Help", 20, &["11"]),
            node("11", "StaticText", "Need help?", 21, &[]),
        ]})
    }

    fn nodes() -> Vec<Value> {
        tree()["nodes"].as_array().cloned().unwrap_or_default()
    }

    #[test]
    fn renders_one_line_per_element_with_a_ref() {
        let mut refs = Refs::default();
        let text = render(&nodes(), None, None, &mut refs).expect("render");
        insta::assert_snapshot!(text);
        assert_eq!(refs.resolve("e6").ok(), Some(20));
        assert_eq!(refs.name("e6"), "Help");
        assert_eq!(refs.name("e99"), "");
    }

    #[test]
    fn a_huge_page_is_cut_with_a_note() {
        let mut nodes = vec![
            json!({"nodeId": "0", "role": {"value": "RootWebArea"}, "childIds": (1..1000).map(|n| n.to_string()).collect::<Vec<_>>()}),
        ];
        for n in 1..1000 {
            nodes.push(json!({"nodeId": n.to_string(), "backendDOMNodeId": n, "role": {"value": "link"}, "name": {"value": "x".repeat(150)}}));
        }
        let mut refs = Refs::default();
        let text = render(&nodes, None, None, &mut refs).expect("render");
        assert!(
            text.len() <= OUTPUT_LIMIT && text.ends_with(CUT),
            "{}",
            text.len()
        );
        let last = text
            .lines()
            .rev()
            .nth(1)
            .and_then(|l| l.split("[ref=").nth(1));
        let last = last.map(|r| r.trim_end_matches(']')).expect("a ref");
        assert!(refs.resolve(last).is_ok());
        let next = format!("e{}", last[1..].parse::<u64>().unwrap_or_default() + 1);
        assert!(refs.resolve(&next).is_err());
    }

    #[test]
    fn an_element_keeps_its_ref_and_a_gone_one_fails() {
        let mut refs = Refs::default();
        render(&nodes(), None, None, &mut refs).expect("first");
        let form = refs.resolve("e3").expect("form");
        let text = render(&nodes(), Some(form), Some(1), &mut refs).expect("subtree");
        assert_eq!(text, "- form [ref=e3]\n");
        let mut fewer = nodes();
        fewer.retain(|n| n["nodeId"] != "10" && n["nodeId"] != "11");
        let text = render(&fewer, None, None, &mut refs).expect("again");
        assert!(text.contains("[ref=e5]") && !text.contains("e6"), "{text}");
        // Its ref stays its own: the service finds the element gone.
        assert_eq!(refs.resolve("e6").ok(), Some(20));
        let stale = refs.resolve("e7").err().map(|e| e.message);
        assert_eq!(
            stale.as_deref(),
            Some("e7 is not a ref of this page: take a new snapshot")
        );
        assert!(render(&nodes(), Some(99), None, &mut refs).is_err());
    }

    #[test]
    fn a_new_document_gives_no_old_ref_to_its_elements() {
        let mut refs = Refs::default();
        render(&nodes(), None, None, &mut refs).expect("first");
        refs.forget();
        // The new process numbers its elements again from the same ids.
        let text = render(&nodes(), None, None, &mut refs).expect("next");
        assert!(
            text.starts_with("- RootWebArea \"Demo\" [ref=e7]"),
            "{text}"
        );
        assert!(refs.resolve("e1").is_err());
        assert_eq!(
            changes(&nodes(), &mut refs).as_deref(),
            Some("No change in the accessibility tree.\n")
        );
        let before = refs.document();
        refs.forget();
        assert_eq!(
            refs.document(),
            before + 1,
            "a tree read across it is stale"
        );
        assert_eq!(
            changes(&nodes(), &mut refs),
            None,
            "nothing to compare with"
        );
    }

    #[test]
    fn a_long_name_is_kept_cut() {
        let mut refs = Refs::default();
        let long = with(nodes(), "10", |n| {
            n["name"] = json!({"value": "x".repeat(10_000)})
        });
        render(&long, None, None, &mut refs).expect("render");
        assert_eq!(refs.name("e6").chars().count(), NAME_LIMIT);
    }

    fn with(mut nodes: Vec<Value>, id: &str, change: impl FnOnce(&mut Value)) -> Vec<Value> {
        if let Some(n) = nodes.iter_mut().find(|n| n["nodeId"] == id) {
            change(n);
        }
        nodes
    }

    #[test]
    fn changes_answer_only_what_changed_since_the_tree_was_read() {
        let mut refs = Refs::default();
        assert_eq!(changes(&nodes(), &mut refs), None, "nothing read yet");
        render(&nodes(), None, None, &mut refs).expect("read");
        assert_eq!(
            changes(&nodes(), &mut refs).as_deref(),
            Some("No change in the accessibility tree.\n")
        );
        // The button is enabled, a dialog opens in the form, help goes.
        let mut next = with(nodes(), "7", |n| n["properties"] = json!([]));
        next = with(next, "5", |n| n["childIds"] = json!(["6", "7", "30"]));
        next = with(next, "2", |n| n["childIds"] = json!(["3", "5", "9"]));
        next = with(next, "9", |n| n["childIds"] = json!([]));
        next.push(json!({"nodeId": "30", "backendDOMNodeId": 40, "role": {"value": "dialog"}, "name": {"value": "Sure?"}, "childIds": ["31", "32"]}));
        next.push(json!({"nodeId": "31", "backendDOMNodeId": 41, "role": {"value": "button"}, "name": {"value": "OK"}, "childIds": []}));
        next.push(json!({"nodeId": "32", "role": {"value": "StaticText"}, "name": {"value": "This cannot be undone"}}));
        let text = changes(&next, &mut refs).expect("changes");
        insta::assert_snapshot!(text, @r#"
        ~ - button "Save \"now\"" [ref=e5]
        + under e3:
          - dialog "Sure?" [ref=e7]
            - button "OK" [ref=e8]
            - text "This cannot be undone"
        - gone: e6
        "#);
        // The next action compares with what this one answered.
        assert_eq!(
            changes(&next, &mut refs).as_deref(),
            Some("No change in the accessibility tree.\n")
        );
    }

    #[test]
    fn a_big_change_sends_the_agent_to_read_the_tree() {
        let mut refs = Refs::default();
        render(&nodes(), None, None, &mut refs).expect("read");
        let mut next = nodes();
        let many: Vec<String> = (100..400).map(|n| n.to_string()).collect();
        next = with(next, "9", |n| n["childIds"] = json!(many));
        for n in 100..400 {
            next.push(json!({"nodeId": n.to_string(), "backendDOMNodeId": n, "role": {"value": "link"}, "name": {"value": "a link with a long enough name"}}));
        }
        let text = changes(&next, &mut refs).expect("too big");
        assert!(text.starts_with("The page changed a lot"), "{text}");
        assert_eq!(changes(&next, &mut refs), None, "until it reads the tree");
    }

    #[test]
    fn a_filled_password_reads_masked_not_its_length() {
        let mut refs = Refs::default();
        let pass = with(nodes(), "6", |n| {
            n["value"] = json!({"type": "string", "value": "\u{2022}\u{2022}\u{2022}"});
        });
        let mut pass = with(pass, "6", |n| n["childIds"] = json!(["60"]));
        pass.push(json!({"nodeId": "60", "role": {"value": "StaticText"}, "name": {"value": "\u{2022}\u{2022}\u{2022}"}}));
        let text = render(&pass, None, None, &mut refs).expect("render");
        assert!(!text.contains('\u{2022}'), "{text}");
        assert!(
            text.contains("- textbox \"Email\" [value=\"(password, filled)\"] [ref=e4]"),
            "{text}"
        );
    }
}
