//! Profiles as CDP commands.

use ovra_core::services::{Browser, Profiling};

use super::setup;

#[tokio::test(start_paused = true)]
async fn a_profile_samples_for_its_seconds_and_turns_the_profiler_off() {
    let s = setup();
    let page = s
        .open("s1", "http://localhost:5173/")
        .await
        .expect("open")
        .id;
    let cpu = s
        .browser
        .profile(&page, Profiling::Cpu, 2)
        .await
        .expect("cpu");
    let heap = s
        .browser
        .profile(&page, Profiling::Heap, 1)
        .await
        .expect("heap");
    assert_eq!((cpu.took_ms >= 2000, heap.heap), (true, Some((1000, 4000))));
    let top = |p: &ovra_core::services::Profile| {
        p.top
            .iter()
            .map(|l| format!("{} {} {}", l.function, l.own, l.total))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        (top(&cpu), top(&heap)),
        (vec!["add 2 2".to_owned()], vec!["grow 64 64".to_owned()])
    );
    s.until("HeapProfiler.disable").await;
    insta::assert_debug_snapshot!(s.sent(&["Profiler", "HeapProfiler", "Runtime.getHeapUsage"]));
}

#[tokio::test(start_paused = true)]
async fn a_dropped_profile_turns_the_profiler_off_and_one_runs_at_a_time() {
    let s = setup();
    let page = s
        .open("s1", "http://localhost:5173/")
        .await
        .expect("open")
        .id;
    let (first, second) = tokio::join!(
        s.browser.profile(&page, Profiling::Cpu, 1),
        s.browser.profile(&page, Profiling::Heap, 1)
    );
    let refused = second.expect_err("one at a time");
    assert!(
        first.is_ok() && refused.message.contains("running already"),
        "{refused:?}"
    );
    let _ = s.sent(&[]);
    let dropped = tokio::time::timeout(
        std::time::Duration::from_secs(1),
        s.browser.profile(&page, Profiling::Cpu, 5),
    )
    .await;
    assert!(dropped.is_err());
    s.until("Profiler.disable").await;
    assert!(s.browser.profile(&page, Profiling::Heap, 1).await.is_ok());
}
