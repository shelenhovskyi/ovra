//! Whether the computer runs on battery: `pmset -g batt` on macOS, the
//! power supplies in `/sys/class/power_supply` on Linux. Elsewhere (for
//! now Windows) it never says battery, so the battery limit never applies.

use ovra_core::services::PowerSource;

/// The real [`PowerSource`]. Each reading asks the system afresh; the
/// core reads it about once a minute.
#[derive(Debug, Default)]
pub struct SystemPowerSource;

impl PowerSource for SystemPowerSource {
    #[cfg(target_os = "macos")]
    fn on_battery(&self) -> bool {
        std::process::Command::new("/usr/bin/pmset")
            .args(["-g", "batt"])
            .output()
            .is_ok_and(|out| {
                out.status.success() && pmset_says_battery(&String::from_utf8_lossy(&out.stdout))
            })
    }

    #[cfg(target_os = "linux")]
    fn on_battery(&self) -> bool {
        supplies_say_battery(std::path::Path::new("/sys/class/power_supply"))
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    fn on_battery(&self) -> bool {
        false
    }
}

/// `pmset -g batt` starts with "Now drawing from 'Battery Power'" or
/// "'AC Power'".
#[cfg(any(target_os = "macos", test))]
fn pmset_says_battery(out: &str) -> bool {
    out.lines()
        .next()
        .is_some_and(|line| line.contains("'Battery Power'"))
}

/// On battery when a battery is there and no adapter (mains or USB) is
/// online. A computer without a battery is never on one.
#[cfg(any(target_os = "linux", test))]
fn supplies_say_battery(dir: &std::path::Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    let read = |path: std::path::PathBuf| {
        std::fs::read_to_string(path)
            .map(|s| s.trim().to_owned())
            .unwrap_or_default()
    };
    let (mut battery, mut online) = (false, false);
    for entry in entries.flatten() {
        let path = entry.path();
        match read(path.join("type")).as_str() {
            // A peripheral's battery (a mouse's) says `scope` Device.
            "Battery" if read(path.join("scope")) != "Device" => battery = true,
            "Mains" | "USB" | "USB_C" | "USB_PD" | "USB_PD_DRP" => {
                online |= read(path.join("online")) == "1";
            }
            _ => {}
        }
    }
    battery && !online
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pmset_says_where_power_comes_from() {
        let battery = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t84%; discharging; 5:12 remaining present: true\n";
        let mains = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t100%; charged; 0:00 remaining present: true\n";
        assert!(pmset_says_battery(battery));
        assert!(!pmset_says_battery(mains));
        assert!(!pmset_says_battery(""));
    }

    fn supply(dir: &std::path::Path, name: &str, files: &[(&str, &str)]) {
        let path = dir.join(name);
        std::fs::create_dir_all(&path).unwrap_or_else(|e| panic!("{e}"));
        for (file, value) in files {
            std::fs::write(path.join(file), format!("{value}\n")).unwrap_or_else(|e| panic!("{e}"));
        }
    }

    #[test]
    fn a_battery_with_no_adapter_online_is_on_battery() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        // No supplies at all: a desktop.
        assert!(!supplies_say_battery(dir.path()));
        supply(
            dir.path(),
            "hid-mouse",
            &[("type", "Battery"), ("scope", "Device")],
        );
        assert!(!supplies_say_battery(dir.path()));
        supply(
            dir.path(),
            "BAT0",
            &[("type", "Battery"), ("status", "Discharging")],
        );
        assert!(supplies_say_battery(dir.path()));
        supply(dir.path(), "AC", &[("type", "Mains"), ("online", "0")]);
        assert!(supplies_say_battery(dir.path()));
        supply(
            dir.path(),
            "ucsi-source-psy-1",
            &[("type", "USB"), ("online", "1")],
        );
        assert!(!supplies_say_battery(dir.path()));
        assert!(!supplies_say_battery(&dir.path().join("missing")));
    }
}
