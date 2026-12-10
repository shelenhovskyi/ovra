//! Builds the Swift helper (`swift/helper.swift`) on macOS with the Mac's
//! own `swiftc`; the crate embeds it. Anywhere else, or when the Mac's
//! SDK is older than macOS 26, the helper is empty and the computer
//! "cannot": a failed Swift build never fails Ovra's.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=swift/helper.swift");
    println!("cargo:rerun-if-env-changed=OVRA_NO_SWIFT");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap_or_default()).join("helper");
    let _ = std::fs::write(&out, b"");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if os != "macos" || std::env::var_os("OVRA_NO_SWIFT").is_some() {
        return;
    }
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH")
        .unwrap_or_default()
        .as_str()
    {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        _ => return,
    };
    let built = Command::new("xcrun")
        .args([
            "--sdk",
            "macosx",
            "swiftc",
            "-O",
            "-parse-as-library",
            "-target",
        ])
        .arg(format!("{arch}-apple-macos26.0"))
        .arg("swift/helper.swift")
        .arg("-o")
        .arg(&out)
        .output();
    match built {
        Ok(o) if o.status.success() => {}
        Ok(o) => {
            let _ = std::fs::write(&out, b"");
            let why = String::from_utf8_lossy(&o.stderr);
            let first = why.lines().find(|l| l.contains("error")).unwrap_or("");
            println!(
                "cargo:warning=no dictation or on-device model in this build: the Swift helper did not build ({first})"
            );
        }
        Err(e) => {
            println!(
                "cargo:warning=no dictation or on-device model in this build: xcrun did not run ({e})"
            );
        }
    }
}
