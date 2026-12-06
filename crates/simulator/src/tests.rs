use ovra_core::protocol::simulator::{DeviceId, SimInput, SimKey};
use ovra_core::services::Simulators as _;

use super::{XcodeSimulators, args, parse};

const ID: &str = "A1B2C3D4-0000-4000-8000-000000000001";

fn id() -> DeviceId {
    DeviceId::parse(ID).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn lists_iphones_running_first_then_newest() {
    let json = br#"{"devices": {
      "com.apple.CoreSimulator.SimRuntime.iOS-17-5": [
        {"udid": "A1B2C3D4-0000-4000-8000-000000000002", "name": "iPhone 15", "state": "Shutdown", "isAvailable": true}
      ],
      "com.apple.CoreSimulator.SimRuntime.iOS-18-2": [
        {"udid": "A1B2C3D4-0000-4000-8000-000000000003", "name": "iPhone 16", "state": "Shutdown", "isAvailable": true},
        {"udid": "not-a-uuid", "name": "Odd", "state": "Booted", "isAvailable": true},
        {"udid": "A1B2C3D4-0000-4000-8000-000000000004", "name": "Gone", "state": "Shutdown", "isAvailable": false}
      ],
      "com.apple.CoreSimulator.SimRuntime.iOS-16-4": [
        {"udid": "A1B2C3D4-0000-4000-8000-000000000001", "name": "iPad Air", "state": "Booted", "isAvailable": true}
      ],
      "com.apple.CoreSimulator.SimRuntime.watchOS-11-0": [
        {"udid": "A1B2C3D4-0000-4000-8000-000000000005", "name": "Watch", "state": "Booted", "isAvailable": true}
      ]
    }}"#;
    let shown: Vec<String> = parse::devices(json)
        .iter()
        .map(|d| {
            format!(
                "{} ({}){}",
                d.name,
                d.runtime,
                if d.booted { " running" } else { "" }
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            "iPad Air (iOS 16.4) running",
            "iPhone 16 (iOS 18.2)",
            "iPhone 15 (iOS 17.5)"
        ]
    );
    assert!(parse::devices(b"not json").is_empty());
}

#[test]
fn reads_the_png_size_and_the_screen_in_points() {
    let png = [
        b"\x89PNG\r\n\x1a\n".as_slice(),
        &[0, 0, 0, 13],
        b"IHDR",
        &1179u32.to_be_bytes(),
        &2556u32.to_be_bytes(),
    ]
    .concat();
    assert_eq!(parse::png_size(&png), Some((1179, 2556)));
    assert_eq!(parse::png_size(b"GIF89a"), None);
    let ui = br#"[{"type": "Application", "frame": {"x": 0, "y": 0, "width": 393, "height": 852}, "children": []}]"#;
    assert_eq!(parse::points(ui), Some((393.0, 852.0)));
    assert_eq!(
        parse::points(br#"[{"frame": {"width": 0, "height": 0}}]"#),
        None
    );
}

#[test]
fn only_a_secure_text_field_is_a_password_field() {
    for field in [
        br#"[{"type": "SecureTextField", "frame": {}}]"#.as_slice(),
        br#"{"role": "AXTextField", "subrole": "AXSecureTextField"}"#,
        br#"[{"type": "Other", "role_description": "Secure Text Field"}]"#,
    ] {
        assert!(
            parse::password_field(field),
            "{}",
            String::from_utf8_lossy(field)
        );
    }
    for other in [
        br#"[{"type": "TextField", "role_description": "text field"}]"#.as_slice(),
        // A field inside the element at the point is not that element.
        br#"[{"type": "Application", "children": [{"type": "SecureTextField"}]}]"#,
        br#"[]"#,
        b"not json",
    ] {
        assert!(
            !parse::password_field(other),
            "{}",
            String::from_utf8_lossy(other)
        );
    }
}

#[test]
fn command_lines() {
    assert_eq!(
        args::screenshot(&id(), std::path::Path::new("/tmp/shot.png")),
        [
            "simctl",
            "io",
            ID,
            "screenshot",
            "--type=png",
            "/tmp/shot.png"
        ]
    );
    assert_eq!(args::boot(&id()), ["simctl", "bootstatus", ID, "-b"]);
    assert_eq!(
        args::describe_at(&id(), (5000, 2500), (400.0, 800.0)),
        ["describe-ui", "--point", "200.0,200.0", "--udid", ID]
    );
    // The password goes on standard input, never in the arguments.
    assert_eq!(args::type_stdin(&id()), ["type", "--stdin", "--udid", ID]);
    assert_eq!(
        args::install(&id(), std::path::Path::new("/w/build/App.app")),
        ["simctl", "install", ID, "/w/build/App.app"]
    );
    assert_eq!(
        args::launch(&id(), "com.example.app"),
        [
            "simctl",
            "launch",
            "--terminate-running-process",
            ID,
            "com.example.app"
        ]
    );
    assert_eq!(
        args::window(std::path::Path::new("/X/Simulator.app"), &id()),
        ["-a", "/X/Simulator.app", "--args", "-CurrentDeviceUDID", ID]
    );
    let size = (393.0, 852.0);
    assert_eq!(
        args::input(&id(), &SimInput::Tap { x: 5000, y: 10_000 }, size),
        ["tap", "-x", "196.5", "-y", "852.0", "--udid", ID]
    );
    assert_eq!(
        args::input(
            &id(),
            &SimInput::Swipe {
                from_x: 0,
                from_y: 7500,
                to_x: 0,
                to_y: 2500
            },
            size
        ),
        [
            "swipe",
            "--start-x",
            "0.0",
            "--start-y",
            "639.0",
            "--end-x",
            "0.0",
            "--end-y",
            "213.0",
            "--udid",
            ID
        ]
    );
    // Text that looks like a flag stays text.
    assert_eq!(
        args::input(
            &id(),
            &SimInput::Text {
                text: "--udid x".into()
            },
            size
        ),
        ["type", "--udid", ID, "--", "--udid x"]
    );
    let key = |key, times| SimInput::Key { key, times };
    assert_eq!(
        args::input(&id(), &key(SimKey::Backspace, 3), size),
        ["key-sequence", "--keycodes", "42,42,42", "--udid", ID]
    );
    assert_eq!(
        args::input(&id(), &key(SimKey::Return, 1), size),
        ["key-sequence", "--keycodes", "40", "--udid", ID]
    );
    assert_eq!(
        args::input(&id(), &key(SimKey::SelectAll, 1), size),
        [
            "key-combo",
            "--modifiers",
            "227",
            "--key",
            "4",
            "--udid",
            ID
        ]
    );
    assert_eq!(
        args::input(&id(), &SimInput::Home, size),
        ["button", "home", "--udid", ID]
    );
}

#[tokio::test]
async fn off_a_mac_nothing_is_available() {
    if cfg!(target_os = "macos") {
        return;
    }
    let found = XcodeSimulators::new()
        .find()
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!found.available && found.devices.is_empty());
}

#[test]
fn screenshots_go_to_fresh_files_in_the_temporary_folder() {
    let (a, b) = (super::shot_file(), super::shot_file());
    assert_ne!(a, b);
    assert!(a.starts_with(std::env::temp_dir()) && a.is_absolute());
}

/// A launched Mac app's working folder is the read-only `/`: the tools run
/// in the temporary folder, so a file they write beside them can be written.
#[cfg(unix)]
#[tokio::test]
async fn tools_run_in_the_temporary_folder() {
    let out = super::run(
        std::path::Path::new("/bin/sh"),
        vec!["-c".into(), "pwd -P".into()],
        std::time::Duration::from_secs(2),
    )
    .await
    .unwrap_or_else(|e| panic!("{e}"));
    let temp = std::env::temp_dir()
        .canonicalize()
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(String::from_utf8_lossy(&out).trim(), temp.to_string_lossy());
}

#[cfg(unix)]
#[tokio::test]
async fn input_goes_to_standard_input_to_its_end() {
    let out = super::run_with(
        std::path::Path::new("/bin/cat"),
        Vec::new(),
        std::time::Duration::from_secs(2),
        Some(b"hunter 2"),
    )
    .await
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(out, b"hunter 2");
}

#[cfg(unix)]
#[test]
fn installs_only_a_folder_inside_the_work_dir_with_no_link_on_the_way() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (work, other) = (dir.path().join("work"), dir.path().join("other"));
    for app in [work.join("build/App.app"), other.join("Other.app")] {
        std::fs::create_dir_all(app).unwrap_or_else(|e| panic!("{e}"));
    }
    let link = |to: &std::path::Path, at: &str| {
        std::os::unix::fs::symlink(to, work.join(at)).unwrap_or_else(|e| panic!("{e}"));
    };
    link(&other.join("Other.app"), "build/Link.app");
    link(&other, "out");
    let real = work
        .join("build/App.app")
        .canonicalize()
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        super::inside(&work, std::path::Path::new("build/App.app")).ok(),
        Some(real)
    );
    for refused in [
        "build/Link.app",
        "out/Other.app",
        "../other/Other.app",
        "build/None.app",
    ] {
        let tried = super::inside(&work, std::path::Path::new(refused));
        assert_eq!(
            tried.map_err(|e| e.code),
            Err(ovra_core::protocol::ErrorCode::Forbidden),
            "{refused}"
        );
    }
}

#[test]
fn finds_simulator_app_in_the_xcode_in_use_else_in_applications() {
    let tmp = std::env::temp_dir().join(format!("ovra-sim-app-{}", std::process::id()));
    let inside = |xcode: &str| {
        tmp.join(xcode)
            .join("Contents/Developer/Applications/Simulator.app")
    };
    for xcode in ["Xcode.app", "Xcode-beta.app"] {
        std::fs::create_dir_all(inside(xcode)).unwrap_or_else(|e| panic!("{e}"));
    }
    std::fs::create_dir_all(tmp.join("Other.app")).unwrap_or_else(|e| panic!("{e}"));
    let selected = tmp.join("Xcode.app/Contents/Developer");
    assert_eq!(
        super::simulator_app(Some(selected), &tmp),
        Some(inside("Xcode.app"))
    );
    // Only the command line tools selected: an Xcode in Applications.
    let tools = Some(std::path::PathBuf::from(
        "/Library/Developer/CommandLineTools",
    ));
    assert_eq!(super::simulator_app(tools, &tmp), Some(inside("Xcode.app")));
    std::fs::remove_dir_all(inside("Xcode.app")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        super::simulator_app(None, &tmp),
        Some(inside("Xcode-beta.app"))
    );
    std::fs::remove_dir_all(&tmp).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(super::simulator_app(None, &tmp), None);
}

/// Xcode 27 has no Simulator.app: Device Hub shows the simulators.
#[test]
fn finds_device_hub_in_xcode_27() {
    let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let hub = tmp
        .path()
        .join("Xcode.app/Contents/Applications/DeviceHub.app");
    std::fs::create_dir_all(&hub).unwrap_or_else(|e| panic!("{e}"));
    std::fs::create_dir_all(tmp.path().join("Xcode.app/Contents/Developer"))
        .unwrap_or_else(|e| panic!("{e}"));
    let selected = tmp.path().join("Xcode.app/Contents/Developer");
    assert_eq!(
        super::simulator_app(Some(selected), tmp.path()),
        Some(hub.clone())
    );
    assert_eq!(super::simulator_app(None, tmp.path()), Some(hub));
}

/// A shim with no version set (mise, asdf) fails; the next AXe is used.
#[cfg(unix)]
#[tokio::test]
async fn an_axe_that_does_not_start_is_skipped() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let script = |name: &str, body: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap_or_else(|e| panic!("{e}"));
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .unwrap_or_else(|e| panic!("{e}"));
        path
    };
    let shim = script("shim", "echo 'No version is set for shim: axe' >&2; exit 1");
    let real = script("real", "echo 1.8.0");
    assert_eq!(
        super::first_working(vec![shim.clone(), real.clone()]).await,
        Some(real)
    );
    assert_eq!(super::first_working(vec![shim]).await, None);
}

#[test]
fn a_serve_line_drops_the_device_and_quotes_what_a_shell_would_split() {
    let phone = id();
    let tap = super::args::input(&phone, &SimInput::Tap { x: 0, y: 10_000 }, (402.0, 874.0));
    assert_eq!(
        super::serve::line(&tap, &phone).as_deref(),
        Some("tap -x 0.0 -y 874.0")
    );
    let text = SimInput::Text {
        text: "hi there; $HOME".into(),
    };
    let typed = super::args::input(&phone, &text, (0.0, 0.0));
    assert_eq!(
        super::serve::line(&typed, &phone).as_deref(),
        Some("type -- 'hi there; $HOME'")
    );
    let quote = SimInput::Text {
        text: "it's".into(),
    };
    let quoted = super::args::input(&phone, &quote, (0.0, 0.0));
    assert_eq!(super::serve::line(&quoted, &phone), None);
    for text in ["x\" --udid OTHER \"", "a\\b", "--udid"] {
        let typed = super::args::input(&phone, &SimInput::Text { text: text.into() }, (0.0, 0.0));
        assert_eq!(super::serve::line(&typed, &phone), None, "{text}");
    }
}

/// A fake `axe serve`: ready, then one answer per line, an error for `bad`.
#[cfg(unix)]
#[tokio::test]
async fn serve_runs_lines_in_one_process_and_says_axes_errors() {
    use std::os::unix::fs::PermissionsExt as _;

    use super::serve::{Failed, Serves};
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let axe = dir.path().join("axe");
    let ok = r#"{"didError":false,"data":{"result":{"pid":"'$$'"}}}"#;
    let bad = r#"{"didError":true,"data":{},"error":{"message":"no such key"}}"#;
    let body = format!(
        "#!/bin/sh\necho '{{\"didError\":false,\"data\":{{\"result\":{{\"ready\":true}}}}}}'\nwhile read -r line; do case \"$line\" in bad*) echo '{bad}';; hang*) sleep 5;; noise*) echo log; echo '{ok}';; *) echo '{ok}';; esac; done\n"
    );
    std::fs::write(&axe, body).unwrap_or_else(|e| panic!("{e}"));
    std::fs::set_permissions(&axe, std::fs::Permissions::from_mode(0o755))
        .unwrap_or_else(|e| panic!("{e}"));
    let serves = Serves::default();
    let phone = id();
    let call = |args: &[&str]| {
        let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        let (serves, axe, phone) = (&serves, &axe, &phone);
        async move {
            serves
                .call(axe, phone, &args, std::time::Duration::from_secs(2))
                .await
        }
    };
    let first = call(&["ping"]).await.unwrap_or_else(|e| panic!("{e:?}"));
    let second = call(&["ping"]).await.unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(first["pid"], second["pid"], "one process");
    assert_eq!(
        call(&["bad"]).await,
        Err(Failed::Refused("no such key".into()))
    );
    assert_eq!(call(&["type", "--", "it's"]).await, Err(Failed::Unservable));
    serves.forget(&phone);
    let third = call(&["ping"]).await.unwrap_or_else(|e| panic!("{e:?}"));
    assert_ne!(first["pid"], third["pid"], "a new process after forget");
    // A line not answered, or answered with something else, is lost: the
    // process goes, so no late answer is read as the next call's.
    let quick = |args: &[&str]| {
        let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        let (serves, axe, phone) = (&serves, &axe, &phone);
        async move {
            serves
                .call(axe, phone, &args, std::time::Duration::from_millis(200))
                .await
        }
    };
    assert_eq!(quick(&["hang"]).await, Err(Failed::Lost));
    let fourth = call(&["ping"]).await.unwrap_or_else(|e| panic!("{e:?}"));
    assert_ne!(third["pid"], fourth["pid"], "a new process after a hang");
    assert_eq!(call(&["noise"]).await, Err(Failed::Lost));
    let fifth = call(&["ping"]).await.unwrap_or_else(|e| panic!("{e:?}"));
    assert_ne!(fourth["pid"], fifth["pid"], "a new process after noise");
}

/// A serve that does not start is not started again for every frame.
#[cfg(unix)]
#[tokio::test]
async fn a_serve_that_does_not_start_waits_before_the_next_try() {
    use std::os::unix::fs::PermissionsExt as _;

    use super::serve::{Failed, Serves};
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let axe = dir.path().join("axe");
    let count = dir.path().join("count");
    std::fs::write(
        &axe,
        format!("#!/bin/sh\necho x >> '{}'\nexit 1\n", count.display()),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    std::fs::set_permissions(&axe, std::fs::Permissions::from_mode(0o755))
        .unwrap_or_else(|e| panic!("{e}"));
    let serves = Serves::default();
    let ping = vec!["ping".to_owned()];
    for _ in 0..3 {
        let answer = serves
            .call(&axe, &id(), &ping, std::time::Duration::from_secs(1))
            .await;
        assert_eq!(answer, Err(Failed::NotStarted));
    }
    let started = std::fs::read_to_string(&count).unwrap_or_default();
    assert_eq!(started.lines().count(), 1);
}
