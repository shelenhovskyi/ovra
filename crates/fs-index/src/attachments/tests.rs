use std::fs;
use std::path::Path;

use ovra_services::Attachments;
use ovra_services::path::RelPath;
use ovra_services::protocol::ErrorCode;
use ovra_services::protocol::projects::ProjectId;

use super::AttachmentFolders;

fn rel(path: &str) -> RelPath {
    RelPath::parse(path).expect("valid path")
}

fn p1() -> ProjectId {
    ProjectId("a1b2".into())
}

fn names(store: &AttachmentFolders) -> Vec<String> {
    let mut names: Vec<String> = store
        .list()
        .expect("list")
        .into_iter()
        .map(|f| format!("{}:{}:{}", f.project.0, f.path, f.bytes))
        .collect();
    names.sort();
    names
}

#[test]
fn files_are_written_read_used_and_removed_in_the_project_s_own_folder() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let store = AttachmentFolders::new(tmp.path().join("attachments"));
    assert!(store.list().expect("list").is_empty());
    store
        .create(&p1(), &rel("shot.png"), b"PNG")
        .expect("create");
    store
        .create(&p1(), &rel("drop/a.txt"), b"a")
        .expect("create");
    let taken = store.create(&p1(), &rel("shot.png"), b"x");
    assert_eq!(taken.expect_err("taken").code, ErrorCode::Conflict);
    assert_eq!(store.read(&p1(), &rel("shot.png")).expect("read"), b"PNG");
    assert_eq!(names(&store), ["a1b2:drop/a.txt:1", "a1b2:shot.png:3"]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = store.folder(&p1()).expect("folder");
        let mode = fs::metadata(&folder).expect("meta").permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "only the person reads them");
    }
    // An old time, then a use marks it now.
    let file = tmp.path().join("attachments/a1b2/shot.png");
    fs::File::options()
        .write(true)
        .open(&file)
        .and_then(|f| f.set_modified(std::time::UNIX_EPOCH))
        .expect("age");
    let used = |store: &AttachmentFolders| {
        store
            .list()
            .expect("list")
            .into_iter()
            .find(|f| f.path.as_str() == "shot.png")
            .map(|f| f.used_ms)
    };
    assert_eq!(used(&store), Some(0));
    store.touch(&p1(), &rel("shot.png")).expect("touch");
    assert!(used(&store).is_some_and(|ms| ms > 0));
    store
        .remove(&p1(), &[rel("drop/a.txt"), rel("gone.png")])
        .expect("remove");
    assert_eq!(names(&store), ["a1b2:shot.png:3"]);
    assert!(
        !tmp.path().join("attachments/a1b2/drop").exists(),
        "an emptied folder goes"
    );
    // An id that is not a plain name has no folder.
    let odd = ProjectId("../x".into());
    assert_eq!(store.folder(&odd), None);
    assert!(store.create(&odd, &rel("a"), b"a").is_err());
}

#[cfg(unix)]
#[test]
fn nothing_is_read_or_removed_through_a_link() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let store = AttachmentFolders::new(tmp.path().join("attachments"));
    store
        .create(&p1(), &rel("shot.png"), b"PNG")
        .expect("create");
    fs::write(tmp.path().join("secret"), "s").expect("write");
    fs::create_dir(tmp.path().join("keys")).expect("mkdir");
    let folder = tmp.path().join("attachments/a1b2");
    std::os::unix::fs::symlink(tmp.path().join("secret"), folder.join("link")).expect("link");
    std::os::unix::fs::symlink(tmp.path().join("keys"), folder.join("dir")).expect("link");
    assert_eq!(
        store.read(&p1(), &rel("link")).expect_err("a link").code,
        ErrorCode::Forbidden
    );
    assert!(!store.is_plain(&p1(), &rel("link")));
    assert!(!store.is_plain(&p1(), &rel("dir")));
    assert!(!store.is_plain(&p1(), &rel("dir/x")));
    assert!(store.is_plain(&p1(), &rel("shot.png")));
    assert!(store.is_plain(&p1(), &RelPath::root()));
    assert!(store.create(&p1(), &rel("dir/new"), b"x").is_err());
    assert!(store.remove(&p1(), &[rel("link")]).is_err());
    assert!(tmp.path().join("secret").exists());
    assert_eq!(names(&store), ["a1b2:shot.png:3"], "links are not listed");
}

#[test]
fn an_old_in_project_folder_moves_in_and_goes() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let store = AttachmentFolders::new(tmp.path().join("attachments"));
    let old = tmp.path().join("project/.ovra-attachments");
    fs::create_dir_all(old.join("drop")).expect("mkdir");
    fs::write(old.join(".gitignore"), "*\n").expect("write");
    fs::write(old.join("shot.png"), "PNG").expect("write");
    fs::write(old.join("drop/a.txt"), "a").expect("write");
    fs::File::options()
        .write(true)
        .open(old.join("shot.png"))
        .and_then(|f| f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(5)))
        .expect("age");
    // A name taken already is kept as it is; the newcomer is numbered.
    store
        .create(&p1(), &rel("shot.png"), b"NEW")
        .expect("create");
    assert_eq!(store.adopt(&p1(), &old).expect("adopt"), 2);
    assert!(!old.exists(), "the old folder goes");
    assert_eq!(
        names(&store),
        ["a1b2:drop/a.txt:1", "a1b2:shot-2.png:3", "a1b2:shot.png:3"]
    );
    let moved = store
        .list()
        .expect("list")
        .into_iter()
        .find(|f| f.path.as_str() == "shot-2.png")
        .map(|f| f.used_ms);
    // Used now: the move counts as a use, so clean-up gives it 30 days.
    assert!(moved.is_some_and(|ms| ms > 5000), "{moved:?}");
    // Nothing there, or a link by that name: nothing happens.
    assert_eq!(store.adopt(&p1(), &old).expect("adopt"), 0);
    #[cfg(unix)]
    {
        let elsewhere = tmp.path().join("elsewhere");
        fs::create_dir(&elsewhere).expect("mkdir");
        fs::write(elsewhere.join("keep.txt"), "k").expect("write");
        std::os::unix::fs::symlink(&elsewhere, &old).expect("link");
        assert_eq!(store.adopt(&p1(), &old).expect("adopt"), 0);
        assert!(elsewhere.join("keep.txt").exists());
    }
}

#[cfg(unix)]
#[test]
fn links_in_an_old_folder_stay_in_the_project() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let store = AttachmentFolders::new(tmp.path().join("attachments"));
    let old = tmp.path().join("project/.ovra-attachments");
    fs::create_dir_all(old.join("drop")).expect("mkdir");
    fs::write(old.join("drop/a.txt"), "a").expect("write");
    std::os::unix::fs::symlink("/etc", old.join("drop/etc")).expect("link");
    std::os::unix::fs::symlink("/etc/hosts", old.join("hosts")).expect("link");
    assert_eq!(store.adopt(&p1(), &old).expect("adopt"), 1);
    assert_eq!(names(&store), ["a1b2:drop/a.txt:1"]);
    assert!(!tmp.path().join("attachments/a1b2/drop/etc").exists());
    // The links stay where they were, in the old folder.
    assert!(fs::symlink_metadata(old.join("drop/etc")).is_ok_and(|m| m.file_type().is_symlink()));
    assert!(fs::symlink_metadata(old.join("hosts")).is_ok());
    assert!(!tmp.path().join("project/.ovra-attachments.moving").exists());
}

#[test]
fn a_folder_the_person_put_more_in_stays() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let store = AttachmentFolders::new(tmp.path().join("attachments"));
    let old = tmp.path().join("project/.ovra-attachments");
    fs::create_dir_all(&old).expect("mkdir");
    // Not Ovra's own `.gitignore`: the person's, which stays.
    fs::write(old.join(".gitignore"), "*.png\n").expect("write");
    fs::write(old.join("a.png"), "a").expect("write");
    assert_eq!(store.adopt(&p1(), &old).expect("adopt"), 1);
    assert!(old.join(".gitignore").exists());
    assert!(Path::new(&old).exists());
}
