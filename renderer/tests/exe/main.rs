//! The tests that run the built glitchwall.exe, the way a person or the installer would: its commands, the feed over
//! HTTP, install/uninstall, the supervisor, the settings window and its pictures and sounds. Cargo builds the exe for
//! them, so `cargo test` runs everything. Every state folder, port and registry key they use is throwaway; nothing
//! real is started, stopped, read or changed. (These replaced the Python tests in tests/, which drove the same exe.)
#![cfg(windows)]
#![allow(clippy::type_complexity, clippy::needless_range_loop, clippy::collapsible_if)]

mod common;

mod cli;
mod demo;
mod doctor;
mod feed;
mod host;
mod install;
mod settings_controls;
mod settings_face;
mod settings_sound;
mod settings_window;
mod themes;
