//! What agents and the Simulator tab read of a simulator besides its
//! screen: app logs, crash reports and the accessibility tree with its
//! checks (items 8, 9 and 11 of the agent tools list), and the device
//! settings agents change (item 10). Everything read here is the app's
//! text: the IDE tools hand it to agents as untrusted data.

use std::time::Duration;

use crate::Core;
use crate::protocol::simulator::{
    DeviceId, MAX_LOOK_BACK, SimCrashes, SimElement, SimLogQuery, SimLogs, SimSetting,
};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::ToolCaller;

use super::agent_may;

/// The most log lines one read answers: the latest.
const MAX_LINES: usize = 300;
/// A longer message is cut.
const MAX_MESSAGE: usize = 500;
/// The most crash reports one read answers.
const MAX_CRASHES: usize = 5;
/// The most frames kept of a crashed thread.
const MAX_FRAMES: usize = 20;
/// The most elements `simulator_ui` answers.
const MAX_ELEMENTS: usize = 200;
/// The most audit findings it answers.
const MAX_FINDINGS: usize = 50;
/// Apple's least comfortable tap target, in points.
const MIN_TARGET: f64 = 44.0;

/// Log lines as `query` asks, `grep` applied, at most [`MAX_LINES`].
pub(super) async fn logs(
    core: &Core,
    device: &DeviceId,
    query: &SimLogQuery,
) -> Result<SimLogs, ProtocolError> {
    query.check()?;
    if let Some(bundle) = &query.bundle
        && !crate::protocol::simulator::bundle_id(bundle)
    {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "a bundle id is letters, digits, dots and dashes, such as com.example.app",
        ));
    }
    let SimLogs {
        mut lines,
        dropped: before,
    } = core.simulators().logs(device, query).await?;
    if let Some(grep) = query.grep.as_deref().filter(|g| !g.is_empty()) {
        let grep = grep.to_lowercase();
        lines.retain(|l| l.message.to_lowercase().contains(&grep));
    }
    let dropped = lines.len().saturating_sub(MAX_LINES);
    lines.drain(..dropped);
    for line in &mut lines {
        cut(&mut line.message, MAX_MESSAGE);
    }
    Ok(SimLogs {
        lines,
        dropped: before.saturating_add(u32::try_from(dropped).unwrap_or(u32::MAX)),
    })
}

/// Crash reports of the last `seconds`, at most [`MAX_CRASHES`], each with
/// at most [`MAX_FRAMES`] frames.
pub(super) async fn crashes(
    core: &Core,
    device: &DeviceId,
    seconds: u32,
) -> Result<SimCrashes, ProtocolError> {
    if !(1..=MAX_LOOK_BACK).contains(&seconds) {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "seconds is 1 to 604800",
        ));
    }
    let mut crashes = core.simulators().crashes(device, seconds).await?;
    crashes.truncate(MAX_CRASHES);
    for crash in &mut crashes {
        crash.frames.truncate(MAX_FRAMES);
        if let Some(reason) = &mut crash.reason {
            cut(reason, MAX_MESSAGE);
        }
    }
    Ok(SimCrashes { crashes })
}

/// Cuts `text` to `most` characters, with an ellipsis.
pub(super) fn cut(text: &mut String, most: usize) {
    if let Some((at, _)) = text.char_indices().nth(most) {
        text.truncate(at);
        text.push('…');
    }
}

/// An element as an agent sees it: where to tap, in pixels of its latest
/// screenshot.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentElement {
    pub element: SimElement,
    /// The element's middle, for `simulator_tap`.
    pub x: u32,
    pub y: u32,
    /// Its size in pixels.
    pub width: u32,
    pub height: u32,
}

/// A problem `simulator_ui`'s audit found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// The element, as `simulator_ui` lists it: its kind and label.
    pub kind: String,
    pub label: String,
    pub x: u32,
    pub y: u32,
    /// "no label", "smaller than 44 pt (20 x 20)", "text may be cut off".
    pub problem: String,
}

/// What `simulator_ui` answers.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentTree {
    pub elements: Vec<AgentElement>,
    /// Elements left out: over the limit, or not matching the query.
    pub left_out: usize,
    pub findings: Option<Vec<Finding>>,
    /// Findings left out over the limit.
    pub findings_left_out: usize,
}

/// How often `simulator_ui` reads the screen again while it waits.
const WAIT_POLL: Duration = Duration::from_millis(300);

/// Kinds a person acts on, which need a label and room for a finger.
const ACTED_ON: [&str; 15] = [
    "Button",
    "Link",
    "TextField",
    "SecureTextField",
    "SearchField",
    "TextView",
    "Switch",
    "Toggle",
    "Slider",
    "Stepper",
    "SegmentedControl",
    "CheckBox",
    "PopUpButton",
    "MenuItem",
    "Tab",
];

fn acted_on(e: &SimElement) -> bool {
    ACTED_ON.iter().any(|k| e.kind.eq_ignore_ascii_case(k))
}

/// The audit's findings on one element.
fn problems(e: &SimElement) -> Vec<String> {
    let mut found = Vec::new();
    let (_, _, w, h) = e.frame;
    if acted_on(e) {
        if e.label.trim().is_empty() && e.value.trim().is_empty() {
            found.push("no label".to_owned());
        }
        if e.enabled && (w < MIN_TARGET || h < MIN_TARGET) {
            found.push(format!("smaller than 44 pt ({w:.0} x {h:.0})"));
        }
    }
    let text = e.label.trim_end();
    if text.ends_with('…') || text.ends_with("...") {
        found.push("text may be cut off".to_owned());
    }
    found
}

impl Core {
    /// `simulator_logs`: log lines of the simulator's installed apps (one
    /// app with `bundle`, every process with `all_processes`).
    pub async fn simulator_logs(
        &self,
        caller: &ToolCaller,
        device: &DeviceId,
        query: &SimLogQuery,
    ) -> Result<SimLogs, ProtocolError> {
        let found = agent_may(self, caller, false).await?;
        self.may_use(caller, &found, device).await?;
        logs(self, device, query).await
    }

    /// `simulator_crashes`: crash reports of apps on the device.
    pub async fn simulator_crashes(
        &self,
        caller: &ToolCaller,
        device: &DeviceId,
        seconds: u32,
    ) -> Result<SimCrashes, ProtocolError> {
        let found = agent_may(self, caller, false).await?;
        self.may_use(caller, &found, device).await?;
        crashes(self, device, seconds).await
    }

    /// `simulator_ui`: the screen's elements in pixels of the caller's
    /// latest screenshot (one is taken when it has none), those matching
    /// `query` only, with the audit's findings when `audit`. With `wait`,
    /// it first waits that long at most for an element matching `query`.
    pub async fn simulator_ui(
        &self,
        caller: &ToolCaller,
        device: &DeviceId,
        query: Option<&str>,
        audit: bool,
        wait: Option<Duration>,
    ) -> Result<AgentTree, ProtocolError> {
        let found = agent_may(self, caller, false).await?;
        self.may_use(caller, &found, device).await?;
        let key = (caller.session.clone(), device.clone());
        let shot = self.simulator_state().shots().get(&key).copied();
        let (pw, ph) = match shot {
            Some(size) => size,
            None => {
                let screen = self.simulators().screen(device).await?;
                let size = (screen.width, screen.height);
                self.simulator_state().shots().insert(key, size);
                size
            }
        };
        let query = query.map(str::to_lowercase).filter(|q| !q.is_empty());
        let matches = |e: &SimElement| {
            query.as_ref().is_none_or(|q| {
                [&e.kind, &e.label, &e.value, &e.id]
                    .iter()
                    .any(|t| t.to_lowercase().contains(q))
            })
        };
        let deadline = wait.map(|w| tokio::time::Instant::now() + w);
        let tree = loop {
            let mut tree = self.simulators().tree(device).await?;
            // A filled password never reads out, nor answers a query
            // (the service masks it too; this holds for any service).
            for e in &mut tree.elements {
                let secure = e.kind.eq_ignore_ascii_case("SecureTextField")
                    || crate::services::masked_by_bullets(&e.value);
                if secure && !e.value.is_empty() {
                    crate::services::FILLED_PASSWORD.clone_into(&mut e.value);
                }
            }
            let Some(deadline) = deadline else { break tree };
            if query.is_none() || tree.elements.iter().any(&matches) {
                break tree;
            }
            let now = tokio::time::Instant::now();
            if now >= deadline {
                let waited = wait.unwrap_or_default().as_millis();
                return Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    format!(
                        "waited {waited} ms and no element holds {:?}",
                        query.unwrap_or_default()
                    ),
                ));
            }
            tokio::time::sleep(WAIT_POLL.min(deadline - now)).await;
        };
        let (sw, sh) = tree.points;
        if sw <= 0.0 || sh <= 0.0 {
            return Err(ProtocolError::new(
                ErrorCode::Internal,
                "the simulator did not say how big its screen is",
            ));
        }
        let px = |v: f64, span: f64, pixels: u32| -> u32 {
            let v = (v / span * f64::from(pixels)).round();
            // Clamped to the screenshot, so the cast cannot wrap.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let v = v.clamp(0.0, f64::from(pixels)) as u32;
            v
        };
        let place = |e: &SimElement| {
            let (x, y, w, h) = e.frame;
            (
                px(x + w / 2.0, sw, pw),
                px(y + h / 2.0, sh, ph),
                px(w, sw, pw),
                px(h, sh, ph),
            )
        };
        let found: Option<Vec<Finding>> = audit.then(|| {
            tree.elements
                .iter()
                .flat_map(|e| {
                    let (x, y, _, _) = place(e);
                    problems(e).into_iter().map(move |problem| Finding {
                        kind: e.kind.clone(),
                        label: e.label.clone(),
                        x,
                        y,
                        problem,
                    })
                })
                .collect()
        });
        let findings_left_out = found
            .as_ref()
            .map_or(0, |f| f.len().saturating_sub(MAX_FINDINGS));
        let findings = found.map(|mut f| {
            f.truncate(MAX_FINDINGS);
            f
        });
        let all = tree.elements.len();
        let elements: Vec<AgentElement> = tree
            .elements
            .into_iter()
            .filter(|e| matches(e))
            .take(MAX_ELEMENTS)
            .map(|element| {
                let (x, y, width, height) = place(&element);
                AgentElement {
                    element,
                    x,
                    y,
                    width,
                    height,
                }
            })
            .collect();
        Ok(AgentTree {
            left_out: all - elements.len(),
            elements,
            findings,
            findings_left_out,
        })
    }

    /// `simulator_set`, `simulator_privacy`, `simulator_push` and
    /// `simulator_open_url`: a setting of the project's running simulator.
    pub async fn simulator_set(
        &self,
        caller: &ToolCaller,
        device: &DeviceId,
        setting: &SimSetting,
    ) -> Result<(), ProtocolError> {
        setting.check()?;
        let found = agent_may(self, caller, true).await?;
        self.may_use(caller, &found, device).await?;
        let acting = self.simulator_state().acting(device);
        let _acting = acting.lock().await;
        self.simulators().set(device, setting).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(kind: &str, label: &str, w: f64, h: f64) -> SimElement {
        SimElement {
            kind: kind.into(),
            label: label.into(),
            value: String::new(),
            id: String::new(),
            frame: (0.0, 0.0, w, h),
            enabled: true,
            depth: 1,
        }
    }

    #[test]
    fn audit_finds_missing_labels_small_targets_and_cut_text() {
        assert!(problems(&element("Button", "Save", 60.0, 44.0)).is_empty());
        assert_eq!(
            problems(&element("Button", " ", 20.0, 44.0)),
            ["no label", "smaller than 44 pt (20 x 44)"]
        );
        assert_eq!(
            problems(&element("StaticText", "Welcome back to the...", 10.0, 10.0)),
            ["text may be cut off"]
        );
        // Text is not a target.
        assert!(problems(&element("StaticText", "", 10.0, 10.0)).is_empty());
        let mut off = element("Button", "Save", 10.0, 10.0);
        off.enabled = false;
        assert!(problems(&off).is_empty());
    }

    #[test]
    fn cut_keeps_whole_characters() {
        let mut text = "ééééé".to_owned();
        cut(&mut text, 3);
        assert_eq!(text.chars().count(), 4);
        let mut short = "ab".to_owned();
        cut(&mut short, 3);
        assert_eq!(short, "ab");
    }
}
