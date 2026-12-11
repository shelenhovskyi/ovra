//! The computer itself: power, keep-awake, on-device models, desktop apps, load.

use super::*;
use crate::protocol::desktop::{DesktopAppId, DesktopKind};
use crate::protocol::resources::{SystemLoad, Usage};
use std::fmt::Debug;
use std::path::Path;

/// Keeps the computer from sleeping while it is idle (implemented by
/// `ovra-power`). Only idle system sleep is held off: the display may
/// sleep, and the OS releases the hold when the process ends.
pub trait KeepAwake: Send + Sync + Debug {
    /// Holds (`true`) or releases (`false`) the hold. Asking for the state
    /// it is already in does nothing.
    fn set_awake(&self, awake: bool) -> Result<()>;
}

/// Whether the computer runs on battery now (implemented by `ovra-power`),
/// so fewer agents start then when the person asked for that
/// (`docs/specs/computer-limits.md`). Blocking: the core reads it on a
/// blocking thread, about once a minute while the setting is on, and
/// finds changes by comparing readings.
pub trait PowerSource: Send + Sync + Debug {
    /// `true` on battery; `false` on mains power, on a computer without a
    /// battery, or where it cannot be told.
    fn on_battery(&self) -> bool;
}

/// How long the person has not used this computer (implemented by
/// `ovra-power`): the time since the last key press or pointer move, or
/// `Duration::MAX` while the screen is locked; `None` where the system
/// cannot tell. Phone access pushes only while the person is away
/// (`docs/specs/companion.md`, section 6). Blocking: read when a push may
/// go, and about every 15 s while one waits.
pub trait Presence: Send + Sync + Debug {
    fn idle_for(&self) -> Option<std::time::Duration>;
}

/// What a computer can do by itself (`ondevice.*`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OnDeviceCan {
    /// Speech to text, with the microphone.
    pub dictation: bool,
    /// A small model of its own for text.
    pub model: bool,
}

/// What [`OnDevice::name_task`] asks the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameAsk {
    pub instructions: String,
    pub prompt: String,
    pub kinds: Vec<String>,
}

/// What it answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedTask {
    pub name: String,
    pub kind: String,
}

/// Dictation and a small text model that run on the computer itself,
/// offline and free (implemented by `ovra-ondevice`; macOS 26 only today,
/// `docs/specs/on-device.md`).
pub trait OnDevice: Send + Sync + Debug {
    /// What this computer can do. The first call may take a moment; later
    /// ones answer from what it found.
    fn can(&self) -> BoxFuture<'_, OnDeviceCan>;
    /// A task's name and kind from the model, told `ask.instructions`
    /// and given `ask.prompt`; the kind is always one of `ask.kinds`
    /// (guided generation). `unavailable` where there is none, or for a
    /// language it lacks.
    fn name_task(&self, ask: NameAsk) -> BoxFuture<'_, Result<NamedTask>>;
    /// Starts listening to the microphone; emits `ondevice.heard` as words
    /// come and `ondevice.stopped` once it ends, through `sink`. Ends a
    /// listening already going. `Ok` once it listens.
    fn listen(&self, sink: EventSink) -> BoxFuture<'_, Result<()>>;
    /// Stops listening; the last words and `ondevice.stopped` still come.
    /// Not listening, does nothing.
    fn stop(&self);
}

/// What an agent does in a launched app. `target` is a ref of the app's
/// latest [`DesktopApps::snapshot`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesktopAction {
    Click {
        target: String,
    },
    /// Into `target`, or where the focus is.
    Type {
        target: Option<String>,
        text: String,
    },
    /// A key such as `Enter` or `Meta+S`.
    Key {
        key: String,
    },
}

/// Desktop apps an agent launched (implemented by `ovra-desktop`;
/// `docs/specs/desktop-apps.md`). It reaches only the processes it started.
/// The core decides who may launch one.
pub trait DesktopApps: Send + Sync + Debug {
    /// Whether apps can be launched on this computer at all; checked before
    /// the person is asked.
    fn ready(&self) -> Result<()>;
    /// Starts `command` (no shell) in `cwd` and answers how it is driven.
    /// `ended` runs once if it stops on its own later; not after
    /// [`Self::close`]. The core calls `close` for an app it did not keep,
    /// even one whose launch is still starting.
    fn launch<'a>(
        &'a self,
        id: &'a DesktopAppId,
        command: &'a [String],
        cwd: &'a Path,
        ended: Box<dyn FnOnce() + Send>,
    ) -> BoxFuture<'a, Result<DesktopKind>>;
    /// Its windows and their elements, each with a ref, as text.
    fn snapshot<'a>(&'a self, id: &'a DesktopAppId) -> BoxFuture<'a, Result<String>>;
    fn act<'a>(&'a self, id: &'a DesktopAppId, action: DesktopAction) -> BoxFuture<'a, Result<()>>;
    /// Its front window as a PNG, base64.
    fn screenshot<'a>(&'a self, id: &'a DesktopAppId) -> BoxFuture<'a, Result<String>>;
    /// Ends it; an unknown id does nothing.
    fn close(&self, id: &DesktopAppId);
}

/// One sample of the computer and of process trees.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResourceSample {
    pub system: SystemLoad,
    /// One per root asked for, in order; `None` when that process is gone.
    pub trees: Vec<Option<Usage>>,
    /// One per root asked for, in order: the processes of its tree that
    /// are named in [`crate::no_prompts::PROMPT_PROGRAMS`] (editors and
    /// password prompts), which an agent's commands start only to
    /// wait for keys nobody can press (`docs/specs/stuck-commands.md`).
    pub prompting: Vec<Vec<Prompting>>,
}

/// A process in an agent's tree that waits for a person at a terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompting {
    pub pid: u32,
    /// Its program's name, as in [`crate::no_prompts::PROMPT_PROGRAMS`].
    pub name: String,
    /// CPU since the previous sample; 100 is one core.
    pub cpu_percent: u32,
}

/// Measures memory and CPU (`docs/specs/agent-resources.md`; implemented
/// by `ovra-resources`). Blocking: the core calls it on a blocking thread.
pub trait ResourceMonitor: Send + Sync + Debug {
    /// The computer's load and, for each pid in `roots`, the tree of that
    /// process and all its descendants. CPU is measured since the previous
    /// call.
    fn sample(&self, roots: &[u32]) -> ResourceSample;
    /// Ends `pid` if it is still in the tree of `root` and still runs
    /// `name` (a pid may have been reused); whether it did. Only for a
    /// [`Prompting`] process of an agent's own tree.
    fn stop(&self, root: u32, pid: u32, name: &str) -> bool;
    /// The computer's size, which does not change while Ovra runs; `None`
    /// where it cannot be read, and Ovra then counts on a small one.
    fn machine(&self) -> Option<Machine> {
        None
    }
}

/// How big the computer is: what decides how many agents fit at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Machine {
    /// Logical cores.
    pub cpus: u32,
    pub memory_total_bytes: u64,
}

impl OnDevice for Unavailable {
    fn can(&self) -> BoxFuture<'_, OnDeviceCan> {
        Box::pin(async { OnDeviceCan::default() })
    }
    fn name_task(&self, _: NameAsk) -> BoxFuture<'_, Result<NamedTask>> {
        self.later()
    }
    fn listen(&self, _: EventSink) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn stop(&self) {}
}

impl KeepAwake for Unavailable {
    fn set_awake(&self, awake: bool) -> Result<()> {
        if awake { self.err() } else { Ok(()) }
    }
}

impl DesktopApps for Unavailable {
    fn ready(&self) -> Result<()> {
        self.err()
    }
    fn launch<'a>(
        &'a self,
        _: &'a DesktopAppId,
        _: &'a [String],
        _: &'a Path,
        _: Box<dyn FnOnce() + Send>,
    ) -> BoxFuture<'a, Result<DesktopKind>> {
        self.later()
    }
    fn snapshot<'a>(&'a self, _: &'a DesktopAppId) -> BoxFuture<'a, Result<String>> {
        self.later()
    }
    fn act<'a>(&'a self, _: &'a DesktopAppId, _: DesktopAction) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn screenshot<'a>(&'a self, _: &'a DesktopAppId) -> BoxFuture<'a, Result<String>> {
        self.later()
    }
    fn close(&self, _: &DesktopAppId) {}
}

/// Ovra's own updates (implemented by the app with `tauri-plugin-updater`,
/// ADR 0043). Only release builds have one; the core decides when to look,
/// on which channel, and who may ask.
pub trait Updates: Send + Sync + Debug {
    /// The channel this build was released on.
    fn built_channel(&self) -> crate::protocol::update::UpdateChannel;
    /// Looks for a build newer than this one on `channel`, downloads it and
    /// checks its signature; the build then waits for
    /// [`Updates::install_and_restart`]. `None` when there is none.
    fn fetch(
        &self,
        channel: crate::protocol::update::UpdateChannel,
    ) -> BoxFuture<'_, Result<Option<crate::protocol::update::Release>>>;
    /// Installs the build the last [`Updates::fetch`] made ready and starts
    /// Ovra again. Returns only on failure.
    fn install_and_restart(&self) -> Result<()>;
}
