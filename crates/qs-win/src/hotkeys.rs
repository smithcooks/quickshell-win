//! Global Windows 10 hotkey bindings attached cleanly to `TrayHost`'s HWND
//! (zero extra threads; wakes `MsgWaitForMultipleObjectsEx` at 0% idle CPU).

use qs_core::ipc::IpcRequest;
use qs_sys::input_power::{register_hotkey, unregister_hotkey, HotkeySpec};
use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN};

const VK_GRAVE: u32 = 0xC0; // VK_OEM_3 (`~)
const VK_SLASH: u32 = 0xBF; // VK_OEM_2 (/?)
const VK_SPACE: u32 = 0x20;
const VK_TAB: u32 = 0x09;
const VK_PRINT: u32 = 0x2C; // VK_SNAPSHOT

#[derive(Debug, Clone, Copy)]
struct Binding {
    id: i32,
    modifiers: u32,
    vk: u32,
    target: &'static str,
    func: &'static str,
    arg0: &'static str,
}

const BINDINGS: &[Binding] = &[
    // Launcher (Alt+Space, Ctrl+Alt+Space, Alt+Shift+R, plus best-effort Super+Space / Super+R)
    Binding {
        id: 1,
        modifiers: MOD_NOREPEAT.0 | MOD_ALT.0,
        vk: VK_SPACE,
        target: "launcherWindow",
        func: "toggle",
        arg0: "",
    },
    Binding {
        id: 2,
        modifiers: MOD_NOREPEAT.0 | MOD_CONTROL.0 | MOD_ALT.0,
        vk: VK_SPACE,
        target: "launcherWindow",
        func: "toggle",
        arg0: "",
    },
    Binding {
        id: 3,
        modifiers: MOD_NOREPEAT.0 | MOD_ALT.0 | MOD_SHIFT.0,
        vk: b'R' as u32,
        target: "launcherWindow",
        func: "toggle",
        arg0: "",
    },
    Binding {
        id: 4,
        modifiers: MOD_NOREPEAT.0 | MOD_WIN.0,
        vk: VK_SPACE,
        target: "launcherWindow",
        func: "toggle",
        arg0: "",
    },
    Binding {
        id: 5,
        modifiers: MOD_NOREPEAT.0 | MOD_WIN.0,
        vk: b'R' as u32,
        target: "launcherWindow",
        func: "toggle",
        arg0: "",
    },
    // Control Center
    Binding {
        id: 6,
        modifiers: MOD_NOREPEAT.0 | MOD_WIN.0,
        vk: b'I' as u32,
        target: "controlCenter",
        func: "changeVisible",
        arg0: "",
    },
    Binding {
        id: 7,
        modifiers: MOD_NOREPEAT.0 | MOD_ALT.0 | MOD_SHIFT.0,
        vk: b'I' as u32,
        target: "controlCenter",
        func: "changeVisible",
        arg0: "",
    },
    // Edge Line + Minimal Mode
    Binding {
        id: 8,
        modifiers: MOD_NOREPEAT.0 | MOD_WIN.0,
        vk: b'B' as u32,
        target: "edgeLine",
        func: "toggle",
        arg0: "",
    },
    Binding {
        id: 9,
        modifiers: MOD_NOREPEAT.0 | MOD_ALT.0 | MOD_SHIFT.0,
        vk: b'B' as u32,
        target: "edgeLine",
        func: "toggle",
        arg0: "",
    },
    Binding {
        id: 10,
        modifiers: MOD_NOREPEAT.0 | MOD_WIN.0,
        vk: VK_GRAVE,
        target: "edgeLine",
        func: "minimal",
        arg0: "",
    },
    Binding {
        id: 11,
        modifiers: MOD_NOREPEAT.0 | MOD_ALT.0 | MOD_SHIFT.0,
        vk: VK_GRAVE,
        target: "edgeLine",
        func: "minimal",
        arg0: "",
    },
    // Wallpaper Picker
    Binding {
        id: 12,
        modifiers: MOD_NOREPEAT.0 | MOD_WIN.0,
        vk: b'W' as u32,
        target: "wallpaper",
        func: "toggle",
        arg0: "",
    },
    Binding {
        id: 13,
        modifiers: MOD_NOREPEAT.0 | MOD_ALT.0 | MOD_SHIFT.0,
        vk: b'W' as u32,
        target: "wallpaper",
        func: "toggle",
        arg0: "",
    },
    // Customizer Book
    Binding {
        id: 14,
        modifiers: MOD_NOREPEAT.0 | MOD_WIN.0,
        vk: b'T' as u32,
        target: "customizer",
        func: "toggle",
        arg0: "",
    },
    Binding {
        id: 15,
        modifiers: MOD_NOREPEAT.0 | MOD_ALT.0 | MOD_SHIFT.0,
        vk: b'T' as u32,
        target: "customizer",
        func: "toggle",
        arg0: "",
    },
    // Power Menu
    Binding {
        id: 16,
        modifiers: MOD_NOREPEAT.0 | MOD_WIN.0,
        vk: b'P' as u32,
        target: "powerMenu",
        func: "toggle",
        arg0: "",
    },
    Binding {
        id: 17,
        modifiers: MOD_NOREPEAT.0 | MOD_ALT.0 | MOD_SHIFT.0,
        vk: b'P' as u32,
        target: "powerMenu",
        func: "toggle",
        arg0: "",
    },
    // Clipboard / Notes / Keybinds / Lockscreen
    Binding {
        id: 18,
        modifiers: MOD_NOREPEAT.0 | MOD_ALT.0 | MOD_SHIFT.0,
        vk: b'C' as u32,
        target: "clipboardManager",
        func: "changeVisible",
        arg0: "",
    },
    Binding {
        id: 19,
        modifiers: MOD_NOREPEAT.0 | MOD_ALT.0 | MOD_SHIFT.0,
        vk: b'N' as u32,
        target: "notes",
        func: "toggle",
        arg0: "",
    },
    Binding {
        id: 20,
        modifiers: MOD_NOREPEAT.0 | MOD_WIN.0,
        vk: b'N' as u32,
        target: "notes",
        func: "toggle",
        arg0: "",
    },
    Binding {
        id: 21,
        modifiers: MOD_NOREPEAT.0 | MOD_WIN.0,
        vk: VK_SLASH,
        target: "keybinds",
        func: "toggle",
        arg0: "",
    },
    Binding {
        id: 22,
        modifiers: MOD_NOREPEAT.0 | MOD_ALT.0 | MOD_SHIFT.0,
        vk: b'K' as u32,
        target: "keybinds",
        func: "toggle",
        arg0: "",
    },
    Binding {
        id: 23,
        modifiers: MOD_NOREPEAT.0 | MOD_ALT.0 | MOD_SHIFT.0,
        vk: b'L' as u32,
        target: "lockscreen",
        func: "lock",
        arg0: "",
    },
    // Workspaces (Panorama / Expose / Window Switcher)
    Binding {
        id: 24,
        modifiers: MOD_NOREPEAT.0 | MOD_CONTROL.0 | MOD_ALT.0,
        vk: b'H' as u32,
        target: "panorama",
        func: "overview",
        arg0: "",
    },
    Binding {
        id: 25,
        modifiers: MOD_NOREPEAT.0 | MOD_ALT.0 | MOD_SHIFT.0,
        vk: b'H' as u32,
        target: "expose",
        func: "toggle",
        arg0: "",
    },
    Binding {
        id: 26,
        modifiers: MOD_NOREPEAT.0 | MOD_CONTROL.0 | MOD_ALT.0,
        vk: VK_TAB,
        target: "windowSwitcher",
        func: "toggle",
        arg0: "",
    },
    // Media, Readers, AI
    Binding {
        id: 27,
        modifiers: MOD_NOREPEAT.0 | MOD_ALT.0 | MOD_SHIFT.0,
        vk: b'M' as u32,
        target: "mediaPanel",
        func: "toggle",
        arg0: "",
    },
    Binding {
        id: 28,
        modifiers: MOD_NOREPEAT.0 | MOD_ALT.0 | MOD_SHIFT.0,
        vk: b'O' as u32,
        target: "ollamaChat",
        func: "changeVisible",
        arg0: "",
    },
    Binding {
        id: 29,
        modifiers: MOD_NOREPEAT.0 | MOD_ALT.0 | MOD_SHIFT.0,
        vk: b'A' as u32,
        target: "aikiraChat",
        func: "changeVisible",
        arg0: "",
    },
    // Screenshot & Screen Record
    Binding {
        id: 30,
        modifiers: MOD_NOREPEAT.0 | MOD_CONTROL.0 | MOD_SHIFT.0,
        vk: VK_PRINT,
        target: "screenshot",
        func: "last",
        arg0: "",
    },
    Binding {
        id: 31,
        modifiers: MOD_NOREPEAT.0 | MOD_CONTROL.0 | MOD_ALT.0,
        vk: b'S' as u32,
        target: "screenshot",
        func: "last",
        arg0: "",
    },
    Binding {
        id: 32,
        modifiers: MOD_NOREPEAT.0 | MOD_CONTROL.0 | MOD_ALT.0 | MOD_SHIFT.0,
        vk: b'R' as u32,
        target: "screenRecord",
        func: "toggle",
        arg0: "",
    },
    // Theme toggle
    Binding {
        id: 33,
        modifiers: MOD_NOREPEAT.0 | MOD_ALT.0 | MOD_SHIFT.0,
        vk: b'D' as u32,
        target: "desktopTheme",
        func: "toggle",
        arg0: "",
    },
];

pub struct HotkeyRegistry {
    hwnd_raw: isize,
    registered_ids: Vec<i32>,
}

impl HotkeyRegistry {
    pub fn register_all(hwnd_raw: isize) -> Self {
        let mut registered_ids = Vec::new();
        for b in BINDINGS {
            let spec = HotkeySpec {
                id: b.id,
                modifiers: b.modifiers,
                vk: b.vk,
            };
            if register_hotkey(hwnd_raw, spec).is_ok() {
                registered_ids.push(b.id);
            }
        }
        Self {
            hwnd_raw,
            registered_ids,
        }
    }

    #[allow(dead_code)]
    pub fn registered_count(&self) -> usize {
        self.registered_ids.len()
    }

    pub fn ipc_for_hotkey(id: i32) -> Option<IpcRequest> {
        let b = BINDINGS.iter().find(|b| b.id == id)?;
        let args = if b.arg0.is_empty() {
            Vec::new()
        } else {
            vec![b.arg0.to_string()]
        };
        Some(IpcRequest {
            target: b.target.to_string(),
            func: b.func.to_string(),
            args,
        })
    }
}

impl Drop for HotkeyRegistry {
    fn drop(&mut self) {
        for &id in &self.registered_ids {
            let _ = unregister_hotkey(self.hwnd_raw, id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_ids_unique_and_resolve_ipc() {
        let mut seen = std::collections::HashSet::new();
        for b in BINDINGS {
            assert!(seen.insert(b.id), "duplicate hotkey id {}", b.id);
            let req = HotkeyRegistry::ipc_for_hotkey(b.id).expect("ipc");
            assert_eq!(req.target, b.target);
            assert_eq!(req.func, b.func);
        }
        assert!(HotkeyRegistry::ipc_for_hotkey(9999).is_none());
    }
}
