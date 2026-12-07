//! The editing keys a window's page leaves to macOS: ⌘A ⌘C ⌘V ⌘X ⌘Z and
//! ⇧⌘Z go to the Edit menu, which copies selected text and pastes, cuts and
//! undoes in a field as in any Mac app.
//!
//! `command_keys.rs` hands Command keys to the page first, so the file tree
//! and the terminal get ⌘C and ⌘V. Elsewhere that broke the system's copy
//! and paste: the page saw the key and nothing happened. The page now says,
//! as focus moves (`ovra_edit_keys`), which of these letters the focused
//! place leaves to the system, and those skip the page.

use std::collections::HashMap;
use std::sync::Mutex;

/// The letters each window's page leaves to the system now, by window label.
#[derive(Default)]
pub(crate) struct EditKeys(Mutex<HashMap<String, String>>);

/// The editing letters a page may name.
const LETTERS: &str = "acvxz";

impl EditKeys {
    fn set(&self, label: &str, keys: &str) {
        let keys: String = keys
            .chars()
            .map(|c| c.to_ascii_lowercase())
            .filter(|c| LETTERS.contains(*c))
            .collect();
        if let Ok(mut map) = self.0.lock() {
            if keys.is_empty() {
                map.remove(label);
            } else {
                map.insert(label.to_owned(), keys);
            }
        }
    }

    /// Whether the window labelled `label` leaves `letter` to the system.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn left(&self, label: &str, letter: char) -> bool {
        self.0
            .lock()
            .is_ok_and(|map| map.get(label).is_some_and(|keys| keys.contains(letter)))
    }
}

/// The editing letter a Command key-down stands for, if it is one: the
/// character a Latin layout gives it, or else the physical key (so ⌘V
/// pastes on a Cyrillic layout too). Shift goes only with Z (Redo); Control or
/// Option make it another shortcut.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn letter(key_code: u16, chars: &str, shift: bool, other: bool) -> Option<char> {
    if other {
        return None;
    }
    // macOS virtual key codes on the ANSI layout.
    let by_code = match key_code {
        0x00 => Some('a'),
        0x06 => Some('z'),
        0x07 => Some('x'),
        0x08 => Some('c'),
        0x09 => Some('v'),
        _ => None,
    };
    // A Latin layout names the letter itself (Dvorak moves the keys); any
    // other layout falls back to the physical key, as the Edit menu does.
    let mut it = chars.chars();
    let letter = match (it.next(), it.next()) {
        (Some(c), None) if c.is_ascii() => {
            let c = c.to_ascii_lowercase();
            LETTERS.contains(c).then_some(c)?
        }
        _ => by_code?,
    };
    (!shift || letter == 'z').then_some(letter)
}

/// Says which editing letters (of `acvxz`) the calling window's page
/// leaves to the system now; an empty string gives them all to the page.
#[tauri::command]
pub(crate) fn ovra_edit_keys(webview: tauri::Webview, keys: String) {
    use tauri::Manager as _;
    if let Some(state) = webview.try_state::<EditKeys>() {
        state.set(webview.label(), &keys);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_field_leaves_paste_to_the_system() {
        let keys = EditKeys::default();
        keys.set("main", "acvxz");
        assert!(keys.left("main", 'v'));
        assert!(!keys.left("ssh-1", 'v'));
        keys.set("main", "");
        assert!(!keys.left("main", 'v'));
    }

    #[test]
    fn only_editing_letters_are_kept() {
        let keys = EditKeys::default();
        keys.set("main", "VqW");
        assert!(keys.left("main", 'v'));
        assert!(!keys.left("main", 'q'));
    }

    #[test]
    fn letters_come_from_the_physical_key_or_the_layout() {
        assert_eq!(letter(0x09, "v", false, false), Some('v'));
        // Ukrainian layout: the V key types a Cyrillic letter.
        assert_eq!(letter(0x09, "\u{43c}", false, false), Some('v'));
        // Dvorak: the key that types "v" is elsewhere.
        assert_eq!(letter(0x2F, "v", false, false), Some('v'));
        assert_eq!(letter(0x09, "k", false, false), None);
        // Shift+Command+Z is Redo; Shift+Command+C is another shortcut.
        assert_eq!(letter(0x06, "z", true, false), Some('z'));
        assert_eq!(letter(0x08, "c", true, false), None);
        assert_eq!(letter(0x09, "v", false, true), None);
    }
}
