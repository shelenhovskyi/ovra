use ovra_services::Simulators as _;
use ovra_services::fakes::wait;
use ovra_services::protocol::simulator::{DeviceId, SimInput, SimKey};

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
            Err(ovra_services::protocol::ErrorCode::Forbidden),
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
                .call(
                    axe,
                    phone,
                    super::serve::Lane::Input,
                    &args,
                    std::time::Duration::from_secs(2),
                )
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
                .call(
                    axe,
                    phone,
                    super::serve::Lane::Input,
                    &args,
                    std::time::Duration::from_millis(200),
                )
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
            .call(
                &axe,
                &id(),
                super::serve::Lane::Input,
                &ping,
                std::time::Duration::from_secs(1),
            )
            .await;
        assert_eq!(answer, Err(Failed::NotStarted));
    }
    let started = std::fs::read_to_string(&count).unwrap_or_default();
    assert_eq!(started.lines().count(), 1);
}

mod look {
    use ovra_services::protocol::simulator::{
        SimLogLevel, SimLogQuery, SimPrivacyAction, SimPrivacyService, SimSetting, SimTextSize,
    };

    use super::id;
    use crate::look;

    #[test]
    fn a_followed_log_streams_the_installed_apps_lines() {
        let args = look::log_stream(&id());
        assert_eq!(
            args[..9],
            [
                "simctl",
                "spawn",
                id().as_str(),
                "log",
                "stream",
                "--style",
                "ndjson",
                "--level",
                "default"
            ]
        );
        assert_eq!(
            args[9..],
            [
                "--predicate",
                "processImagePath CONTAINS \"/Containers/Bundle/Application/\""
            ]
        );
    }

    #[test]
    fn log_predicates_quote_what_they_are_given() {
        let query = SimLogQuery {
            level: SimLogLevel::Error,
            grep: Some(r#"say "hi" \ now"#.into()),
            ..SimLogQuery::default()
        };
        assert_eq!(
            look::predicate(&query, None).as_deref(),
            Some(
                r#"processImagePath CONTAINS "/Containers/Bundle/Application/" AND (messageType == error OR messageType == fault) AND eventMessage CONTAINS[c] "say \"hi\" \\ now""#
            )
        );
        let all = SimLogQuery {
            all_processes: true,
            ..SimLogQuery::default()
        };
        assert_eq!(look::predicate(&all, None), None);
        assert_eq!(
            look::predicate(&all, Some("/x/Demo.app")).as_deref(),
            Some(r#"processImagePath BEGINSWITH "/x/Demo.app""#)
        );
        let debug = SimLogQuery {
            level: SimLogLevel::Debug,
            seconds: 60,
            ..all
        };
        assert_eq!(
            look::log_show(&id(), &debug, None),
            [
                "simctl",
                "spawn",
                super::ID,
                "log",
                "show",
                "--style",
                "ndjson",
                "--last",
                "60s",
                "--info",
                "--debug"
            ]
        );
    }

    #[test]
    fn reads_ndjson_log_lines() {
        let line = br#"{"timestamp":"2026-12-06 18:00:01.123456+0200","messageType":"Error","processImagePath":"/x/Demo.app/Demo","eventMessage":"Login failed"}"#;
        let read = look::log_line(line).unwrap_or_else(|| panic!("a line"));
        assert_eq!(
            (
                read.time.as_str(),
                read.level.as_str(),
                read.process.as_str(),
                read.message.as_str()
            ),
            ("18:00:01.123", "error", "Demo", "Login failed")
        );
        assert!(look::log_line(b"{\"count\": 3}").is_none());
        assert!(look::log_line(b"Filtering the log data").is_none());
    }

    const IPS_BODY: &str = r#"{
      "procPath": "/Users/me/Library/Developer/CoreSimulator/Devices/A1B2C3D4-0000-4000-8000-000000000001/data/Containers/Bundle/Application/X/Demo.app/Demo",
      "exception": {"type": "EXC_BREAKPOINT", "signal": "SIGTRAP"},
      "termination": {"indicator": "Trace/BPT trap: 5"},
      "asi": {"libswiftCore.dylib": ["Demo/List.swift:12: Fatal error: Index out of range"]},
      "faultingThread": 0,
      "threads": [{"frames": [
        {"imageIndex": 1, "symbol": "_assertionFailure", "symbolLocation": 40, "imageOffset": 1},
        {"imageIndex": 0, "symbol": "ListView.body.getter", "symbolLocation": 120, "imageOffset": 2},
        {"imageIndex": 1, "symbol": "swift_task", "symbolLocation": 8, "imageOffset": 3},
        {"imageIndex": 0, "imageOffset": 4096}
      ]}],
      "usedImages": [
        {"name": "Demo", "path": "/Users/me/Library/Developer/CoreSimulator/Devices/A1B2C3D4-0000-4000-8000-000000000001/data/Containers/Bundle/Application/X/Demo.app/Demo"},
        {"name": "libswiftCore.dylib", "path": "/Library/Developer/CoreSimulator/Volumes/iOS/usr/lib/swift/libswiftCore.dylib"}
      ]
    }"#;

    #[test]
    fn reads_a_crash_of_an_app_on_the_device_only() {
        let header = r#"{"app_name":"Demo","timestamp":"2026-12-06 18:00:01.00 +0000","bundleID":"com.example.demo","bug_type":"309"}"#;
        let ips = format!("{header}\n{}", IPS_BODY.replace('\n', " "));
        let crash =
            look::crash("Demo-1.ips", ips.as_bytes(), &id()).unwrap_or_else(|| panic!("a crash"));
        assert_eq!(crash.app, "Demo");
        assert_eq!(crash.bundle.as_deref(), Some("com.example.demo"));
        assert_eq!(crash.exception, "EXC_BREAKPOINT (SIGTRAP)");
        assert_eq!(
            crash.reason.as_deref(),
            Some("Trace/BPT trap: 5; Demo/List.swift:12: Fatal error: Index out of range")
        );
        assert_eq!(
            crash.frames,
            [
                "libswiftCore.dylib _assertionFailure + 40",
                "Demo ListView.body.getter + 120",
                "Demo +0x1000"
            ]
        );
        // Another device's app, or a system process, is not this one's.
        let other = ips.replace(
            "A1B2C3D4-0000-4000-8000-000000000001/data",
            "A1B2C3D4-0000-4000-8000-000000000009/data",
        );
        assert!(look::crash("x.ips", other.as_bytes(), &id()).is_none());
        let system = format!(
            "{header}\n{{\"procPath\": \"/Devices/{}/x/SpringBoard\"}}",
            super::ID
        );
        assert!(look::crash("x.ips", system.as_bytes(), &id()).is_none());
        assert!(look::crash("x.ips", b"not json", &id()).is_none());
    }

    #[test]
    fn reads_the_tree_with_depths() {
        let json = br#"[{"type": "Application", "AXLabel": "Demo", "frame": {"x": 0, "y": 0, "width": 402, "height": 874},
          "children": [
            {"type": "Button", "AXLabel": "Sign in", "AXUniqueId": "signIn", "enabled": false, "frame": {"x": 20, "y": 700, "width": 362, "height": 50}, "children": []},
            {"role": "AXGroup", "frame": {"x": 0, "y": 0, "width": 10, "height": 10}, "children": [
              {"type": "StaticText", "AXLabel": "Hi", "AXValue": "v", "frame": {"x": 1, "y": 2, "width": 3, "height": 4}}
            ]}
          ]}]"#;
        let tree = look::tree(json).unwrap_or_else(|| panic!("a tree"));
        assert_eq!(tree.points, (402.0, 874.0));
        let shown: Vec<String> = tree
            .elements
            .iter()
            .map(|e| format!("{} {} {} {} {}", e.depth, e.kind, e.label, e.id, e.enabled))
            .collect();
        assert_eq!(
            shown,
            [
                "0 Application Demo  true",
                "1 Button Sign in signIn false",
                "1 AXGroup   true",
                "2 StaticText Hi  true"
            ]
        );
        assert!(look::tree(b"[]").is_none());
    }

    #[test]
    fn a_password_field_reads_as_one_whichever_field_names_it_and_masked() {
        let json = br#"[{"type": "Application", "frame": {"x": 0, "y": 0, "width": 10, "height": 10}, "children": [
            {"role": "AXTextField", "subrole": "AXSecureTextField", "AXValue": "hunter2", "frame": {"x": 0, "y": 0, "width": 1, "height": 1}},
            {"type": "Other", "role_description": "Secure Text Field", "AXValue": "x", "frame": {"x": 0, "y": 0, "width": 1, "height": 1}},
            {"type": "TextField", "AXValue": "\u2022\u2022\u2022", "frame": {"x": 0, "y": 0, "width": 1, "height": 1}},
            {"type": "TextField", "AXValue": "me@x.y", "frame": {"x": 0, "y": 0, "width": 1, "height": 1}}
        ]}]"#;
        let tree = look::tree(json).unwrap_or_else(|| panic!("a tree"));
        let shown: Vec<String> = tree.elements[1..]
            .iter()
            .map(|e| format!("{} {}", e.kind, e.value))
            .collect();
        assert_eq!(
            shown,
            [
                "SecureTextField (password, filled)",
                "SecureTextField (password, filled)",
                "TextField (password, filled)",
                "TextField me@x.y"
            ]
        );
    }

    #[test]
    fn settings_command_lines() {
        let line = |s: SimSetting| look::setting(&id(), &s).join(" ");
        let udid = super::ID;
        assert_eq!(
            line(SimSetting::Location {
                latitude: 50.45,
                longitude: -30.5
            }),
            format!("simctl location {udid} set 50.45,-30.5")
        );
        assert_eq!(
            line(SimSetting::ClearLocation),
            format!("simctl location {udid} clear")
        );
        assert_eq!(
            line(SimSetting::Appearance { dark: true }),
            format!("simctl ui {udid} appearance dark")
        );
        assert_eq!(
            line(SimSetting::TextSize {
                size: SimTextSize::AccessibilityExtraLarge
            }),
            format!("simctl ui {udid} content_size accessibility-extra-large")
        );
        assert!(line(SimSetting::StatusBar { clean: true }).contains("override --time 9:41"));
        assert_eq!(
            line(SimSetting::StatusBar { clean: false }),
            format!("simctl status_bar {udid} clear")
        );
        assert_eq!(
            line(SimSetting::Privacy {
                action: SimPrivacyAction::Grant,
                service: SimPrivacyService::LocationAlways,
                bundle: "com.example.demo".into()
            }),
            format!("simctl privacy {udid} grant location-always com.example.demo")
        );
        assert_eq!(
            line(SimSetting::OpenUrl {
                url: "demo://item/1".into()
            }),
            format!("simctl openurl {udid} demo://item/1")
        );
        assert_eq!(
            line(SimSetting::Push {
                bundle: "com.example.demo".into(),
                payload: "{}".into()
            }),
            format!("simctl push {udid} com.example.demo -")
        );
    }

    #[tokio::test]
    async fn an_endless_line_is_cut_and_the_next_still_reads() {
        let long = vec![b'x'; crate::MAX_LINE * 3];
        let input = [long.as_slice(), b"\nnext\n"].concat();
        let mut reader = tokio::io::BufReader::with_capacity(1024, input.as_slice());
        let mut line = Vec::new();
        let read = crate::capped_line(&mut reader, &mut line)
            .await
            .unwrap_or_default();
        assert_eq!(
            (read, line.len()),
            (crate::MAX_LINE * 3 + 1, crate::MAX_LINE)
        );
        line.clear();
        crate::capped_line(&mut reader, &mut line)
            .await
            .unwrap_or_default();
        assert_eq!(line, b"next\n");
        line.clear();
        assert_eq!(
            crate::capped_line(&mut reader, &mut line).await.ok(),
            Some(0)
        );
    }

    #[test]
    fn reads_only_recent_plain_report_files() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let header = r#"{"app_name":"Demo","timestamp":"t","bundleID":"com.example.demo"}"#;
        let ips = format!("{header}\n{}", IPS_BODY.replace('\n', " "));
        std::fs::write(dir.path().join("Demo-1.ips"), &ips).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(dir.path().join("Demo-1.txt"), &ips).unwrap_or_else(|e| panic!("{e}"));
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.path().join("Demo-1.ips"), dir.path().join("Link.ips"))
            .unwrap_or_else(|e| panic!("{e}"));
        let found = crate::crashes_in(dir.path(), &id(), std::time::Duration::from_secs(60));
        let ids: Vec<&str> = found.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["Demo-1.ips"]);
        let none = crate::crashes_in(
            &dir.path().join("missing"),
            &id(),
            std::time::Duration::from_secs(60),
        );
        assert!(none.is_empty());
    }
}

/// A held finger: down answers a token, moves and up carry it, a second
/// down lifts the first finger, and a move with none down is refused.
#[cfg(unix)]
#[tokio::test]
async fn a_held_finger_moves_with_its_token_and_is_always_lifted() {
    use std::os::unix::fs::PermissionsExt as _;

    use ovra_services::protocol::ErrorCode;
    use ovra_services::protocol::simulator::TouchPhase;

    use super::serve::Serves;
    use super::touch::Touches;
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let axe = dir.path().join("axe");
    let log = dir.path().join("lines");
    let ok = r#"{"didError":false,"data":{"result":{}}}"#;
    let shown =
        r#"{"didError":false,"data":{"result":{"activeScreen":{"id":1,"uuid":"E2EF-55"}}}}"#;
    let down = r#"{"didError":false,"data":{"result":{"token":"AB-12"}}}"#;
    let body = format!(
        "#!/bin/sh\necho '{{\"didError\":false,\"data\":{{\"result\":{{\"ready\":true}}}}}}'\nwhile read -r line; do echo \"$line\" >> '{}'; case \"$line\" in displays*) echo '{shown}';; *--contact-token*) echo '{ok}';; *--down*) echo '{down}';; *) echo '{ok}';; esac; done\n",
        log.display()
    );
    std::fs::write(&axe, body).unwrap_or_else(|e| panic!("{e}"));
    std::fs::set_permissions(&axe, std::fs::Permissions::from_mode(0o755))
        .unwrap_or_else(|e| panic!("{e}"));
    let serves = std::sync::Arc::new(Serves::default());
    let (touches, phone) = (
        Touches::with_idle(std::time::Duration::from_millis(300)),
        id(),
    );
    let size = (400.0, 800.0);
    let step = |phase, y| touches.touch(&serves, &axe, &phone, phase, (5_000, y), size);
    let moved = step(TouchPhase::Move, 0).await.map_err(|e| e.code);
    assert_eq!(moved, Err(ErrorCode::Conflict));
    for (phase, y) in [
        (TouchPhase::Down, 10_000),
        (TouchPhase::Move, 5_000),
        (TouchPhase::Down, 5_000),
        (TouchPhase::Up, 0),
        (TouchPhase::Up, 0),
    ] {
        step(phase, y).await.unwrap_or_else(|e| panic!("{e}"));
    }
    let lines = std::fs::read_to_string(&log).unwrap_or_default();
    let selected = "--input-mode selected --screen-id 1 --screen-uuid E2EF-55";
    assert_eq!(
        lines.lines().collect::<Vec<_>>(),
        [
            "displays".to_owned(),
            format!("touch -x 200.0 -y 800.0 --down {selected}"),
            format!("touch -x 200.0 -y 400.0 --down --contact-token AB-12 {selected}"),
            format!("touch -x 200.0 -y 400.0 --up --contact-token AB-12 {selected}"),
            format!("touch -x 200.0 -y 400.0 --down {selected}"),
            format!("touch -x 200.0 -y 0.0 --up --contact-token AB-12 {selected}"),
        ]
    );
    // A finger the page never lifts is lifted once no step comes.
    step(TouchPhase::Down, 2_000)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let lifted = format!("touch -x 200.0 -y 160.0 --up --contact-token AB-12 {selected}");
    for _ in 0..100 {
        if std::fs::read_to_string(&log)
            .unwrap_or_default()
            .contains(&lifted)
        {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("not lifted");
}

/// AXe stopped input because its screen view was not ready: the stop is
/// cleared and the step goes again once; a down that is stopped twice
/// says so, a move goes on as a new finger with the new token, an up has
/// nothing left to lift.
#[cfg(unix)]
#[tokio::test]
async fn a_touch_stopped_after_a_boot_goes_again_once() {
    use std::os::unix::fs::PermissionsExt as _;

    use ovra_services::protocol::ErrorCode;
    use ovra_services::protocol::simulator::TouchPhase;

    use super::serve::Serves;
    use super::touch::Touches;
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let hid = std::env::temp_dir().join(format!("axe-hid-retry-{}", std::process::id()));
    std::fs::create_dir_all(&hid).unwrap_or_else(|e| panic!("{e}"));
    let phone = id();
    let record = serde_json::json!({
        "simulatorUDID": phone.as_str(),
        "reason": "uncertainInputCleanup",
        "diagnostic": "interrupted(reason: FBSimulatorControl.FBSimulatorHIDInterruption.observationUnavailable(\"Native observation feed is stale or not initialized; staleSources=display\"), cleanup: FBSimulatorControl.FBSimulatorHIDCleanupOutcome.notNeeded)",
    });
    std::fs::write(dir.path().join("record"), record.to_string()).unwrap_or_else(|e| panic!("{e}"));
    let (axe, log, stops) = (
        dir.path().join("axe"),
        dir.path().join("lines"),
        dir.path().join("stops"),
    );
    let stop = |n: u8| std::fs::write(&stops, n.to_string()).unwrap_or_else(|e| panic!("{e}"));
    stop(0);
    let quarantine = hid.join("q-v3.sock.quarantine.json");
    let body = format!(
        r#"#!/bin/sh
echo '{{"didError":false,"data":{{"result":{{"ready":true}}}}}}'
d=0
while read -r line; do
  echo "$line" >> '{log}'
  n=$(cat '{stops}')
  case "$line" in
    touch*) if [ "$n" -gt 0 ]; then
        echo $((n-1)) > '{stops}'
        cp '{record}' '{quarantine}'
        echo '{{"didError":true,"error":{{"code":"quarantined","message":"Device input is quarantined; nothing was sent. Check the simulator, then delete {quarantine} to allow input again."}}}}'
        continue
      fi;;
  esac
  case "$line" in
    displays*) echo '{{"didError":false,"data":{{"result":{{"activeScreen":{{"id":1,"uuid":"E2EF-55"}}}}}}}}';;
    *--contact-token*) echo '{{"didError":false,"data":{{"result":{{}}}}}}';;
    *--down*) d=$((d+1)); echo "{{\"didError\":false,\"data\":{{\"result\":{{\"token\":\"AB-$d\"}}}}}}";;
    *) echo '{{"didError":false,"data":{{"result":{{}}}}}}';;
  esac
done
"#,
        log = log.display(),
        stops = stops.display(),
        record = dir.path().join("record").display(),
        quarantine = quarantine.display(),
    );
    std::fs::write(&axe, body).unwrap_or_else(|e| panic!("{e}"));
    std::fs::set_permissions(&axe, std::fs::Permissions::from_mode(0o755))
        .unwrap_or_else(|e| panic!("{e}"));
    let serves = std::sync::Arc::new(Serves::default());
    let touches = Touches::with_idle(std::time::Duration::from_secs(60));
    let size = (400.0, 800.0);
    let step = |phase, y| touches.touch(&serves, &axe, &phone, phase, (5_000, y), size);
    let code = |r: ovra_services::Result<()>| r.map_err(|e| e.code);
    // A down stopped once goes again; a move stopped once goes on as a new
    // finger, whose token the next move carries; an up stopped is done.
    stop(1);
    assert_eq!(code(step(TouchPhase::Down, 0).await), Ok(()));
    stop(1);
    assert_eq!(code(step(TouchPhase::Move, 1_000).await), Ok(()));
    assert_eq!(code(step(TouchPhase::Move, 2_000).await), Ok(()));
    stop(1);
    assert_eq!(code(step(TouchPhase::Up, 2_000).await), Ok(()));
    let none = code(step(TouchPhase::Move, 2_000).await);
    assert_eq!(none, Err(ErrorCode::Conflict));
    // Stopped twice: one retry, then the person is told to touch again.
    stop(2);
    assert_eq!(
        code(step(TouchPhase::Down, 0).await),
        Err(ErrorCode::Conflict)
    );
    assert_eq!(code(step(TouchPhase::Down, 0).await), Ok(()));
    stop(2);
    let moved = code(step(TouchPhase::Move, 1_000).await);
    assert_eq!(moved, Err(ErrorCode::Conflict));
    let none = code(step(TouchPhase::Move, 2_000).await);
    assert_eq!(none, Err(ErrorCode::Conflict));
    assert!(!quarantine.exists());
    let lines = std::fs::read_to_string(&log).unwrap_or_default();
    let s = "--input-mode selected --screen-id 1 --screen-uuid E2EF-55";
    assert_eq!(
        lines.lines().collect::<Vec<_>>(),
        [
            "displays".to_owned(),
            format!("touch -x 200.0 -y 0.0 --down {s}"),
            format!("touch -x 200.0 -y 0.0 --down {s}"),
            format!("touch -x 200.0 -y 80.0 --down --contact-token AB-1 {s}"),
            format!("touch -x 200.0 -y 80.0 --down {s}"),
            format!("touch -x 200.0 -y 160.0 --down --contact-token AB-2 {s}"),
            format!("touch -x 200.0 -y 160.0 --up --contact-token AB-2 {s}"),
            format!("touch -x 200.0 -y 0.0 --down {s}"),
            format!("touch -x 200.0 -y 0.0 --down {s}"),
            format!("touch -x 200.0 -y 0.0 --down {s}"),
            format!("touch -x 200.0 -y 80.0 --down --contact-token AB-3 {s}"),
            format!("touch -x 200.0 -y 80.0 --down {s}"),
        ]
    );
    let _ = std::fs::remove_dir_all(&hid);
}

#[test]
fn axe_tokens_and_screens_are_plain_words() {
    use serde_json::json;

    use super::touch::{screen, token};
    assert_eq!(
        token(&json!({"token": "FF95-3B1E"})).as_deref(),
        Some("FF95-3B1E")
    );
    assert_eq!(token(&json!({"token": "x' --udid y"})), None);
    assert_eq!(token(&json!({"token": "--add"})), None);
    let shown = json!({"activeScreen": {"id": 1, "uuid": "E2EF855B-CFEA"}});
    assert_eq!(screen(&shown), Some((1, "E2EF855B-CFEA".to_owned())));
    assert_eq!(screen(&json!({})), None);
    let sized = json!({"activeScreen": {"id": 1, "width": 393, "height": 852, "scale": 3}});
    assert_eq!(super::touch::points(&sized), Some((393.0, 852.0)));
    assert_eq!(
        super::touch::points(&json!({"activeScreen": {"width": 0}})),
        None
    );
}

mod profile {
    use std::path::Path;
    use std::time::{Duration, Instant};

    use ovra_services::protocol::simulator::SimProfileKind;

    use super::id;
    use crate::profile;

    fn later() -> Instant {
        Instant::now() + Duration::from_secs(60)
    }

    #[test]
    fn the_app_is_found_by_its_bundle_in_launchctl() {
        let listed = "PID\tStatus\tLabel\n\
            -\t0\tUIKitApplication:com.example.demo.widget[1a2b][rb-legacy]\n\
            4242\t0\tUIKitApplication:com.example.demo[9f3c][rb-legacy]\n\
            77\t0\tcom.apple.springboard\n";
        assert_eq!(profile::pid(listed, "com.example.demo"), Some(4242));
        assert_eq!(profile::pid(listed, "com.example"), None);
        assert_eq!(
            profile::pid(listed, "com.example.demo.widget"),
            None,
            "not running"
        );
    }

    #[test]
    fn only_a_program_inside_the_apps_container_is_recorded() {
        let container = format!(
            "/Users/me/Library/Developer/CoreSimulator/Devices/{}/data/Containers/Bundle/Application/AB12/Demo.app\n",
            id().as_str()
        );
        let app = format!("{}/Demo\n", container.trim());
        assert!(profile::in_container(&app, &container));
        assert!(!profile::in_container("/usr/libexec/sshd\n", &container));
        let elsewhere = format!("/tmp/x{}", app.trim());
        assert!(!profile::in_container(&elsewhere, &container), "anchored");
        assert!(
            !profile::in_container(container.trim(), &container),
            "inside, not it"
        );
        let up = format!("{}/../Other.app/Other", container.trim());
        assert!(!profile::in_container(&up, &container));
        assert!(!profile::in_container(&app, "/Applications/Demo.app"));
    }

    #[test]
    fn recording_and_export_command_lines() {
        let record = profile::record(
            &id(),
            SimProfileKind::Time,
            4242,
            10,
            Path::new("/tmp/x/recording.trace"),
        );
        assert_eq!(
            record[..9],
            [
                "xctrace",
                "record",
                "--template",
                "Time Profiler",
                "--device",
                id().as_str(),
                "--attach",
                "4242",
                "--time-limit"
            ]
        );
        assert_eq!(
            record[9..],
            ["10s", "--output", "/tmp/x/recording.trace", "--no-prompt"]
        );
        let table = profile::table(Path::new("/t.trace"), "leaks", Path::new("/o.xml"));
        assert_eq!(
            table[5],
            "/trace-toc/run[@number=\"1\"]/data/table[@schema=\"leaks\"]"
        );
    }

    #[test]
    fn only_plain_schema_names_of_the_first_run_are_read() {
        let toc = br#"<?xml version="1.0"?>
<trace-toc><run number="1"><data>
  <table schema="time-profile"/>
  <table schema="time-sample"/>
  <table schema="time-profile"/>
  <table schema="leaks&quot;] | //x[&quot;"/>
</data></run><run number="2"><data><table schema="other"/></data></run></trace-toc>"#;
        let all = profile::schemas(toc);
        assert_eq!(all, ["time-profile", "time-sample"]);
        assert_eq!(
            profile::wanted(SimProfileKind::Time, all.clone()),
            ["time-profile"]
        );
        assert_eq!(profile::wanted(SimProfileKind::Leaks, all).len(), 2);
    }

    /// Time Profiler's export as xctrace writes it: each value once with an
    /// id, then by ref; stacks innermost first.
    const SAMPLES: &str = r#"<?xml version="1.0"?>
<trace-query-result><node xpath='//x'><schema name="time-profile"/>
<row><sample-time id="1" fmt="00:00.001">1000000</sample-time><thread id="2" fmt="Main Thread"><tid id="3" fmt="0x1">1</tid></thread><weight id="4" fmt="1.00 ms">1000000</weight><backtrace id="5"><frame id="6" name="-[LoginView layout]" addr="0x10"><binary id="7" name="Demo"/></frame><frame id="8" name="main" addr="0x20"><binary ref="7"/></frame></backtrace></row>
<row><sample-time id="9" fmt="00:00.002">2000000</sample-time><thread ref="2"/><weight ref="4"/><backtrace ref="5"/></row>
<row><sample-time id="10" fmt="00:00.003">3000000</sample-time><thread ref="2"/><weight id="11" fmt="2.00 ms">2000000</weight><backtrace id="12"><frame ref="8"/></backtrace></row>
<row><sample-time id="13" fmt="00:00.004">4000000</sample-time><thread ref="2"/><weight ref="11"/><backtrace id="14"><frame id="15" name="-[LoginView layout]" addr="0x14"><binary ref="7"/></frame><frame ref="8"/></backtrace></row>
</node></trace-query-result>"#;

    #[test]
    fn time_sums_each_function_once_a_sample() {
        let (hot, total) =
            profile::hot(SAMPLES.as_bytes(), later()).unwrap_or_else(|e| panic!("{e}"));
        assert!((total - 6.0).abs() < 1e-9, "{total}");
        let rows: Vec<(String, String, f64, f64)> = hot
            .into_iter()
            .map(|h| (h.name, h.binary, h.self_ms, h.total_ms))
            .collect();
        assert_eq!(
            rows,
            [
                (
                    "-[LoginView layout]".to_owned(),
                    "Demo".to_owned(),
                    4.0,
                    4.0
                ),
                ("main".to_owned(), "Demo".to_owned(), 2.0, 6.0),
            ]
        );
    }

    #[test]
    fn other_tables_answer_their_first_rows() {
        let leaks = r#"<trace-query-result><node><schema name="leaks"/>
<row><leaked-object id="1" fmt="Session">0x6000</leaked-object><size id="2" fmt="64 Bytes">64</size><sentinel/></row>
<row><leaked-object ref="1"/><size ref="2"/></row>
<row><leaked-object id="3" fmt="Token &amp; key">0x7000</leaked-object><size>32</size><note>a &amp; b &lt; &#x63;</note></row>
</node></trace-query-result>"#;
        let table =
            profile::summary("leaks", leaks.as_bytes(), later()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(table.rows, 3);
        assert_eq!(
            table.first,
            [
                "leaked-object: Session; size: 64 Bytes",
                "leaked-object: Session; size: 64 Bytes",
                "leaked-object: Token & key; size: 32; note: a & b < c",
            ]
        );
        assert!(profile::summary("x", "<row><a></b></row>".as_bytes(), later()).is_err());
        let long = format!("<row><note>{}</note></row>", "x".repeat(5000));
        let table =
            profile::summary("x", long.as_bytes(), later()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            table.first[0].len(),
            "note: ".len() + 300,
            "values are capped"
        );
        let past = Instant::now() - Duration::from_secs(1);
        let many = "<row><a>1</a></row>".repeat(5000);
        assert!(
            profile::summary("x", many.as_bytes(), past).is_err(),
            "gives up on time"
        );
    }

    #[test]
    fn a_tagged_backtrace_keeps_its_stack_when_referred_to() {
        let tagged = r#"<trace-query-result><node>
<row><weight id="1" fmt="1.00 ms">1000000</weight><tagged-backtrace id="2" fmt="x"><backtrace id="3"><frame id="4" name="work"><binary id="5" name="Demo"/></frame></backtrace></tagged-backtrace></row>
<row><weight ref="1"/><tagged-backtrace ref="2"/></row>
</node></trace-query-result>"#;
        let (hot, total) =
            profile::hot(tagged.as_bytes(), later()).unwrap_or_else(|e| panic!("{e}"));
        assert!((total - 2.0).abs() < 1e-9);
        assert_eq!(hot.len(), 1);
        assert!((hot[0].self_ms - 2.0).abs() < 1e-9, "{hot:?}");
    }

    #[test]
    fn a_deep_stack_keeps_its_innermost_frames() {
        let frames: String = (0..2000)
            .map(|i| format!("<frame id=\"f{i}\" name=\"fn{i}\"/>"))
            .collect();
        let deep = format!(
            "<row><weight>1000000</weight><backtrace id=\"b\">{frames}</backtrace></row><row><weight>1000000</weight><backtrace ref=\"b\"/></row>"
        );
        let (hot, _) = profile::hot(deep.as_bytes(), later()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(hot[0].name, "fn0");
        assert!((hot[0].self_ms - 2.0).abs() < 1e-9);
        let mut depths = Vec::new();
        profile::rows(deep.as_bytes(), later(), |row| depths.push(row.stack.len()))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(depths, [512, 512]);
    }

    #[test]
    fn an_export_over_the_limit_is_not_read() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = dir.path().join("t.xml");
        std::fs::write(&path, "<row><a>1</a></row>").unwrap_or_else(|e| panic!("{e}"));
        let read = crate::read_export(&path, SimProfileKind::Leaks, "a", 8, later());
        assert!(read.is_err_and(|e| e.contains("too big")));
        let read = crate::read_export(&path, SimProfileKind::Leaks, "a", 1 << 10, later());
        assert!(read.is_ok());
    }
}

/// AXe's input stop after a boot (its screen view not ready, nothing
/// held) is cleared; any other stop, or one for another device or outside
/// AXe's folder, stays.
#[test]
fn only_axes_stop_that_held_nothing_is_cleared() {
    use super::touch::clear_stale_stop;
    let tmp = std::env::temp_dir().join(format!("axe-hid-test-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap_or_else(|e| panic!("{e}"));
    let phone = id();
    let record = |name: &str, udid: &str, cleanup: &str| {
        let path = tmp.join(name);
        let body = serde_json::json!({
            "simulatorUDID": udid,
            "reason": "uncertainInputCleanup",
            "diagnostic": format!("interrupted(reason: FBSimulatorControl.FBSimulatorHIDInterruption.observationUnavailable(\"Native observation feed is stale or not initialized; staleSources=display; generation=0\"), cleanup: FBSimulatorControl.FBSimulatorHIDCleanupOutcome.{cleanup})"),
        });
        std::fs::write(&path, body.to_string()).unwrap_or_else(|e| panic!("{e}"));
        let said = format!(
            "Device input is quarantined; nothing was sent. Check the simulator, then delete {} to allow input again.",
            path.display()
        );
        (path, said)
    };
    let (stale, said) = record("a-v3.sock.quarantine.json", phone.as_str(), "notNeeded");
    assert!(clear_stale_stop(&said, &phone));
    assert!(!stale.exists());
    let (held, said) = record("b-v3.sock.quarantine.json", phone.as_str(), "failed");
    assert!(!clear_stale_stop(&said, &phone));
    assert!(held.exists());
    let (other, said) = record("c-v3.sock.quarantine.json", "0000-OTHER", "notNeeded");
    assert!(!clear_stale_stop(&said, &phone));
    assert!(other.exists());
    let (named, said) = record("d.json", phone.as_str(), "notNeeded");
    assert!(!clear_stale_stop(&said, &phone));
    assert!(named.exists());
    // A link named like AXe's record to a file elsewhere is not followed.
    #[cfg(unix)]
    {
        let away = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let (target, said) = record("e-v3.sock.quarantine.json", phone.as_str(), "notNeeded");
        let moved = away.path().join("e-v3.sock.quarantine.json");
        std::fs::rename(&target, &moved).unwrap_or_else(|e| panic!("{e}"));
        std::os::unix::fs::symlink(&moved, &target).unwrap_or_else(|e| panic!("{e}"));
        assert!(!clear_stale_stop(&said, &phone));
        assert!(moved.exists());
    }
    assert!(!clear_stale_stop("Device input is quarantined", &phone));
    let _ = std::fs::remove_dir_all(&tmp);
}

/// A JPEG of `width` by `height` as `axe stream-video --format raw` sends
/// it: its length, then the bytes, written by `printf`.
#[cfg(unix)]
fn raw_frame(width: u8, height: u8) -> String {
    let jpeg = [
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x4A, 0x46, // APP0, cut short
        0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, height, 0x00, width, 0x01, 0x01, 0x11, 0x00, 0xFF,
        0xD9,
    ];
    let mut bytes = u32::try_from(jpeg.len())
        .unwrap_or_else(|e| panic!("{e}"))
        .to_be_bytes()
        .to_vec();
    bytes.extend(jpeg);
    let octal: String = bytes.iter().map(|b| format!("\\{b:03o}")).collect();
    format!("printf '{octal}'")
}

#[test]
fn reads_a_jpegs_size_past_other_segments() {
    let jpeg = [
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x4A, 0x46, 0xFF, 0xFF, 0xC2, 0x00, 0x0B, 0x08, 0x0A,
        0x3E, 0x04, 0xB6, 0x01, 0x01, 0x11, 0x00,
    ];
    assert_eq!(super::stream::jpeg_size(&jpeg), Some((1206, 2622)));
    // A Huffman table (C4) is not a frame's start.
    let table = [0xFF, 0xD8, 0xFF, 0xC4, 0x00, 0x02, 0xFF, 0xD9];
    assert_eq!(super::stream::jpeg_size(&table), None);
    assert_eq!(super::stream::jpeg_size(b"\x89PNG"), None);
    assert_eq!(
        super::stream::jpeg_size(&[0xFF, 0xD8, 0xFF, 0xC0, 0x00]),
        None
    );
}

/// A fake `axe stream-video`: two frames, the second again (a still
/// screen), then nothing.
#[cfg(unix)]
#[tokio::test]
async fn a_stream_answers_the_frame_after_the_one_shown() {
    use std::os::unix::fs::PermissionsExt as _;

    use ovra_services::protocol::simulator::SimImage;
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let axe = dir.path().join("axe");
    let args = dir.path().join("args");
    let body = format!(
        "#!/bin/sh\necho \"$@\" > '{}'\n{}\n{}\n{}\nexec sleep 5\n",
        args.display(),
        raw_frame(9, 19),
        raw_frame(10, 20),
        raw_frame(10, 20)
    );
    std::fs::write(&axe, body).unwrap_or_else(|e| panic!("{e}"));
    std::fs::set_permissions(&axe, std::fs::Permissions::from_mode(0o755))
        .unwrap_or_else(|e| panic!("{e}"));
    let streams = super::stream::Streams::default();
    let first = streams.frame(Some(&axe), &id(), 0).await;
    let first = first.unwrap_or_else(|| panic!("no frame"));
    assert_eq!(first.mime, SimImage::Jpeg);
    assert!(first.seq >= 1);
    let second = streams.frame(Some(&axe), &id(), 1).await;
    let second = second.unwrap_or_else(|| panic!("no second frame"));
    assert_eq!((second.seq, second.width, second.height), (2, 10, 20));
    // The same picture again is no new frame: the wait ends with this one.
    let still = streams.frame(Some(&axe), &id(), 2).await.map(|f| f.seq);
    assert_eq!(still, Some(2));
    assert_eq!(
        std::fs::read_to_string(&args)
            .ok()
            .as_deref()
            .map(str::trim),
        Some(format!("stream-video --udid {ID} --format raw --fps 30").as_str())
    );
    streams.forget(&id());
}

/// A stream that ends without a frame is not started again for every
/// frame: the caller takes screenshots meanwhile.
#[cfg(unix)]
#[tokio::test]
async fn a_stream_that_sends_nothing_is_not_started_again() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let axe = dir.path().join("axe");
    let count = dir.path().join("count");
    let body = format!(
        "#!/bin/sh\necho x >> '{}'\necho 'unknown command' >&2\nexit 64\n",
        count.display()
    );
    std::fs::write(&axe, body).unwrap_or_else(|e| panic!("{e}"));
    std::fs::set_permissions(&axe, std::fs::Permissions::from_mode(0o755))
        .unwrap_or_else(|e| panic!("{e}"));
    let streams = super::stream::Streams::default();
    assert!(streams.frame(Some(&axe), &id(), 0).await.is_none());
    assert!(streams.frame(Some(&axe), &id(), 0).await.is_none());
    assert_eq!(
        std::fs::read_to_string(&count)
            .ok()
            .map(|c| c.lines().count()),
        Some(1)
    );
}

/// While the tab asks for frames, a key with no effect keeps AXe's input
/// warm through a serve of its own; it stops when the asks stop.
#[cfg(unix)]
#[tokio::test]
async fn a_shown_device_gets_a_warming_key_until_the_tab_stops_asking() {
    use std::os::unix::fs::PermissionsExt as _;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let axe = dir.path().join("axe");
    let lines = dir.path().join("lines");
    let body = format!(
        "#!/bin/sh\necho \"$@\" >> '{lines}'\necho '{{\"didError\":false,\"data\":{{\"result\":{{\"ready\":true}}}}}}'\nwhile read -r line; do echo \"$line\" >> '{lines}'; echo '{{\"didError\":false,\"data\":{{\"result\":{{}}}}}}'; done\n",
        lines = lines.display()
    );
    std::fs::write(&axe, body).unwrap_or_else(|e| panic!("{e}"));
    std::fs::set_permissions(&axe, std::fs::Permissions::from_mode(0o755))
        .unwrap_or_else(|e| panic!("{e}"));
    let serves = Arc::new(super::serve::Serves::default());
    let warm = super::warm::Warm::with_times(Duration::from_millis(5), Duration::from_millis(150));
    let read = || std::fs::read_to_string(&lines).unwrap_or_default();
    async fn until(what: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while !what() && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    }
    warm.keep(&serves, axe.clone(), &id());
    warm.keep(&serves, axe.clone(), &id());
    until(|| read().matches("key 115").count() >= 3).await;
    let said = read();
    assert_eq!(
        said.lines().next(),
        Some(format!("serve --udid {ID}").as_str())
    );
    assert!(said.lines().skip(1).all(|l| l == "key 115"), "{said}");
    assert_eq!(
        said.matches("serve").count(),
        1,
        "one loop, one serve: {said}"
    );
    until(|| !warm.keeps(&id())).await;
    assert!(!warm.keeps(&id()), "stops once the tab stops asking");
    serves.forget(&id());
}

/// Taps, held fingers and swipes become SimulatorKit touch messages in
/// 0..1 of the screen; keys and text stay with AXe.
#[test]
fn touches_become_steps_of_one_finger() {
    use std::time::Duration;

    use ovra_services::protocol::simulator::TouchPhase;

    use super::hid::{Step, steps};
    let step = |up, x, y, ms| Step {
        up,
        x,
        y,
        after: Duration::from_millis(ms),
    };
    assert_eq!(
        steps(&SimInput::Tap { x: 5000, y: 2500 }),
        Some(vec![step(false, 0.5, 0.25, 0), step(true, 0.5, 0.25, 40)])
    );
    let up = SimInput::Touch {
        phase: TouchPhase::Up,
        x: 10_000,
        y: 0,
    };
    assert_eq!(steps(&up), Some(vec![step(true, 1.0, 0.0, 0)]));
    let swipe = steps(&SimInput::Swipe {
        from_x: 5000,
        from_y: 8000,
        to_x: 5000,
        to_y: 2000,
    })
    .unwrap_or_default();
    assert_eq!(swipe.len(), 14);
    assert_eq!(swipe.first(), Some(&step(false, 0.5, 0.8, 0)));
    assert_eq!(swipe[6], step(false, 0.5, 0.5, 20));
    assert_eq!(swipe.last(), Some(&step(true, 0.5, 0.2, 0)));
    let typed = SimInput::Key {
        key: SimKey::Return,
        times: 1,
    };
    assert_eq!(steps(&typed), None);
}

/// Only AXe helpers written as Ovra writes them, and left to launchd by
/// an Ovra that quit, are ended at start.
#[test]
fn finds_only_ovras_left_behind_axe_helpers() {
    let ps = format!(
        "  101     1 /opt/homebrew/bin/axe serve --udid {ID}\n\
         \x20 102     1 /opt/homebrew/bin/axe stream-video --udid {ID} --format raw --fps 30\n\
         \x20 103   900 /opt/homebrew/bin/axe serve --udid {ID}\n\
         \x20 104     1 /opt/homebrew/bin/axe stream-video --udid {ID} --format mjpeg --fps 30\n\
         \x20 105     1 /opt/homebrew/bin/axe hid-broker --selected --udid {ID}\n\
         \x20 106     1 /usr/bin/python3 axe serve --udid {ID}\n\
         \x20 107     1 axe serve --udid {ID}\n"
    );
    assert_eq!(super::reap::left_behind(&ps), ["101", "102", "107"]);
}

/// A stream that stops sending (AXe hung) is ended, and the next frame
/// asked for starts a new one.
#[cfg(unix)]
#[tokio::test]
async fn a_silent_stream_is_ended_and_started_again() {
    use std::os::unix::fs::PermissionsExt as _;
    use std::time::{Duration, Instant};

    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let axe = dir.path().join("axe");
    let count = dir.path().join("count");
    let body = format!(
        "#!/bin/sh\necho x >> '{}'\n{}\nexec sleep 5\n",
        count.display(),
        raw_frame(9, 19)
    );
    std::fs::write(&axe, body).unwrap_or_else(|e| panic!("{e}"));
    std::fs::set_permissions(&axe, std::fs::Permissions::from_mode(0o755))
        .unwrap_or_else(|e| panic!("{e}"));
    let streams = super::stream::Streams::with_silent(Duration::from_millis(100));
    let started = || {
        std::fs::read_to_string(&count)
            .unwrap_or_default()
            .lines()
            .count()
    };
    assert!(streams.frame(Some(&axe), &id(), 0).await.is_some());
    let deadline = Instant::now() + Duration::from_secs(2);
    while started() < 2 && Instant::now() < deadline {
        // Each ask after the first frame waits for a newer one, then the
        // stream is found ended and a new one starts.
        let _ = streams.frame(Some(&axe), &id(), 1).await;
    }
    assert_eq!(started(), 2);
    streams.forget(&id());
}

/// A gesture's effect is told by a newer frame: none while the screen
/// stays, one once it changes.
#[cfg(unix)]
#[tokio::test]
async fn a_stream_tells_whether_the_screen_changed_since() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let axe = dir.path().join("axe");
    let go = dir.path().join("go");
    let body = format!(
        "#!/bin/sh\n{}\nwhile [ ! -e '{}' ]; do sleep 0.02; done\n{}\nexec sleep 5\n",
        raw_frame(9, 19),
        go.display(),
        raw_frame(10, 20)
    );
    std::fs::write(&axe, body).unwrap_or_else(|e| panic!("{e}"));
    std::fs::set_permissions(&axe, std::fs::Permissions::from_mode(0o755))
        .unwrap_or_else(|e| panic!("{e}"));
    let streams = super::stream::Streams::default();
    assert!(streams.frames(&id()).is_none(), "no stream yet");
    assert!(streams.frame(Some(&axe), &id(), 0).await.is_some());
    let seen = streams.frames(&id()).unwrap_or_else(|| panic!("no frames"));
    assert!(!seen.changed(std::time::Duration::from_millis(60)).await);
    let seen = streams.frames(&id()).unwrap_or_else(|| panic!("no frames"));
    std::fs::write(&go, "").unwrap_or_else(|e| panic!("{e}"));
    assert!(seen.changed(std::time::Duration::from_secs(2)).await);
    streams.forget(&id());
}

#[test]
fn a_simulators_size_is_read_from_du() {
    assert_eq!(
        crate::parse::du_bytes("2048\t/Users/a/x/data\n"),
        Some(2 << 20)
    );
    assert_eq!(crate::parse::du_bytes("du: no such file"), None);
    let device = DeviceId::parse("A1B2C3D4-0000-4000-8000-000000000001")
        .unwrap_or_else(|_| unreachable!("a UUID"));
    assert_eq!(
        crate::look::device_data(std::path::Path::new("/Users/a"), &device),
        std::path::Path::new(
            "/Users/a/Library/Developer/CoreSimulator/Devices/A1B2C3D4-0000-4000-8000-000000000001/data"
        )
    );
}

/// A 4 x 2 BGRA picture halves to 2 x 1 RGB, each pixel the mean of four,
/// and reads back as a JPEG of that size.
#[test]
fn a_screen_halves_to_rgb_and_a_jpeg() {
    let row = 4 * 4 + 8; // padded rows, as IOSurfaces have
    let mut bgra = vec![0u8; row * 2];
    for y in 0..2 {
        for x in 0..4 {
            let at = y * row + x * 4;
            // Left half blue-ish, right half red-ish.
            let (b, r) = if x < 2 { (200, 10) } else { (10, 200) };
            bgra[at..at + 4].copy_from_slice(&[b, 100, r, 255]);
        }
    }
    let (rgb, w, h) = super::fb::half_rgb(&bgra, 4, 2, row).unwrap_or_else(|| panic!("no half"));
    assert_eq!((w, h), (2, 1));
    assert_eq!(rgb, [10, 100, 200, 200, 100, 10]);
    assert_eq!(super::fb::half_rgb(&bgra, 4, 2, 8), None, "row too short");
    assert_eq!(
        super::fb::half_rgb(&bgra[..row], 4, 2, row),
        None,
        "too few bytes"
    );
    let jpeg = super::fb::jpeg(&rgb, w, h).unwrap_or_else(|| panic!("no jpeg"));
    assert_eq!(super::stream::jpeg_size(&jpeg), Some((2, 1)));
}

/// Frames straight from SimulatorKit come first and need no AXe; a grab
/// that ends without a frame leaves the device to AXe's stream.
#[tokio::test]
async fn frames_come_straight_from_simulatorkit_before_axe() {
    let jpeg = |w, h| {
        let rgb = vec![128u8; usize::from(w) * usize::from(h) * 3];
        super::fb::jpeg(&rgb, w, h).unwrap_or_else(|| panic!("no jpeg"))
    };
    let streams = super::stream::Streams::default();
    let fake = streams.grabber().fake();
    fake.then(Some(jpeg(4, 8)));
    let first = streams.frame(None, &id(), 0).await;
    let first = first.unwrap_or_else(|| panic!("no frame"));
    assert_eq!((first.width, first.height, first.seq), (4, 8, 1));
    fake.send(jpeg(6, 8));
    let next = streams
        .frame(None, &id(), 1)
        .await
        .map(|f| (f.width, f.seq));
    assert_eq!(next, Some((6, 2)));
    streams.forget(&id());

    // A grab with no frame: this ask gets none, later ones go to AXe
    // (none here), and no new grab starts.
    fake.then(None);
    fake.then(Some(jpeg(4, 8)));
    assert!(streams.frame(None, &id(), 0).await.is_none());
    assert!(streams.frame(None, &id(), 0).await.is_none());
    let started = fake.started.lock().map(|s| s.len()).unwrap_or(0);
    assert_eq!(
        started, 2,
        "the grab after forget, and the one that sent nothing"
    );
}

fn small_jpeg() -> Vec<u8> {
    super::fb::jpeg(&[128u8; 4 * 8 * 3], 4, 8).unwrap_or_else(|| panic!("no jpeg"))
}

/// A grab that sent frames and ended (the device went down) is started
/// again at the next ask; one that ended without a frame is tried again
/// after a while, or at once after the device was forgotten.
#[tokio::test(start_paused = true)]
async fn a_grab_that_ended_is_tried_again() {
    let streams = super::stream::Streams::default();
    let fake = streams.grabber().fake();
    fake.then(Some(small_jpeg()));
    assert!(streams.frame(None, &id(), 0).await.is_some());
    fake.end();
    wait::settle().await;
    fake.then(Some(small_jpeg()));
    let again = streams.frame(None, &id(), 0).await.map(|f| f.seq);
    assert_eq!(again, Some(1), "a new grab, from its first frame");

    fake.end();
    wait::settle().await;
    fake.then(None);
    fake.then(Some(small_jpeg()));
    assert!(streams.frame(None, &id(), 0).await.is_none());
    assert!(streams.frame(None, &id(), 0).await.is_none(), "AXe's turn");
    tokio::time::advance(std::time::Duration::from_secs(31)).await;
    assert!(streams.frame(None, &id(), 0).await.is_some(), "tried again");

    fake.end();
    wait::settle().await;
    fake.then(None);
    fake.then(Some(small_jpeg()));
    assert!(streams.frame(None, &id(), 0).await.is_none());
    streams.forget(&id());
    assert!(
        streams.frame(None, &id(), 0).await.is_some(),
        "forgotten: tried at once"
    );
    streams.forget(&id());
}

/// A grab nobody asks frames of for 3 s is stopped.
#[tokio::test(start_paused = true)]
async fn a_grab_no_frame_is_asked_of_stops() {
    use std::sync::atomic::Ordering;

    let streams = super::stream::Streams::default();
    let fake = streams.grabber().fake();
    fake.then(Some(small_jpeg()));
    assert!(streams.frame(None, &id(), 0).await.is_some());
    let stop = fake.stops.lock().ok().and_then(|s| s.first().cloned());
    let stop = stop.unwrap_or_else(|| panic!("no grab"));
    tokio::time::advance(std::time::Duration::from_secs(2)).await;
    assert!(!stop.load(Ordering::Relaxed));
    tokio::time::advance(std::time::Duration::from_secs(2)).await;
    wait::until("the grab stopped", || stop.load(Ordering::Relaxed)).await;
}
