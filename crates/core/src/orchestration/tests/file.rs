//! `review.file`: a changed file read from the task's copy, read-only.

use super::*;
use crate::protocol::fs::{FileBody, FileContent};

async fn file(core: &Core, path: &str) -> Result<FileContent, ProtocolError> {
    let response = call(
        core,
        json!({"method": "review.file", "params": {"id": "r1", "path": path}}),
    )
    .await?;
    let Response::Review(ReviewResponse::File(file)) = response else {
        panic!("unexpected {response:?}");
    };
    Ok(file)
}

#[tokio::test]
async fn a_changed_file_is_read_from_the_copy_and_nothing_else_is() {
    let f = fx(say()).await;
    f.wt.put(ROOT, "notes.txt", "kept as it was\n");
    f.wt.put(ROOT, "old.txt", "to delete\n");
    let mut rx = f.core.subscribe();
    start_task(&f.core, 3).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&boss, "w", "x", false).await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, "s2", AgentStatus::Idle).await;
    f.wt.put(&worker.worktree, "out/result.csv", "x,y\n1,2\n");
    f.wt.put(ROOT, "out/result.csv", "the project's own\n");
    f.wt.delete(&worker.worktree, "old.txt");
    reviews(&f.core).await;

    let read = file(&f.core, "out/result.csv").await;
    let read = read.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        read.body,
        FileBody::Text {
            text: "x,y\n1,2\n".into()
        }
    );
    assert_eq!(read.size, 8);

    // A file of the copy the worker did not change, or no file, or a path
    // out of the copy: refused, never read.
    for path in ["notes.txt", "old.txt", "missing.csv"] {
        assert_eq!(
            code(file(&f.core, path).await),
            ErrorCode::NotFound,
            "{path}"
        );
    }
    assert_eq!(
        code(file(&f.core, "../etc/passwd").await),
        ErrorCode::Forbidden
    );

    // Decided: nothing more is read from the copy.
    ok(
        &f.core,
        json!({"method": "review.reject", "params": {"id": "r1"}}),
    )
    .await;
    assert_eq!(
        code(file(&f.core, "out/result.csv").await),
        ErrorCode::NotFound
    );
}
