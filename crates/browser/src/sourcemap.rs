//! Source maps (version 3): where a place in a script that ran was in the
//! original source, so a stack names `src/cart.ts:42` instead of a bundle.
//! Index maps (`sections`) are not read.

use base64::Engine as _;
use ovra_services::path::RelPath;
use ovra_services::protocol::browser::SourcePlace;

/// The largest source map read.
#[cfg(not(test))]
pub(crate) const MAP_LIMIT: usize = 16 * 1024 * 1024;
/// Small in tests: a fake browser's endless map reaches it without
/// pushing 20 MiB of JSON through the fake pipe.
#[cfg(test)]
pub(crate) const MAP_LIMIT: usize = 64 * 1024;
/// What one map may hold once read: a page's map is its own input, so its
/// size in memory is bounded too, not only its bytes.
const LINES_KEPT: usize = 1_000_000;
const SEGMENTS_KEPT: usize = 4_000_000;
const SOURCES_KEPT: usize = 10_000;
/// A source path longer than this is not kept: no project file has one.
const PATH_LIMIT: usize = 500;

/// One mapped place: from a column of the generated line to a source,
/// line and column, all from 0.
#[derive(Debug, Clone, Copy)]
struct Segment {
    column: u32,
    source: u32,
    line: u32,
    source_column: u32,
}

#[derive(Debug)]
pub(crate) struct SourceMap {
    /// Each source, as a path where it looks like a project file.
    sources: Vec<String>,
    /// Per generated line, its segments by column.
    lines: Vec<Vec<Segment>>,
}

/// Base64 digits by byte, 255 for a byte that is none.
const DIGITS: [u8; 256] = {
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut table = [255u8; 256];
    let mut i = 0;
    while i < alphabet.len() {
        table[alphabet[i] as usize] = i as u8;
        i += 1;
    }
    table
};

fn digit(c: u8) -> Option<i64> {
    let d = DIGITS[usize::from(c)];
    (d != 255).then_some(i64::from(d))
}

/// The base64 VLQ numbers of one segment.
fn numbers(segment: &str) -> Option<Vec<i64>> {
    let mut out = Vec::new();
    let (mut value, mut shift) = (0i64, 0u32);
    for c in segment.bytes() {
        let d = digit(c)?;
        value += (d & 31).checked_shl(shift)?;
        if d & 32 == 0 {
            let n = value >> 1;
            out.push(if value & 1 == 1 { -n } else { n });
            (value, shift) = (0, 0);
        } else {
            shift += 5;
            // Every place fits in 32 bits.
            if shift > 30 {
                return None;
            }
        }
    }
    (shift == 0).then_some(out)
}

impl SourceMap {
    /// The map in `json`, which was read from `map_url`.
    pub(crate) fn parse(json: &[u8], map_url: &str) -> Option<Self> {
        let raw: serde_json::Value = serde_json::from_slice(json).ok()?;
        if raw["version"] != 3 {
            return None;
        }
        let root = raw["sourceRoot"].as_str().unwrap_or_default();
        let sources = raw["sources"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if sources.len() > SOURCES_KEPT {
            return None;
        }
        let sources = sources
            .iter()
            .map(|s| {
                let s = s.as_str().unwrap_or_default();
                let joined = if root.is_empty() || s.contains("://") || s.starts_with('/') {
                    s.to_owned()
                } else if root.len() + s.len() < PATH_LIMIT {
                    format!("{}/{s}", root.trim_end_matches('/'))
                } else {
                    return String::new();
                };
                if joined.len() > PATH_LIMIT {
                    return String::new();
                }
                project_path(&joined, map_url)
            })
            .collect();
        let mut lines = Vec::new();
        let mut kept = 0;
        // Source, line and column carry over from segment to segment.
        let (mut source, mut line, mut source_column) = (0i64, 0i64, 0i64);
        let mappings = raw["mappings"].as_str().unwrap_or_default();
        if mappings.bytes().filter(|&b| b == b';').count() >= LINES_KEPT {
            return None;
        }
        for text in mappings.split(';') {
            let mut column = 0i64;
            let mut segments = Vec::new();
            for segment in text.split(',').filter(|s| !s.is_empty()) {
                let n = numbers(segment)?;
                column = column.checked_add(*n.first()?)?;
                if n.len() < 4 {
                    continue;
                }
                source = source.checked_add(n[1])?;
                line = line.checked_add(n[2])?;
                source_column = source_column.checked_add(n[3])?;
                kept += 1;
                if kept > SEGMENTS_KEPT {
                    return None;
                }
                let whole = |v: i64| u32::try_from(v).ok();
                if let (Some(column), Some(source), Some(line), Some(source_column)) = (
                    whole(column),
                    whole(source),
                    whole(line),
                    whole(source_column),
                ) {
                    segments.push(Segment {
                        column,
                        source,
                        line,
                        source_column,
                    });
                }
            }
            segments.sort_by_key(|s| s.column);
            lines.push(segments);
        }
        Some(Self { sources, lines })
    }

    /// About how many bytes the map takes.
    pub(crate) fn cost(&self) -> usize {
        let segments: usize = self.lines.iter().map(Vec::len).sum();
        self.lines.len() * size_of::<Vec<Segment>>()
            + segments * size_of::<Segment>()
            + self.sources.iter().map(|s| s.len() + 24).sum::<usize>()
    }

    /// Where `line` and `column` (from 0) of the generated script came
    /// from, lines and columns from 1.
    pub(crate) fn find(&self, line: u32, column: u32) -> Option<SourcePlace> {
        let segments = self.lines.get(usize::try_from(line).ok()?)?;
        let at = segments.partition_point(|s| s.column <= column);
        let segment = segments.get(at.checked_sub(1)?)?;
        let path = self.sources.get(usize::try_from(segment.source).ok()?)?;
        Some(SourcePlace {
            path: path.clone(),
            line: segment.line.saturating_add(1),
            column: segment.source_column.saturating_add(1),
        })
        .filter(|place| !place.path.is_empty())
    }
}

/// `reference` resolved against `base`, as browsers do for the plain cases
/// a source map has: a full URL, an absolute path or a relative one.
pub(crate) fn resolve(base: &str, reference: &str) -> String {
    if reference.contains("://") || reference.starts_with("data:") {
        return reference.to_owned();
    }
    let start = base.find("://").map_or(0, |i| i + 3);
    let path_at = base[start..].find('/').map_or(base.len(), |i| start + i);
    let origin = &base[..path_at];
    let path = base[path_at..].split(['?', '#']).next().unwrap_or_default();
    let joined = if reference.starts_with('/') {
        reference.to_owned()
    } else {
        let dir = path.rsplit_once('/').map_or("", |(dir, _)| dir);
        format!("{dir}/{reference}")
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    format!("{origin}/{}", parts.join("/"))
}

/// A source as a path: bundlers' `webpack://name/./src/a.ts` and a dev
/// server's `http://localhost:5173/src/a.ts` become `src/a.ts`; anything
/// else, or a path the project would refuse, stays as the map names it.
fn project_path(source: &str, map_url: &str) -> String {
    let path = relative(source, map_url);
    match path.as_deref().map(RelPath::parse) {
        Some(Ok(rel)) if !rel.as_str().is_empty() => rel.as_str().to_owned(),
        _ => source.to_owned(),
    }
}

fn relative(source: &str, map_url: &str) -> Option<String> {
    if let Some(rest) = source.strip_prefix("webpack://") {
        let rest = rest.split_once('/').map_or(rest, |(_, path)| path);
        return Some(
            rest.trim_start_matches("./")
                .trim_start_matches('/')
                .to_owned(),
        );
    }
    let resolved = resolve(map_url, source);
    let same = |u: &str| {
        let start = u.find("://").map_or(0, |i| i + 3);
        let end = u[start..].find('/').map_or(u.len(), |i| start + i);
        u[..end].to_owned()
    };
    if (resolved.starts_with("http://") || resolved.starts_with("https://"))
        && same(&resolved) == same(map_url)
    {
        let path = &resolved[same(&resolved).len()..];
        let path = path.split(['?', '#']).next().unwrap_or_default();
        return Some(path.trim_start_matches('/').to_owned());
    }
    None
}

/// The bytes of a `data:` URL; `None` for any other.
pub(crate) fn data_url(url: &str) -> Option<Vec<u8>> {
    let (head, body) = url.strip_prefix("data:")?.split_once(',')?;
    if head.ends_with(";base64") {
        return base64::engine::general_purpose::STANDARD.decode(body).ok();
    }
    let mut out = Vec::new();
    let bytes = body.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| char::from(b).to_digit(16);
        match (bytes[i], bytes.get(i + 1), bytes.get(i + 2)) {
            (b'%', Some(&a), Some(&b)) if hex(a).is_some() && hex(b).is_some() => {
                let value = hex(a).unwrap_or_default() * 16 + hex(b).unwrap_or_default();
                out.push(u8::try_from(value).unwrap_or_default());
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `a.js` line 1 `foo()` (col 0) and `bar()` (col 6) from
    /// `src/a.ts` lines 3 and 5; line 2 from line 10 col 2.
    const MAP: &str = r#"{"version":3,"sources":["../src/a.ts","webpack://app/./src/b.ts"],"sourceRoot":"","mappings":"AAEA,MAEA;AAKE"}"#;

    #[test]
    fn places_map_back_to_project_files() {
        let map = SourceMap::parse(MAP.as_bytes(), "http://localhost:5173/assets/a.js.map")
            .expect("a map");
        let at = |l, c| {
            map.find(l, c)
                .map(|p| format!("{}:{}:{}", p.path, p.line, p.column))
        };
        assert_eq!(at(0, 0).as_deref(), Some("src/a.ts:3:1"));
        assert_eq!(at(0, 9).as_deref(), Some("src/a.ts:5:1"));
        assert_eq!(at(1, 4).as_deref(), Some("src/a.ts:10:3"));
        assert_eq!(at(7, 0), None);
        assert_eq!(map.sources[1], "src/b.ts");
    }

    #[test]
    fn urls_resolve_and_data_urls_decode() {
        assert_eq!(
            resolve("http://h:1/assets/x.js?v=2", "x.js.map"),
            "http://h:1/assets/x.js.map"
        );
        assert_eq!(
            resolve("http://h:1/a/b/x.js", "../../m.map"),
            "http://h:1/m.map"
        );
        assert_eq!(resolve("http://h:1/a/x.js", "/m.map"), "http://h:1/m.map");
        assert_eq!(
            data_url("data:application/json;base64,e30=").as_deref(),
            Some(&b"{}"[..])
        );
        assert_eq!(
            data_url("data:application/json,%7B%7D").as_deref(),
            Some(&b"{}"[..])
        );
        assert!(SourceMap::parse(br#"{"version":2}"#, "http://h/").is_none());
        assert!(SourceMap::parse(br#"{"version":3,"mappings":"!!"}"#, "http://h/").is_none());
    }

    #[test]
    fn a_hostile_map_is_refused_or_kept_small() {
        let parse = |json: String| SourceMap::parse(json.as_bytes(), "http://h/a.js.map");
        // Numbers past 35 bits.
        let huge = r#"{"version":3,"sources":["a.ts"],"mappings":"////////////f,////////////f"}"#;
        assert!(parse(huge.into()).is_none());
        // A line past 32 bits is no place.
        let far = r#"{"version":3,"sources":["a.ts"],"mappings":"AA//////fA"}"#;
        assert!(parse(far.into()).is_some_and(|m| m.find(0, 0).is_none()));
        // Too many lines or sources.
        let lines = ";".repeat(LINES_KEPT + 1);
        assert!(parse(format!(r#"{{"version":3,"mappings":"{lines}"}}"#)).is_none());
        let sources = vec![r#""""#; SOURCES_KEPT + 1].join(",");
        assert!(
            parse(format!(
                r#"{{"version":3,"sources":[{sources}],"mappings":""}}"#
            ))
            .is_none()
        );
        // A long source name is not kept, nor shown.
        let long = "a".repeat(PATH_LIMIT + 1);
        let map = parse(format!(
            r#"{{"version":3,"sources":["{long}"],"mappings":"AAAA"}}"#
        ))
        .expect("a map");
        assert_eq!(map.find(0, 0), None);
        assert!(map.cost() < 1024);
        // Nor one a long root makes long.
        let sources = vec![r#""a""#; 100].join(",");
        let map = parse(format!(
            r#"{{"version":3,"sourceRoot":"{long}","sources":[{sources}],"mappings":"AAAA"}}"#
        ))
        .expect("a map");
        assert_eq!(map.find(0, 0), None);
        assert!(map.cost() < 100 * 64);
    }

    #[test]
    fn only_paths_the_project_takes_become_project_paths() {
        let path = |s| project_path(s, "http://h/assets/a.js.map");
        assert_eq!(path("webpack://app/./src/a.ts"), "src/a.ts");
        assert_eq!(path("webpack://app/../x.ts"), "webpack://app/../x.ts");
        assert_eq!(path("/src/a.ts"), "src/a.ts");
        assert_eq!(path("file:///etc/x"), "file:///etc/x");
        assert_eq!(path("http://other/x.ts"), "http://other/x.ts");
        assert_eq!(path(r"webpack://app/C:\x.ts"), r"webpack://app/C:\x.ts");
    }
}
