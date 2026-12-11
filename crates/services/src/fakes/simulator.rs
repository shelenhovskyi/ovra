use std::path::Path;
use std::sync::Mutex;

use crate::protocol::secrets::SecretValue;
use crate::protocol::simulator::{
    DeviceId, SavedAppData, SimCrash, SimDevice, SimElement, SimFound, SimHotFunction, SimInput,
    SimLogLine, SimLogQuery, SimLogs, SimProfile, SimProfileKind, SimProfileQuery, SimScreen,
    SimSetting, SimTable, SimTree,
};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::{BoxFuture, Result, Simulators};

use super::lock;

/// A 9 by 19 grey PNG, base64: the fake simulator's screen.
pub const FAKE_SCREEN: &str = "iVBORw0KGgoAAAANSUhEUgAAAAkAAAATCAIAAADNvrC6AAAAE0lEQVR4nGPQ0DHBhRhG5UakHABkAlrZylmbUgAAAABJRU5ErkJggg==";

/// A password typed: where, at which point, what.
pub type Typed = (DeviceId, (u16, u16), String);

/// What it finds is `found`; booting marks the device booted, inputs are
/// recorded, so are windows shown. The screen is [`FAKE_SCREEN`] for a booted device.
#[derive(Debug, Default)]
pub struct FakeSimulators {
    pub found: Mutex<SimFound>,
    pub inputs: Mutex<Vec<(DeviceId, SimInput)>>,
    pub windows: Mutex<Vec<DeviceId>>,
    /// Apps installed and launched, in order: `install <path>`, `launch <id>`.
    pub apps: Mutex<Vec<(DeviceId, String)>>,
    /// Passwords typed, with where: the fake's screen is a password field
    /// everywhere unless `no_password_field`.
    pub passwords: Mutex<Vec<Typed>>,
    pub no_password_field: Mutex<bool>,
    /// What `logs` answers, and the queries it was asked.
    pub logs: Mutex<Vec<SimLogLine>>,
    pub log_queries: Mutex<Vec<SimLogQuery>>,
    /// What `crashes` answers.
    pub crashes: Mutex<Vec<SimCrash>>,
    /// Settings changed, in order.
    pub settings: Mutex<Vec<(DeviceId, SimSetting)>>,
    /// Recordings made, in order.
    pub profiles: Mutex<Vec<(DeviceId, SimProfileQuery)>>,
    /// Where followed lines go in: a test sends them.
    pub follows: Mutex<Vec<(DeviceId, tokio::sync::mpsc::Sender<SimLogLine>)>>,
    /// What each simulator's data takes; others are unknown.
    pub sizes: Mutex<std::collections::HashMap<DeviceId, u64>>,
    /// Simulators erased, in order.
    pub erased: Mutex<Vec<DeviceId>>,
    /// The label of whatever element is at any point.
    pub label: Mutex<String>,
    /// Elements `tree` answers after its own, as a test adds them.
    pub more_elements: Mutex<Vec<SimElement>>,
    /// Each app's data, by device and bundle id.
    pub data: Mutex<std::collections::HashMap<(DeviceId, String), String>>,
    /// Copies of it, oldest first: the device, the copy, what it held.
    pub copies: Mutex<Vec<(DeviceId, SavedAppData, String)>>,
}

/// Drops all but the newest 3 copies of `bundle` on `device`.
fn prune(copies: &mut Vec<(DeviceId, SavedAppData, String)>, device: &DeviceId, bundle: &str) {
    let ours = |(d, c, _): &(DeviceId, SavedAppData, String)| d == device && c.bundle == bundle;
    let mut extra = copies.iter().filter(|c| ours(c)).count().saturating_sub(3);
    copies.retain(|c| {
        if extra > 0 && ours(c) {
            extra -= 1;
            false
        } else {
            true
        }
    });
}

impl FakeSimulators {
    /// A Mac with Xcode and AXe and one iPhone that is not running.
    pub fn mac() -> Self {
        let device = SimDevice {
            id: DeviceId::parse("A1B2C3D4-0000-4000-8000-000000000001")
                .unwrap_or_else(|_| unreachable!("a UUID")),
            name: "iPhone 16".into(),
            runtime: "iOS 18.2".into(),
            booted: false,
        };
        Self {
            found: Mutex::new(SimFound {
                available: true,
                touch: true,
                devices: vec![device],
                xcode_tools: true,
            }),
            inputs: Mutex::default(),
            windows: Mutex::default(),
            apps: Mutex::default(),
            passwords: Mutex::default(),
            no_password_field: Mutex::default(),
            logs: Mutex::new(vec![SimLogLine {
                time: "18:00:01.123".into(),
                level: "error".into(),
                process: "Demo".into(),
                message: "Login failed: 401".into(),
            }]),
            log_queries: Mutex::default(),
            crashes: Mutex::default(),
            settings: Mutex::default(),
            profiles: Mutex::default(),
            follows: Mutex::default(),
            sizes: Mutex::default(),
            erased: Mutex::default(),
            label: Mutex::default(),
            more_elements: Mutex::default(),
            data: Mutex::default(),
            copies: Mutex::default(),
        }
    }

    fn set_booted(&self, device: &DeviceId, booted: bool) -> Result<()> {
        let mut found = lock(&self.found);
        match found.devices.iter_mut().find(|d| &d.id == device) {
            Some(d) => {
                d.booted = booted;
                Ok(())
            }
            None => Err(ProtocolError::new(ErrorCode::NotFound, "no such simulator")),
        }
    }

    fn booted(&self, device: &DeviceId) -> Result<()> {
        let found = lock(&self.found);
        match found.devices.iter().find(|d| &d.id == device) {
            Some(d) if d.booted => Ok(()),
            Some(_) => Err(ProtocolError::new(
                ErrorCode::Conflict,
                "the simulator is not running",
            )),
            None => Err(ProtocolError::new(ErrorCode::NotFound, "no such simulator")),
        }
    }
}

impl Simulators for FakeSimulators {
    fn find(&self) -> BoxFuture<'_, Result<SimFound>> {
        let found = lock(&self.found).clone();
        Box::pin(async move { Ok(found) })
    }

    fn boot<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<()>> {
        let result = self.set_booted(device, true);
        Box::pin(async move { result })
    }

    fn shutdown<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<()>> {
        let result = self.set_booted(device, false);
        Box::pin(async move { result })
    }

    fn data_bytes<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<Option<u64>>> {
        let size = lock(&self.sizes).get(device).copied();
        Box::pin(async move { Ok(size) })
    }

    fn erase<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<()>> {
        lock(&self.erased).push(device.clone());
        lock(&self.sizes).remove(device);
        Box::pin(async { Ok(()) })
    }

    fn screen<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<SimScreen>> {
        let result = self.booted(device).map(|()| SimScreen {
            png: FAKE_SCREEN.into(),
            width: 9,
            height: 19,
        });
        Box::pin(async move { result })
    }

    fn window<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<()>> {
        let result = self
            .booted(device)
            .map(|()| lock(&self.windows).push(device.clone()));
        Box::pin(async move { result })
    }

    fn input<'a>(&'a self, device: &'a DeviceId, input: &'a SimInput) -> BoxFuture<'a, Result<()>> {
        let result = self.booted(device).map(|()| {
            lock(&self.inputs).push((device.clone(), input.clone()));
        });
        Box::pin(async move { result })
    }

    fn install_axe(&self) -> BoxFuture<'_, Result<()>> {
        lock(&self.found).touch = true;
        Box::pin(async { Ok(()) })
    }

    fn install<'a>(
        &'a self,
        device: &'a DeviceId,
        root: &'a Path,
        app: &'a Path,
    ) -> BoxFuture<'a, Result<()>> {
        let result = self.booted(device).map(|()| {
            let done = format!("install {}", root.join(app).display());
            lock(&self.apps).push((device.clone(), done));
        });
        Box::pin(async move { result })
    }

    fn launch<'a>(&'a self, device: &'a DeviceId, bundle: &'a str) -> BoxFuture<'a, Result<()>> {
        let result = self.booted(device).map(|()| {
            lock(&self.apps).push((device.clone(), format!("launch {bundle}")));
        });
        Box::pin(async move { result })
    }

    fn type_password<'a>(
        &'a self,
        device: &'a DeviceId,
        at: (u16, u16),
        value: &'a SecretValue,
    ) -> BoxFuture<'a, Result<()>> {
        let result = self.booted(device).and_then(|()| {
            if *lock(&self.no_password_field) {
                return Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    "no password field there",
                ));
            }
            let typed = (device.clone(), at, value.expose().to_owned());
            lock(&self.passwords).push(typed);
            Ok(())
        });
        Box::pin(async move { result })
    }

    fn logs<'a>(
        &'a self,
        device: &'a DeviceId,
        query: &'a SimLogQuery,
    ) -> BoxFuture<'a, Result<SimLogs>> {
        let result = self.booted(device).map(|()| {
            lock(&self.log_queries).push(query.clone());
            SimLogs {
                lines: lock(&self.logs).clone(),
                dropped: 0,
            }
        });
        Box::pin(async move { result })
    }

    fn crashes<'a>(&'a self, _: &'a DeviceId, _: u32) -> BoxFuture<'a, Result<Vec<SimCrash>>> {
        let crashes = lock(&self.crashes).clone();
        Box::pin(async move { Ok(crashes) })
    }

    /// A 300 by 600 point screen with a labelled button, a small unlabelled
    /// one and a cut-off text.
    fn tree<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<SimTree>> {
        let element = |kind: &str, label: &str, frame, depth| SimElement {
            kind: kind.into(),
            label: label.into(),
            value: String::new(),
            id: String::new(),
            frame,
            enabled: true,
            depth,
        };
        let result = self.booted(device).map(|()| SimTree {
            points: (300.0, 600.0),
            elements: vec![
                element("Application", "Demo", (0.0, 0.0, 300.0, 600.0), 0),
                element("Button", "Sign in", (100.0, 500.0, 100.0, 50.0), 1),
                element("Button", "", (10.0, 10.0, 20.0, 20.0), 1),
                element(
                    "StaticText",
                    "Welcome back to the…",
                    (10.0, 100.0, 280.0, 20.0),
                    1,
                ),
            ]
            .into_iter()
            .chain(lock(&self.more_elements).iter().cloned())
            .collect(),
        });
        Box::pin(async move { result })
    }

    fn label_at<'a>(
        &'a self,
        device: &'a DeviceId,
        _: (u16, u16),
    ) -> BoxFuture<'a, Result<String>> {
        let result = self.booted(device).map(|()| lock(&self.label).clone());
        Box::pin(async move { result })
    }

    /// Copies are numbered from 1 (their time too); the newest 3 per app
    /// are kept, after a restore or a copy made before an agent's run.
    fn save_data<'a>(
        &'a self,
        device: &'a DeviceId,
        bundle: &'a str,
        _: &'a Path,
        before_restore: bool,
    ) -> BoxFuture<'a, Result<SavedAppData>> {
        let result = self.booted(device).and_then(|()| {
            let data = lock(&self.data)
                .get(&(device.clone(), bundle.to_owned()))
                .cloned()
                .ok_or_else(|| ProtocolError::new(ErrorCode::NotFound, "the app has no data"))?;
            let mut copies = lock(&self.copies);
            let n = copies.iter().map(|(_, c, _)| c.taken_ms).max().unwrap_or(0) + 1;
            let why = if before_restore { "undo" } else { "run" };
            let copy = SavedAppData {
                id: format!("{n}-{why}"),
                bundle: bundle.to_owned(),
                taken_ms: n,
                before_restore,
            };
            copies.push((device.clone(), copy.clone(), data));
            if !before_restore {
                prune(&mut copies, device, bundle);
            }
            Ok(copy)
        });
        Box::pin(async move { result })
    }

    fn saved_data<'a>(
        &'a self,
        device: &'a DeviceId,
        _: &'a Path,
    ) -> BoxFuture<'a, Result<Vec<SavedAppData>>> {
        let copies = lock(&self.copies)
            .iter()
            .rev()
            .filter(|(d, _, _)| d == device)
            .map(|(_, c, _)| c.clone())
            .collect();
        Box::pin(async move { Ok(copies) })
    }

    fn restore_data<'a>(
        &'a self,
        device: &'a DeviceId,
        bundle: &'a str,
        _: &'a Path,
        id: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        let result = self.booted(device).and_then(|()| {
            let mut copies = lock(&self.copies);
            let data = copies
                .iter()
                .find(|(d, c, _)| d == device && c.bundle == bundle && c.id == id)
                .map(|(_, _, data)| data.clone())
                .ok_or_else(|| ProtocolError::new(ErrorCode::NotFound, "no such copy"))?;
            lock(&self.data).insert((device.clone(), bundle.to_owned()), data);
            prune(&mut copies, device, bundle);
            Ok(())
        });
        Box::pin(async move { result })
    }

    fn set<'a>(
        &'a self,
        device: &'a DeviceId,
        setting: &'a SimSetting,
    ) -> BoxFuture<'a, Result<()>> {
        let result = self
            .booted(device)
            .and_then(|()| setting.check())
            .map(|()| lock(&self.settings).push((device.clone(), setting.clone())));
        Box::pin(async move { result })
    }

    /// Only of an app it launched: time finds `-[LoginView layout]` hot,
    /// the other kinds one `leaks` table.
    fn profile<'a>(
        &'a self,
        device: &'a DeviceId,
        query: &'a SimProfileQuery,
    ) -> BoxFuture<'a, Result<SimProfile>> {
        let launched =
            lock(&self.apps).contains(&(device.clone(), format!("launch {}", query.bundle)));
        let result = self
            .booted(device)
            .and_then(|()| query.check())
            .and_then(|()| {
                if !launched {
                    return Err(ProtocolError::new(
                        ErrorCode::NotFound,
                        format!("{} is not running", query.bundle),
                    ));
                }
                lock(&self.profiles).push((device.clone(), query.clone()));
                let hot = |name: &str, self_ms, total_ms| SimHotFunction {
                    name: name.into(),
                    binary: "Demo".into(),
                    self_ms,
                    total_ms,
                };
                Ok(match query.kind {
                    SimProfileKind::Time => SimProfile {
                        hot: vec![
                            hot("-[LoginView layout]", 420.0, 610.0),
                            hot("main", 1.0, 900.0),
                        ],
                        total_ms: 900.0,
                        tables: Vec::new(),
                    },
                    _ => SimProfile {
                        tables: vec![SimTable {
                            schema: "leaks".into(),
                            rows: 1,
                            first: vec!["leaked-object: Session; size: 64 Bytes".into()],
                        }],
                        ..SimProfile::default()
                    },
                })
            });
        Box::pin(async move { result })
    }

    fn follow<'a>(
        &'a self,
        device: &'a DeviceId,
    ) -> BoxFuture<'a, Result<tokio::sync::mpsc::Receiver<SimLogLine>>> {
        let result = self.booted(device).map(|()| {
            let (send, receive) = tokio::sync::mpsc::channel(64);
            lock(&self.follows).push((device.clone(), send));
            receive
        });
        Box::pin(async move { result })
    }
}
