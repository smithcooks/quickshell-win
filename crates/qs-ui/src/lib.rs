//! Complete shell UI modules, panels, overlays, launchers, customizer book, lockscreen, and power scenes.

#![allow(clippy::too_many_arguments)]

pub mod bar_edge;
pub mod book_lock_power;
pub mod desktop_launch;
pub mod kit;
pub mod panels_media_ai;
pub mod shell_state;

pub use kit::{InputSnapshot, ScrollState, TextInputState, UiCtx};
pub use shell_state::{PanelId, ShellAction, ShellState};

pub fn ui_ready() -> bool {
    true
}
