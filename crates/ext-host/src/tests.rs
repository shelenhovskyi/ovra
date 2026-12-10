use std::fs;
use std::path::{Path, PathBuf};

use ovra_services::ext::{Accepted, AcceptedExt};
use ovra_services::path::RelPath;
use ovra_services::protocol::ErrorCode;
#[cfg(unix)]
use ovra_services::protocol::fs::EntryKind;
use ovra_services::{ExtFolder, Extensions};

use super::ExtHost;
use crate::tree::{MAX_BYTES, MAX_FILES};

const ID: &str = "acme.csv-table";

fn manifest(version: &str) -> String {
    format!(
        r#"{{"id": "{ID}", "name": "CSV table", "version": "{version}",
        "viewers": [{{"title": "Table", "files": ["*.csv"], "entry": "view/index.html"}}]}}"#
    )
}

struct Test {
    _temp: tempfile::TempDir,
    data: PathBuf,
    host: ExtHost,
}

impl Test {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let data = temp.path().join("data");
        let host = ExtHost::open(&data).unwrap_or_else(|e| panic!("{e}"));
        Self {
            _temp: temp,
            data,
            host,
        }
    }

    /// A folder the person could pick, holding `files`.
    fn folder(&self, name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = self
            .data
            .parent()
            .map_or_else(PathBuf::new, |p| p.join(name));
        for (rel, text) in files {
            let path = dir.join(rel);
            if let Some(parent) = path.parent() {
                ok(fs::create_dir_all(parent));
            }
            ok(fs::write(path, text));
        }
        dir
    }

    fn csv(&self, name: &str, version: &str) -> PathBuf {
        self.folder(
            name,
            &[
                ("ovra-extension.json", &manifest(version)),
                ("view/index.html", "<p>table</p>"),
            ],
        )
    }

    fn ext(&self, rest: &str) -> PathBuf {
        self.data.join("extensions").join(rest)
    }

    fn add(&self, folder: &Path) -> ExtFolder {
        let seen = ok(self.host.inspect(folder));
        ok(self.host.add(folder, &seen.hash))
    }

    fn versions(&self) -> Vec<(String, Result<String, String>)> {
        self.host
            .list()
            .into_iter()
            .map(|l| (l.id, l.read.map(|f| f.manifest.version)))
            .collect()
    }
}

fn ok<T, E: std::fmt::Display>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|e| panic!("{e}"))
}

fn names(dir: &Path) -> usize {
    fs::read_dir(dir).map_or(0, Iterator::count)
}

fn refusal(t: &Test, folder: &Path) -> String {
    match t.host.inspect(folder) {
        Err(e) => {
            assert_eq!(e.code, ErrorCode::BadRequest, "{}", e.message);
            e.message
        }
        Ok(f) => panic!("read {f:?}"),
    }
}

#[test]
fn add_copies_what_was_hashed_and_replace_moves_the_old_copy_aside() {
    let t = Test::new();
    let v1 = t.csv("v1", "1.2.0");
    let added = t.add(&v1);
    assert_eq!(
        (added.files, added.bytes),
        (2, 12 + manifest("1.2.0").len() as u64)
    );
    assert_eq!(
        ok(fs::read_to_string(t.ext("acme.csv-table/view/index.html"))),
        "<p>table</p>"
    );
    assert_eq!(t.versions(), [(ID.to_owned(), Ok("1.2.0".to_owned()))]);
    let listed = t.host.list().remove(0);
    assert_eq!(listed.read.map(|f| f.hash).ok(), Some(added.hash));

    t.add(&t.csv("v2", "1.3.0"));
    assert_eq!(t.versions(), [(ID.to_owned(), Ok("1.3.0".to_owned()))]);
    assert_eq!(names(&t.ext(".removed")), 1);
    assert_eq!(names(&t.ext(".staging")), 0);
}

#[test]
fn a_folder_that_changed_since_it_was_seen_is_not_added() {
    let t = Test::new();
    let v1 = t.csv("v1", "1.2.0");
    let seen = ok(t.host.inspect(&v1));
    ok(fs::write(v1.join("view/index.html"), "<p>other</p>"));
    let refused = t.host.add(&v1, &seen.hash).map(|_| ());
    assert_eq!(refused.map_err(|e| e.code), Err(ErrorCode::Conflict));
    assert_eq!(t.versions(), []);
    assert_eq!(names(&t.ext(".staging")), 0);
}

#[test]
fn remove_moves_it_aside_and_undo_puts_it_back() {
    let t = Test::new();
    t.add(&t.csv("v1", "1.2.0"));
    ok(t.host.remove(ID));
    assert_eq!(t.versions(), []);
    assert!(t.ext(".removed/acme.csv-table/view/index.html").is_file());
    ok(t.host.undo_remove(ID));
    assert_eq!(t.versions(), [(ID.to_owned(), Ok("1.2.0".to_owned()))]);
    let again = t.host.undo_remove(ID).map_err(|e| e.code);
    assert_eq!(again, Err(ErrorCode::NotFound));
    assert_eq!(
        t.host.remove("../data").map_err(|e| e.code),
        Err(ErrorCode::BadRequest)
    );
}

#[test]
fn staged_and_removed_copies_are_gone_at_the_next_start() {
    let t = Test::new();
    t.add(&t.csv("v1", "1.2.0"));
    ok(t.host.remove(ID));
    ok(fs::create_dir_all(t.ext(".staging/9-9/view")));
    // Its data goes with it; another's, and that of one added again, stay.
    let data = |id: &str| t.data.join("ext-data").join(id);
    for id in [ID, "acme.kept", "acme.back"] {
        ok(fs::create_dir_all(data(id).join("tmp")));
    }
    ok(fs::create_dir_all(t.ext(".removed/acme.back")));
    ok(fs::create_dir_all(t.ext("acme.back")));
    let again = ok(ExtHost::open(&t.data));
    assert!(!data(ID).exists());
    assert!(data("acme.kept").is_dir() && data("acme.back").is_dir());
    assert!(!t.ext(".removed").exists());
    assert!(!t.ext(".staging").exists());
    assert_eq!(
        again.undo_remove(ID).map_err(|e| e.code),
        Err(ErrorCode::NotFound)
    );
}

#[test]
fn accepted_choices_are_kept_beside_the_extensions() {
    let t = Test::new();
    assert_eq!(ok(t.host.accepted()), Accepted::default());
    let accepted = accepted_one(t.add(&t.csv("v1", "1.2.0")));
    ok(t.host.set_accepted(&accepted));
    assert_eq!(ok(ExtHost::open(&t.data)).accepted().ok(), Some(accepted));
    // Only the file itself: no temporary one left, and it is not listed.
    assert_eq!(names(&t.ext("")), 2);
    assert_eq!(t.versions().len(), 1);
}

#[test]
fn a_copy_that_does_not_match_its_folder_name_is_unreadable() {
    let t = Test::new();
    t.add(&t.csv("v1", "1.2.0"));
    ok(fs::rename(t.ext(ID), t.ext("acme.other")));
    assert_eq!(
        t.versions(),
        [(
            "acme.other".to_owned(),
            Err(format!("its folder holds {ID}"))
        )]
    );
}

#[test]
fn a_git_folder_is_left_out() {
    let t = Test::new();
    let plain = ok(t.host.inspect(&t.csv("v1", "1.2.0")));
    let repo = t.csv("v2", "1.2.0");
    ok(fs::create_dir_all(repo.join(".git/objects")));
    ok(fs::write(repo.join(".git/HEAD"), "ref"));
    assert_eq!(ok(t.host.inspect(&repo)).hash, plain.hash);
}

#[test]
fn names_a_manifest_could_not_use_are_refused() {
    let t = Test::new();
    let folder = t.csv("v1", "1.2.0");
    ok(fs::write(folder.join("view/a b.txt"), ""));
    assert!(refusal(&t, &folder).starts_with("view/a b.txt:"));
    let empty = t.folder("none", &[("readme.md", "")]);
    assert_eq!(refusal(&t, &empty), "the folder has no ovra-extension.json");
}

#[test]
fn over_the_limits_is_refused() {
    let t = Test::new();
    let big = t.csv("big", "1.2.0");
    let file = ok(fs::File::create(big.join("view/data.bin")));
    ok(file.set_len(MAX_BYTES));
    assert_eq!(refusal(&t, &big), "larger than 50 MiB");

    let many = t.csv("many", "1.2.0");
    for i in 0..MAX_FILES {
        ok(fs::write(many.join(format!("view/{i}")), ""));
    }
    assert_eq!(refusal(&t, &many), "more than 2,000 files");
}

#[cfg(unix)]
#[test]
fn links_and_special_files_are_refused_anywhere_in_the_tree() {
    use std::os::unix::fs::symlink;
    let t = Test::new();
    let secret = t.folder("secret", &[("key", "x")]);

    let top = t.csv("top", "1.2.0");
    ok(symlink(secret.join("key"), top.join("key")));
    assert_eq!(refusal(&t, &top), "key is a link");

    let nested = t.csv("nested", "1.2.0");
    ok(fs::create_dir_all(nested.join("view/deep")));
    ok(symlink(&secret, nested.join("view/deep/more")));
    assert_eq!(refusal(&t, &nested), "view/deep/more is a link");

    let whole = t.data.parent().map(|p| p.join("whole")).unwrap_or_default();
    ok(symlink(t.csv("real", "1.2.0"), &whole));
    assert!(refusal(&t, &whole).contains("is a link"));

    let manifest = t.folder("manifest", &[("view/index.html", "")]);
    ok(symlink(
        top.join("ovra-extension.json"),
        manifest.join("ovra-extension.json"),
    ));
    assert_eq!(refusal(&t, &manifest), "ovra-extension.json is not a file");

    let socket = t.csv("socket", "1.2.0");
    let _listener = ok(std::os::unix::net::UnixListener::bind(socket.join("s")));
    assert_eq!(refusal(&t, &socket), "s is not a file or folder");
}

#[cfg(unix)]
#[test]
fn a_draft_is_read_only_inside_its_root_with_no_link_on_the_way() {
    use std::os::unix::fs::symlink;
    let t = Test::new();
    let root = t.folder("copy", &[("README.md", "")]);
    let elsewhere = t.csv("elsewhere", "1.0.0");
    let draft = t.folder(
        "copy/.ovra/extensions/acme",
        &[("ovra-extension.json", &manifest("1"))],
    );
    assert!(t.host.inspect_draft(&root, &draft).is_ok());
    // Its own root, one outside it, one through `..`: refused.
    let refused = |folder: &Path| {
        t.host
            .inspect_draft(&root, folder)
            .map(|_| ())
            .map_err(|e| e.message)
    };
    assert!(refused(&root).is_err());
    assert!(refused(&elsewhere).is_err());
    assert!(refused(&root.join("..").join("elsewhere")).is_err());
    // A link in the copy to a folder elsewhere, as the folder or on the way.
    ok(symlink(&elsewhere, root.join("x")));
    assert!(refused(&root.join("x")).is_err());
    ok(symlink(t.data.parent().unwrap_or(&t.data), root.join("up")));
    assert!(refused(&root.join("up").join("elsewhere")).is_err());
}

#[cfg(unix)]
#[test]
fn a_plain_read_follows_no_link_on_the_way_or_at_the_end() {
    use std::os::unix::fs::symlink;
    let t = Test::new();
    let root = t.folder(
        "task",
        &[
            ("notes.txt", "fine"),
            ("docs/a.txt", "a"),
            (".env", "KEY=1"),
        ],
    );
    let draft = t.folder("task/.ovra/extensions/acme", &[("t.py", "1")]);
    let read = |folder: &Path, path: &str| {
        let rel = RelPath::parse(path).unwrap_or_else(|e| panic!("{e}"));
        t.host
            .read_plain(&root, folder, &rel)
            .map_err(|e| e.message)
    };
    assert_eq!(read(&root, "notes.txt"), Ok(b"fine".to_vec()));
    assert_eq!(read(&root, "docs/a.txt"), Ok(b"a".to_vec()));
    assert_eq!(read(&draft, "t.py"), Ok(b"1".to_vec()));
    ok(symlink(root.join(".env"), root.join("link.txt")));
    assert!(read(&root, "link.txt").is_err());
    ok(symlink(root.join("docs"), root.join("via")));
    assert!(read(&root, "via/a.txt").is_err());
    ok(symlink(root.join(".env"), draft.join("k.py")));
    assert!(read(&draft, "k.py").is_err());
    // A folder that is not inside the root, or is reached through a link.
    ok(symlink(&draft, root.join("d")));
    assert!(read(&root.join("d"), "t.py").is_err());
    // A folder on the way to the draft swapped for a link: never followed.
    let other = t.folder("other", &[("extensions/acme/t.py", "2")]);
    let moved = root.join(".ovra-was");
    ok(fs::rename(root.join(".ovra"), &moved));
    ok(symlink(&other, root.join(".ovra")));
    assert!(read(&root.join(".ovra/extensions/acme"), "t.py").is_err());
    // A listing names a link as one and lists through none.
    let list = |path: &str| {
        let rel = RelPath::parse(path).unwrap_or_else(|e| panic!("{e}"));
        t.host.list_plain(&root, &rel).map_err(|e| e.message)
    };
    let listed = list("").unwrap_or_default();
    assert!(
        listed.contains(&("via".to_owned(), EntryKind::Symlink)),
        "{listed:?}"
    );
    assert!(
        listed.contains(&("docs".to_owned(), EntryKind::Dir)),
        "{listed:?}"
    );
    assert!(list("via").is_err());
}

fn accepted_one(added: ExtFolder) -> Accepted {
    let mut accepted = Accepted::default();
    accepted.extensions.insert(
        added.manifest.id.clone(),
        AcceptedExt {
            hash: added.hash,
            manifest: added.manifest,
            on: true,
            off_in: Default::default(),
            unsandboxed: false,
            failures: 0,
            values: Default::default(),
            draft: None,
        },
    );
    accepted
}

#[test]
fn no_extension_can_replace_or_remove_the_accepted_choices() {
    let t = Test::new();
    let accepted = accepted_one(t.add(&t.csv("v1", "1.2.0")));
    ok(t.host.set_accepted(&accepted));
    let manifest = manifest("1.0.0").replace(ID, "accepted.json");
    let named = t.folder("named", &[("ovra-extension.json", &manifest)]);
    t.add(&named);
    for id in ["accepted.json", ".accepted.json"] {
        let _ = t.host.remove(id);
        let _ = t.host.undo_remove(id);
    }
    assert_eq!(ok(t.host.accepted()), accepted);
    assert_eq!(
        t.versions(),
        [
            ("accepted.json".to_owned(), Ok("1.0.0".to_owned())),
            (ID.to_owned(), Ok("1.2.0".to_owned())),
        ]
    );
    let refused = t.host.remove(".accepted.json").map_err(|e| e.code);
    assert_eq!(refused, Err(ErrorCode::BadRequest));
}

#[test]
fn a_plain_file_in_the_extensions_folder_is_neither_moved_nor_replaced() {
    let t = Test::new();
    ok(fs::write(t.ext(ID), "mine"));
    let refused = t.host.remove(ID).map_err(|e| e.code);
    assert_eq!(refused, Err(ErrorCode::Conflict));
    let v1 = t.csv("v1", "1.2.0");
    let seen = ok(t.host.inspect(&v1));
    let refused = t.host.add(&v1, &seen.hash).map(|_| ()).map_err(|e| e.code);
    assert_eq!(refused, Err(ErrorCode::Conflict));
    assert_eq!(ok(fs::read_to_string(t.ext(ID))), "mine");

    ok(fs::create_dir_all(t.ext(".removed")));
    ok(fs::write(t.ext(".removed/acme.other"), "x"));
    let refused = t.host.undo_remove("acme.other").map_err(|e| e.code);
    assert_eq!(refused, Err(ErrorCode::Conflict));
    assert!(!t.ext("acme.other").exists());
}

#[test]
fn unreadable_choices_read_as_none_accepted() {
    let t = Test::new();
    ok(fs::write(t.ext(".accepted.json"), "{not json"));
    assert_eq!(ok(t.host.accepted()), Accepted::default());
}

#[test]
fn names_that_differ_only_in_case_are_refused() {
    let t = Test::new();
    let folder = t.csv("v1", "1.2.0");
    ok(fs::write(folder.join("view/Index.html"), ""));
    // A file system that folds case (macOS, Windows) holds one name: nothing to refuse.
    if names(&folder.join("view")) < 2 {
        assert!(t.host.inspect(&folder).is_ok());
        return;
    }
    let refused = refusal(&t, &folder);
    assert!(
        refused.ends_with("two names that differ only in case"),
        "{refused}"
    );
}

#[cfg(unix)]
#[test]
fn a_hard_linked_file_is_refused() {
    let t = Test::new();
    let secret = t.folder("secret", &[("key", "x")]);
    let folder = t.csv("v1", "1.2.0");
    ok(fs::hard_link(secret.join("key"), folder.join("view/key")));
    assert_eq!(refusal(&t, &folder), "view/key is a hard link");
}

/// A screen's files are read when served, so a link put in after Add is
/// refused then too.
#[cfg(unix)]
#[test]
fn a_screens_file_is_served_only_as_a_plain_file_of_its_folder() {
    use std::os::unix::fs::symlink;
    let t = Test::new();
    t.add(&t.csv("csv", "1.0.0"));
    let rel = |p: &str| ovra_services::path::RelPath::parse(p).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(
        ok(t.host.read_file(ID, &rel("view/index.html"))),
        b"<p>table</p>"
    );
    let secret = t.data.join("secret");
    ok(fs::write(&secret, "key"));
    ok(symlink(&secret, t.ext(&format!("{ID}/view/key"))));
    ok(symlink(t.data.as_path(), t.ext(&format!("{ID}/up"))));
    for refused in ["view/key", "up/secret", "view/none.js", "view", ""] {
        assert!(t.host.read_file(ID, &rel(refused)).is_err(), "{refused}");
    }
    assert!(t.host.read_file("../x", &rel("secret")).is_err());
    ok(fs::rename(t.ext(ID), t.data.join("moved")));
    ok(symlink(t.data.join("moved"), t.ext(ID)));
    assert!(t.host.read_file(ID, &rel("view/index.html")).is_err());
}

/// The example in `examples/extensions` is one the person can add.
#[test]
fn the_csv_table_example_can_be_added() {
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/extensions/csv-table");
    let t = Test::new();
    let read = ok(t.host.inspect(&example));
    assert_eq!(
        ovra_core::ext::sentences(&read.manifest),
        [
            "Shows .csv and .tsv files you open as \"Table\". It sees only that file. It can change that file."
        ]
    );
}

/// The background example is one the person can add, and says what it does.
#[test]
fn the_save_log_example_can_be_added() {
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/extensions/save-log");
    let t = Test::new();
    let read = ok(t.host.inspect(&example));
    assert_eq!(
        ovra_core::ext::sentences(&read.manifest),
        [
            "Runs `node log.js` when you save a file or when a task ends.",
            "In the sandbox it reaches no site.",
        ]
    );
}

#[cfg(windows)]
#[test]
fn on_windows_a_link_in_a_folder_on_the_way_is_never_followed() {
    use std::os::windows::fs::symlink_dir;
    let t = Test::new();
    let root = t.folder("task", &[("docs/a.txt", "a")]);
    let other = t.folder("other", &[("b.txt", "secret")]);
    // Making a link needs a right Windows may not give the test: skip.
    if symlink_dir(&other, root.join("via")).is_err() {
        return;
    }
    let rel = |p: &str| RelPath::parse(p).unwrap_or_else(|e| panic!("{e}"));
    assert!(t.host.read_plain(&root, &root, &rel("docs/a.txt")).is_ok());
    assert!(t.host.read_plain(&root, &root, &rel("via/b.txt")).is_err());
    assert!(t.host.list_plain(&root, &rel("via")).is_err());
    assert!(
        t.host
            .read_plain(&root, &root.join("via"), &rel("b.txt"))
            .is_err()
    );
}
