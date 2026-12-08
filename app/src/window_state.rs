//! Each window opens where it was last closed: same size, place and
//! maximized or full-screen state (`tauri-plugin-window-state`), kept per
//! window label, so the main window, each preview and each remote machine's
//! window remember their own. The plugin leaves the place to the system when
//! the saved one is on no screen; `fit` then keeps a window that remembers a
//! bigger screen inside the one it opens on.

use tauri::plugin::TauriPlugin;
use tauri::{PhysicalPosition, PhysicalSize, Runtime, Window};
use tauri_plugin_window_state::StateFlags;

/// Remembers windows; register before `fit_plugin` so that runs after it.
pub(crate) fn plugin<R: Runtime>() -> TauriPlugin<R> {
    tauri_plugin_window_state::Builder::new()
        // Not visibility: a window closed while hidden in the tray must still
        // open. Not decorations: the title bar comes from the config.
        .with_state_flags(
            StateFlags::SIZE
                | StateFlags::POSITION
                | StateFlags::MAXIMIZED
                | StateFlags::FULLSCREEN,
        )
        // The menu-bar panel opens under the icon each time.
        .with_denylist(&[crate::tray_panel::LABEL])
        .build()
}

/// Pulls every new window, after its state is restored, inside its screen.
pub(crate) fn fit_plugin<R: Runtime>() -> TauriPlugin<R> {
    tauri::plugin::Builder::new("ovra-window-fit")
        .on_window_ready(|window| {
            let _ = fit_on_screen(&window);
        })
        .build()
}

fn fit_on_screen<R: Runtime>(window: &Window<R>) -> tauri::Result<()> {
    if window.is_maximized()? || window.is_fullscreen()? {
        return Ok(());
    }
    let Some(monitor) = window.current_monitor()? else {
        return Ok(());
    };
    let area = monitor.work_area();
    let pos = window.outer_position()?;
    let outer = window.outer_size()?;
    let now = Rect {
        x: pos.x,
        y: pos.y,
        width: outer.width,
        height: outer.height,
    };
    let area = Rect {
        x: area.position.x,
        y: area.position.y,
        width: area.size.width,
        height: area.size.height,
    };
    let to = fit(now, area);
    if to == now {
        return Ok(());
    }
    if (to.width, to.height) != (now.width, now.height) {
        // `set_size` takes the inner size; the frame around it stays as is.
        let inner = window.inner_size()?;
        window.set_size(PhysicalSize {
            width: inner.width.saturating_sub(now.width - to.width),
            height: inner.height.saturating_sub(now.height - to.height),
        })?;
    }
    window.set_position(PhysicalPosition { x: to.x, y: to.y })
}

/// A window's outer rectangle or a screen's work area, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rect {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

/// `window` made no bigger than `area` and moved, as little as it takes,
/// to lie inside it.
fn fit(window: Rect, area: Rect) -> Rect {
    let width = window.width.min(area.width);
    let height = window.height.min(area.height);
    let clamp = |at: i32, len: u32, start: i32, area_len: u32| {
        let end = start.saturating_add_unsigned(area_len - len);
        at.clamp(start, end)
    };
    Rect {
        x: clamp(window.x, width, area.x, area.width),
        y: clamp(window.y, height, area.y, area.height),
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::{Rect, fit};

    const LAPTOP: Rect = Rect {
        x: 0,
        y: 25,
        width: 1440,
        height: 875,
    };

    fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn a_window_inside_its_screen_stays_as_it_is() {
        let window = rect(100, 80, 1200, 800);
        assert_eq!(fit(window, LAPTOP), window);
    }

    #[test]
    fn a_size_from_a_bigger_screen_shrinks_to_this_one() {
        assert_eq!(fit(rect(0, 25, 2400, 1300), LAPTOP), LAPTOP);
    }

    #[test]
    fn a_window_hanging_off_an_edge_moves_back_in() {
        assert_eq!(
            fit(rect(900, 600, 1200, 800), LAPTOP),
            rect(240, 100, 1200, 800)
        );
        assert_eq!(
            fit(rect(-300, 0, 1200, 800), LAPTOP),
            rect(0, 25, 1200, 800)
        );
    }

    #[test]
    fn a_screen_left_of_the_main_one_has_negative_places() {
        let left = rect(-1920, 0, 1920, 1080);
        let window = rect(-1800, 100, 1200, 800);
        assert_eq!(fit(window, left), window);
        assert_eq!(
            fit(rect(-500, 100, 1200, 800), left),
            rect(-1200, 100, 1200, 800)
        );
    }
}
