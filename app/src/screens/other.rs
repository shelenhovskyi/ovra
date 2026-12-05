//! Systems whose webview has not passed the checks of
//! `docs/specs/extensions.md` yet (macOS and Windows until E3's security
//! tests ran there): no screens. Files open as Text and an extension's
//! page says screens are not ready here.

use std::path::PathBuf;

use ovra_core::Core;
use ovra_core::ext::OpenedScreen;
use ovra_core::ext::ScreensHere;
use ovra_core::ext::screen::Served;
use tauri::AppHandle;

use super::Bounds;

pub(super) fn check(_: AppHandle, core: Core, _: PathBuf) {
    core.set_screens(ScreensHere::Off);
}

pub(super) async fn open(
    _: &AppHandle,
    _: &str,
    _: &OpenedScreen,
    _: PathBuf,
    _: Bounds,
) -> Result<(), String> {
    Err("Screens are not offered on this system yet.".to_owned())
}

pub(super) fn place(_: &AppHandle, _: &str, _: Option<Bounds>) {}

pub(super) fn serve_probe(_: &AppHandle, _: &str, _: &str) -> Option<Served> {
    None
}
