//! Which shell commands take a build place or a device place
//! (`docs/specs/computer-limits.md`, "Places and queues").

/// What one command needs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Needs {
    pub(crate) build: bool,
    pub(crate) device: bool,
    /// A simulator made or thrown away (`docs/specs/computer-limits.md`,
    /// "The project's simulators").
    pub(crate) change: Option<SimChange>,
}

/// A command that makes or throws away a simulator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SimChange {
    /// `simctl create`, `simctl clone`.
    Create,
    /// `simctl delete`, `simctl erase`: the person's sign-ins go with it.
    Delete,
}

impl Needs {
    pub(crate) fn any(self) -> bool {
        self.build || self.device
    }
}

/// What `command` needs, from every simple command in it.
pub(crate) fn of(command: &str) -> Needs {
    let mut needs = Needs::default();
    for part in command.split(['\n', ';', '|', '&', '(', ')']) {
        let one = simple(part);
        needs.build |= one.build;
        needs.device |= one.device;
        // A delete says more than a create in one command.
        needs.change = match (needs.change, one.change) {
            (Some(SimChange::Delete), _) | (_, Some(SimChange::Delete)) => Some(SimChange::Delete),
            (a, b) => a.or(b),
        };
    }
    needs
}

/// What one simple command needs: its program after variables and
/// wrappers, then its words.
fn simple(part: &str) -> Needs {
    let words: Vec<&str> = part
        .split_whitespace()
        .map(|w| w.trim_matches(['"', '\'']))
        .collect();
    let mut rest = words.as_slice();
    loop {
        match rest.first() {
            Some(w) if w.contains('=') && !w.starts_with('-') => rest = &rest[1..],
            Some(&("env" | "time" | "nice" | "exec" | "command" | "caffeinate" | "arch")) => {
                rest = &rest[1..];
            }
            // `arch -arm64 xcodebuild …`, `nice -n 5 …`.
            Some(w) if w.starts_with('-') && rest.len() > 1 => rest = &rest[1..],
            _ => break,
        }
    }
    let Some((program, args)) = rest.split_first() else {
        return Needs::default();
    };
    let program = program.rsplit('/').next().unwrap_or(program);
    let has = |word: &str| args.contains(&word);
    let first = args.iter().find(|a| !a.starts_with('-')).copied();
    match program {
        "xcrun" => match args.split_first() {
            Some((tool, args)) if *tool != "simctl" => {
                simple(&format!("{tool} {}", args.join(" ")))
            }
            Some((_, args)) => Needs {
                build: false,
                device: args.first() == Some(&"boot"),
                change: match args.first().copied() {
                    Some("create" | "clone") => Some(SimChange::Create),
                    // `delete unavailable` only clears simulators whose iOS
                    // is gone.
                    Some("delete") if args.get(1) != Some(&"unavailable") => {
                        Some(SimChange::Delete)
                    }
                    Some("erase") => Some(SimChange::Delete),
                    _ => None,
                },
            },
            None => Needs::default(),
        },
        "xcodebuild" => {
            let asks = [
                "-list",
                "-showsdks",
                "-version",
                "-showBuildSettings",
                "-showdestinations",
            ];
            if args.iter().any(|a| asks.contains(a)) {
                return Needs::default();
            }
            let tests = has("test") || has("test-without-building");
            let simulator = args
                .iter()
                .any(|a| a.contains("Simulator") || a.contains("simulator"));
            Needs {
                build: true,
                device: tests && simulator,
                change: None,
            }
        }
        "gradle" | "gradlew" => Needs {
            build: args.iter().any(|a| {
                let task = a.rsplit(':').next().unwrap_or(a);
                [
                    "assemble",
                    "build",
                    "test",
                    "bundle",
                    "install",
                    "connected",
                ]
                .iter()
                .any(|t| task.starts_with(t))
            }),
            device: false,
            change: None,
        },
        "swift" => Needs {
            build: matches!(first, Some("build" | "test")),
            device: false,
            change: None,
        },
        "cargo" => Needs {
            build: matches!(first, Some("build" | "test" | "nextest" | "b" | "t")),
            device: false,
            change: None,
        },
        "flutter" => Needs {
            build: matches!(first, Some("build" | "test" | "run")),
            device: first == Some("run"),
            change: None,
        },
        "pod" => Needs {
            build: first == Some("install"),
            device: false,
            change: None,
        },
        "emulator" => Needs {
            build: false,
            device: has("-avd") || args.iter().any(|a| a.starts_with('@')),
            change: None,
        },
        _ => Needs::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUILD: Needs = Needs {
        build: true,
        device: false,
        change: None,
    };
    const DEVICE: Needs = Needs {
        build: false,
        device: true,
        change: None,
    };
    const BOTH: Needs = Needs {
        build: true,
        device: true,
        change: None,
    };
    const NONE: Needs = Needs {
        build: false,
        device: false,
        change: None,
    };

    #[test]
    fn builds_and_boots_are_told_apart() {
        for (command, want) in [
            ("xcodebuild -scheme Equip build", BUILD),
            (
                "cd ios && xcodebuild -scheme Equip -destination 'platform=iOS Simulator,name=iPhone 17' test",
                BOTH,
            ),
            ("xcodebuild -list", NONE),
            ("xcodebuild -showBuildSettings -scheme X", NONE),
            ("set -o pipefail; xcodebuild build | xcbeautify", BUILD),
            ("env NSUnbufferedIO=YES /usr/bin/xcodebuild build", BUILD),
            ("arch -arm64 xcodebuild build", BUILD),
            ("xcrun simctl boot 'iPhone 17'", DEVICE),
            ("xcrun simctl list devices", NONE),
            ("xcrun xcodebuild -scheme A build", BUILD),
            ("./gradlew :app:assembleDebug", BUILD),
            ("./gradlew tasks", NONE),
            ("swift test --parallel", BUILD),
            ("swift package resolve", NONE),
            ("cargo nextest run -p ovra-core", BUILD),
            ("cargo fmt --check", NONE),
            ("RUSTFLAGS=-Dwarnings cargo build --release", BUILD),
            ("flutter run -d emulator-5554", BOTH),
            ("flutter pub get", NONE),
            ("pod install --repo-update", BUILD),
            ("emulator -avd Pixel_8", DEVICE),
            ("git status && ls", NONE),
            ("echo xcodebuild", NONE),
        ] {
            assert_eq!(of(command), want, "{command}");
        }
    }

    #[test]
    fn making_and_throwing_away_simulators_is_seen() {
        for (command, want) in [
            (
                "xcrun simctl create bug63964 'iPhone 17'",
                Some(SimChange::Create),
            ),
            ("xcrun simctl clone A1B2 copy", Some(SimChange::Create)),
            (
                "xcrun simctl shutdown A1B2 && xcrun simctl delete A1B2",
                Some(SimChange::Delete),
            ),
            (
                "ID=$(xcrun simctl create t 'iPhone 17'); xcrun simctl erase $ID",
                Some(SimChange::Delete),
            ),
            ("xcrun simctl delete unavailable", None),
            ("xcrun simctl shutdown A1B2", None),
            ("xcrun simctl boot A1B2", None),
        ] {
            assert_eq!(of(command).change, want, "{command}");
        }
    }
}
