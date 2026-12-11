//! `fs.*`: files inside a project. Paths are relative to the project root
//! (or, with `session`, to the folder where that agent works), use `/`
//! separators and may not leave the root.

use serde::{Deserialize, Serialize};

use super::agents::SessionId;
use super::projects::ProjectId;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum FsRequest {
    /// Direct children of a directory (`""` is the root), dirs first, then by
    /// name in natural order (`a2` before `a10`, case-insensitive). Tracked
    /// files deleted from disk are listed too, with `git: deleted`; so is a
    /// directory that only holds such files.
    #[serde(rename = "fs.list_dir")]
    ListDir {
        project: ProjectId,
        path: String,
        /// Reads the folder where this agent works instead (`docs/specs/agent-folder.md`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<SessionId>,
    },
    #[serde(rename = "fs.read_file")]
    ReadFile {
        project: ProjectId,
        path: String,
        /// Reads the folder where this agent works instead (`docs/specs/agent-folder.md`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<SessionId>,
    },
    /// Reads a file outside every project, read-only, by its absolute path
    /// or one starting `~/` (the home folder): a link in a conversation the
    /// person pressed. A folder answers `fs.dir` with no entries, for the
    /// window to show it in the file manager. `forbidden` for keys,
    /// passwords and logins and for Ovra's own data, judged where links
    /// lead; `bad_request` for a path with `.`, `..` or an empty part.
    #[serde(rename = "fs.read_outside")]
    ReadOutside { path: String },
    /// Up to [`MAX_PART`] bytes of a video from byte `offset` on, for
    /// playing it in the window: a project's file, or with no `project` an
    /// absolute path where `fs.read_outside` reads one. Only videos
    /// (`bad_request` for any other file); `offset` past the end reads none.
    #[serde(rename = "fs.read_part")]
    ReadPart {
        #[serde(default)]
        project: Option<ProjectId>,
        path: String,
        offset: u64,
    },
    /// Every file of the project that is not ignored (as project-relative
    /// paths, sorted by byte order), a page at a time. Directories and
    /// `.git` are left out; symlinks are included. Keep the list fresh with
    /// `fs.files_changed`; if `version` differs between pages, start over.
    #[serde(rename = "fs.list_files")]
    ListFiles {
        project: ProjectId,
        #[serde(default)]
        offset: u32,
        /// Defaults to and is capped at [`MAX_FILES_PAGE`].
        #[serde(default)]
        limit: Option<u32>,
        /// Reads the folder where this agent works instead (`docs/specs/agent-folder.md`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<SessionId>,
    },
    /// Writes a UTF-8 file. With `expected_mtime_ms`, fails with `conflict`
    /// if the file changed on disk since then or no longer exists.
    #[serde(rename = "fs.write_file")]
    WriteFile {
        project: ProjectId,
        path: String,
        text: String,
        expected_mtime_ms: Option<u64>,
    },
    /// Creates an empty file, or an empty directory with `dir`, and any
    /// missing parent directories. Fails with `conflict` if `path` exists.
    #[serde(rename = "fs.create")]
    Create {
        project: ProjectId,
        path: String,
        #[serde(default)]
        dir: bool,
    },
    /// Renames or moves a file or directory; a symlink is moved, not
    /// followed. Missing parents of `to` are created. Fails with `conflict`
    /// if `to` exists and with `bad_request` for moving a directory into
    /// itself. A nested `.git` inside a moved, copied or trashed directory
    /// goes with it.
    #[serde(rename = "fs.rename")]
    Rename {
        project: ProjectId,
        from: String,
        to: String,
    },
    /// Copies a file or a directory tree to `to`, which must not exist
    /// (`conflict`). Symlinks are copied as links, never followed.
    #[serde(rename = "fs.copy")]
    Copy {
        project: ProjectId,
        from: String,
        to: String,
    },
    /// Moves files and directories to the system trash, where the person can
    /// restore them. Nothing is deleted for good. Stops at the first path
    /// that fails; the ones before it are already in the trash. A path inside
    /// another one goes with it. Fails with `unavailable` for an item on a
    /// drive the system trash does not cover.
    #[serde(rename = "fs.trash")]
    Trash {
        project: ProjectId,
        paths: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum FsResponse {
    #[serde(rename = "fs.dir")]
    Dir(DirListing),
    #[serde(rename = "fs.file")]
    File(FileContent),
    #[serde(rename = "fs.written")]
    Written { mtime_ms: u64 },
    #[serde(rename = "fs.files")]
    Files(FileList),
    #[serde(rename = "fs.part")]
    Part(FilePart),
}

/// The most `fs.read_part` reads at once.
pub const MAX_PART: u64 = 4 * 1024 * 1024;

/// A part of a video or picture file (`fs.read_part`): its bytes from `offset`, and the whole file's size and type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilePart {
    pub size: u64,
    pub mime: String,
    pub base64: String,
}

/// A video's or picture's type by its extension, for the files `fs.read_part`
/// reads (a picture larger than `fs.read_file` reads, for its thumbnail);
/// none for any other file.
pub fn part_mime(path: &str) -> Option<&'static str> {
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("mp4" | "m4v") => Some("video/mp4"),
        Some("mov") => Some("video/quicktime"),
        Some("webm") => Some("video/webm"),
        Some("png") => Some("image/png"),
        Some("jpg" | "jpeg") => Some("image/jpeg"),
        Some("gif") => Some("image/gif"),
        Some("webp") => Some("image/webp"),
        _ => None,
    }
}

/// The largest page `fs.list_files` returns.
pub const MAX_FILES_PAGE: u32 = 50_000;

/// One page of `fs.list_files`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileList {
    pub paths: Vec<String>,
    /// Number of files in the whole project.
    pub total: u32,
    /// Changes at least whenever the set of files changes. `0` means the
    /// project is still being indexed after `projects.open`: the list is a
    /// fresh walk, and an `fs.files_changed` follows once indexing ends;
    /// list again then.
    pub version: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirListing {
    pub path: String,
    pub entries: Vec<DirEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirEntry {
    pub name: String,
    pub kind: EntryKind,
    /// Matched by `.gitignore` and friends. Ignored entries are still listed.
    pub ignored: bool,
    pub git: Option<GitStatus>,
    /// For `git: renamed`, the project-relative path it was renamed from.
    /// Left out otherwise, and when the old path is outside the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renamed_from: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    File,
    Dir,
    Symlink,
}

/// Git status of a file, or the "strongest" status inside a directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitStatus {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileContent {
    pub path: String,
    pub size: u64,
    pub mtime_ms: u64,
    pub body: FileBody,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileBody {
    Text {
        text: String,
    },
    /// Images and other binaries, base64-encoded. Large files are not sent.
    Binary {
        mime: String,
        base64: String,
    },
    TooLarge,
}

impl FileBody {
    /// A file's bytes as text when they are UTF-8 without a NUL, else as
    /// a binary with the type its extension names.
    pub fn of(path: &str, bytes: Vec<u8>) -> Self {
        match String::from_utf8(bytes) {
            Ok(text) if !text.contains('\0') => Self::Text { text },
            Ok(text) => Self::binary(path, text.as_bytes()),
            Err(e) => Self::binary(path, e.as_bytes()),
        }
    }

    fn binary(path: &str, bytes: &[u8]) -> Self {
        use base64::Engine as _;
        Self::Binary {
            mime: mime(path).to_owned(),
            base64: base64::engine::general_purpose::STANDARD.encode(bytes),
        }
    }
}

fn mime(path: &str) -> &'static str {
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        Some("bmp") => "image/bmp",
        Some("ico") => "image/x-icon",
        Some("pdf") => "application/pdf",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum FsEvent {
    /// Files or directories changed on disk (by people, agents or git).
    #[serde(rename = "fs.changed")]
    Changed {
        project: ProjectId,
        paths: Vec<String>,
    },
    /// Git status changed for some paths; clients re-fetch the affected dirs.
    #[serde(rename = "fs.git_changed")]
    GitChanged { project: ProjectId },
    /// Files were added to or removed from the `fs.list_files` set.
    /// `version` is the set's new version.
    #[serde(rename = "fs.files_changed")]
    FilesChanged {
        project: ProjectId,
        added: Vec<String>,
        removed: Vec<String>,
        version: u64,
    },
    /// The OS limit on file watches (inotify's `max_user_watches` on Linux)
    /// was reached: `unwatched` directories get no change notifications and
    /// are rescanned every few seconds instead, so changes there arrive
    /// late. Sent when the count changes; `0` means everything is watched
    /// again.
    #[serde(rename = "fs.watch_limited")]
    WatchLimited { project: ProjectId, unwatched: u32 },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_utf8_without_nul_and_the_rest_is_binary_by_extension() {
        assert_eq!(
            FileBody::of("a.csv", b"x,y\n".to_vec()),
            FileBody::Text {
                text: "x,y\n".into()
            }
        );
        let binary = |path: &str, bytes: &[u8]| match FileBody::of(path, bytes.to_vec()) {
            FileBody::Binary { mime, base64 } => (mime, base64),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            binary("a/b.PNG", b"\0foo"),
            ("image/png".into(), "AGZvbw==".into())
        );
        assert_eq!(binary("photo.jpeg", &[0xff, 0xfe, 0xfd]).0, "image/jpeg");
        assert_eq!(part_mime("out/A.MOV"), Some("video/quicktime"));
        assert_eq!(part_mime("shots/IMG_4695.PNG"), Some("image/png"));
        assert_eq!(part_mime("notes.txt"), None);
        assert_eq!(
            binary("noext", &[0xff]),
            ("application/octet-stream".into(), "/w==".into())
        );
    }
}
