use std::path::PathBuf;
use std::sync::Mutex;

use crate::protocol::simulator::{DeviceId, SimDevice, SimFound, SimInput, SimScreen};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{BoxFuture, CommandLine, Result, Simulators};

use super::lock;

/// A 9 by 19 grey PNG, base64: the fake simulator's screen.
pub const FAKE_SCREEN: &str = "iVBORw0KGgoAAAANSUhEUgAAAAkAAAATCAIAAADNvrC6AAAAE0lEQVR4nGPQ0DHBhRhG5UakHABkAlrZylmbUgAAAABJRU5ErkJggg==";

/// What it finds is `found`; booting marks the device booted, inputs are
/// recorded, so are windows shown. The screen is [`FAKE_SCREEN`] for a booted device.
#[derive(Debug, Default)]
pub struct FakeSimulators {
    pub found: Mutex<SimFound>,
    pub inputs: Mutex<Vec<(DeviceId, SimInput)>>,
    pub windows: Mutex<Vec<DeviceId>>,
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
            }),
            inputs: Mutex::default(),
            windows: Mutex::default(),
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

    fn install_axe(&self, cwd: PathBuf) -> Result<CommandLine> {
        Ok(CommandLine {
            program: PathBuf::from("/opt/homebrew/bin/brew"),
            args: vec!["install".into(), "cameroncooke/axe/axe".into()],
            env: Vec::new(),
            cwd,
        })
    }
}
