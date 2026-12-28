//! Core configuration, color/palette engine, animations, launcher indexing, pet engine, and IPC types.

pub mod anim;
pub mod app_registry;
pub mod app_trie;
pub mod color;
pub mod config;
pub mod ipc;
pub mod matugen;
pub mod paths;
pub mod pet;
pub mod stores;

pub fn crate_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
