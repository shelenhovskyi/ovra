use super::*;

#[test]
fn cloudflared_names_its_link_in_a_box() {
    let line = "2026-12-06T10:00:00Z INF |  https://calm-river-12.trycloudflare.com    |";
    assert_eq!(
        Kind::Cloudflared.link(line).as_deref(),
        Some("https://calm-river-12.trycloudflare.com")
    );
    assert_eq!(
        Kind::Cloudflared.link("see https://www.cloudflare.com/x"),
        None
    );
    assert_eq!(
        Kind::Cloudflared.link("https://a.trycloudflare.com/../evil"),
        None
    );
}

#[test]
fn ngrok_names_its_link_on_the_started_tunnel_line() {
    let line = r#"{"lvl":"info","msg":"started tunnel","url":"https://ab12.ngrok-free.app"}"#;
    assert_eq!(
        Kind::Ngrok.link(line).as_deref(),
        Some("https://ab12.ngrok-free.app")
    );
    let other = r#"{"msg":"client session established","url":"https://x.ngrok.app"}"#;
    assert_eq!(Kind::Ngrok.link(other), None);
    assert_eq!(
        Kind::Ngrok.link(r#"{"msg":"started tunnel","url":"http://x"}"#),
        None
    );
}

#[test]
fn both_programs_point_at_the_port_on_this_computer() {
    let words = |kind: Kind| -> Vec<String> {
        kind.args(5173)
            .into_iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    };
    assert_eq!(
        words(Kind::Cloudflared),
        [
            "tunnel",
            "--no-autoupdate",
            "--url",
            "http://localhost:5173"
        ]
    );
    assert_eq!(
        words(Kind::Ngrok),
        [
            "http",
            "http://localhost:5173",
            "--log",
            "stdout",
            "--log-format",
            "json"
        ]
    );
}

#[cfg(unix)]
mod program {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    /// A stand-in program: a shell script.
    fn script(dir: &tempfile::TempDir, body: &str) -> PathBuf {
        let path = dir.path().join("fake-tunnel");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap_or_else(|e| panic!("{e}"));
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .unwrap_or_else(|e| panic!("{e}"));
        path
    }

    fn flag() -> (Arc<AtomicBool>, Box<dyn FnOnce() + Send>) {
        let flag = Arc::new(AtomicBool::new(false));
        let set = Arc::clone(&flag);
        (flag, Box::new(move || set.store(true, Ordering::SeqCst)))
    }

    #[tokio::test]
    async fn a_link_opens_and_closes_without_calling_ended() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = script(
            &dir,
            "echo starting >&2\necho '|  https://a-b.trycloudflare.com  |' >&2\nexec sleep 60",
        );
        let tunnels = PersonTunnels::default();
        let id = TunnelId("t1".into());
        let (ended, on_end) = flag();
        let link = run(
            &tunnels.open,
            &id,
            Kind::Cloudflared,
            path,
            vec![],
            LIMIT,
            on_end,
        )
        .await
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(link, "https://a-b.trycloudflare.com");
        tunnels.close(&id);
        assert!(
            tunnels
                .open
                .lock()
                .unwrap_or_else(|e| panic!("{e}"))
                .is_empty()
        );
        tokio::task::yield_now().await;
        assert!(!ended.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn a_program_that_stops_by_itself_calls_ended() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = script(&dir, "echo '|  https://x.trycloudflare.com  |' >&2\nexit 0");
        let tunnels = PersonTunnels::default();
        let id = TunnelId("t2".into());
        let (ended, on_end_rx) = oneshot::channel();
        let on_end = Box::new(move || {
            let _ = ended.send(());
        });
        run(
            &tunnels.open,
            &id,
            Kind::Cloudflared,
            path,
            vec![],
            LIMIT,
            on_end,
        )
        .await
        .unwrap_or_else(|e| panic!("{e}"));
        on_end_rx.await.unwrap_or_else(|e| panic!("{e}"));
        assert!(
            tunnels
                .open
                .lock()
                .unwrap_or_else(|e| panic!("{e}"))
                .is_empty()
        );
    }

    #[tokio::test]
    async fn a_program_that_stops_without_a_link_says_its_last_line() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = script(&dir, "echo 'ERR authentication failed' >&2\nexit 1");
        let tunnels = PersonTunnels::default();
        let (_, on_end) = flag();
        let error = run(
            &tunnels.open,
            &TunnelId("t3".into()),
            Kind::Ngrok,
            path,
            vec![],
            LIMIT,
            on_end,
        )
        .await
        .err()
        .unwrap_or_else(|| panic!("no error"));
        assert_eq!(error.code, ErrorCode::Unavailable);
        assert!(
            error
                .message
                .contains("ngrok stopped without a link: ERR authentication failed"),
            "{}",
            error.message
        );
    }

    #[tokio::test]
    async fn a_silent_program_is_stopped_at_the_limit() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = script(&dir, "exec sleep 60");
        let tunnels = PersonTunnels::default();
        let (_, on_end) = flag();
        let error = run(
            &tunnels.open,
            &TunnelId("t4".into()),
            Kind::Cloudflared,
            path,
            vec![],
            Duration::from_millis(50),
            on_end,
        )
        .await
        .err()
        .unwrap_or_else(|| panic!("no error"));
        assert!(error.message.contains("gave no link"), "{}", error.message);
    }

    /// Whether `pid` has ended (gone, or a zombie waiting to be reaped).
    #[cfg(target_os = "linux")]
    fn ended(pid: &str) -> bool {
        std::fs::read_to_string(format!("/proc/{pid}/stat")).map_or(true, |stat| {
            stat.rsplit(')')
                .next()
                .is_some_and(|rest| rest.trim_start().starts_with('Z'))
        })
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn close_ends_the_program_and_what_it_started() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let pids = dir.path().join("pids");
        let path = script(
            &dir,
            &format!(
                "sleep 60 &\necho $$ $! > {}\necho '|  https://w.trycloudflare.com  |' >&2\nwait",
                pids.display()
            ),
        );
        let tunnels = PersonTunnels::default();
        let id = TunnelId("t5".into());
        let (_, on_end) = flag();
        run(
            &tunnels.open,
            &id,
            Kind::Cloudflared,
            path,
            vec![],
            LIMIT,
            on_end,
        )
        .await
        .unwrap_or_else(|e| panic!("{e}"));
        let text = std::fs::read_to_string(&pids).unwrap_or_else(|e| panic!("{e}"));
        let both: Vec<&str> = text.split_whitespace().collect();
        assert_eq!(both.len(), 2, "{text}");
        tunnels.close(&id);
        for _ in 0..100_000 {
            if both.iter().all(|pid| ended(pid)) {
                return;
            }
            tokio::task::yield_now().await;
        }
        panic!("still running: {both:?}");
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn close_all_ends_every_program_at_once() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let pids = dir.path().join("pid");
        let path = script(
            &dir,
            &format!(
                "echo $$ > {}\necho '|  https://q.trycloudflare.com  |' >&2\nexec sleep 60",
                pids.display()
            ),
        );
        let tunnels = PersonTunnels::default();
        let (_, on_end) = flag();
        run(
            &tunnels.open,
            &TunnelId("t6".into()),
            Kind::Cloudflared,
            path,
            vec![],
            LIMIT,
            on_end,
        )
        .await
        .unwrap_or_else(|e| panic!("{e}"));
        let pid = std::fs::read_to_string(&pids).unwrap_or_else(|e| panic!("{e}"));
        tunnels.close_all();
        assert!(
            tunnels
                .open
                .lock()
                .unwrap_or_else(|e| panic!("{e}"))
                .is_empty()
        );
        for _ in 0..100_000 {
            if ended(pid.trim()) {
                return;
            }
            tokio::task::yield_now().await;
        }
        panic!("still running: {pid}");
    }
}
