//! Seny UI: wallpaper, widgets and a taskbar for Windows and the Mac.
//!
//! `app` holds everything both systems share. The files next to it speak to
//! Windows; those in `mac` do the same work, under the same names, on a Mac.
#![windows_subsystem = "windows"]
// The shared code offers a little more than a Mac needs.
#![cfg_attr(target_os = "macos", allow(dead_code))]

mod app;
mod lyrics;
mod shared;
mod sound;
mod weather;

#[cfg(windows)]
mod media;
#[cfg(windows)]
mod shell;
#[cfg(windows)]
mod start;
#[cfg(windows)]
mod sys;
#[cfg(windows)]
mod tasks;
#[cfg(windows)]
mod wall;
#[cfg(windows)]
mod win;

#[cfg(target_os = "macos")]
#[path = "mac/media.rs"]
mod media;
#[cfg(target_os = "macos")]
#[path = "mac/shell.rs"]
mod shell;
#[cfg(target_os = "macos")]
#[path = "mac/start.rs"]
mod start;
#[cfg(target_os = "macos")]
#[path = "mac/sys.rs"]
mod sys;
#[cfg(target_os = "macos")]
#[path = "mac/tap.rs"]
mod tap;
#[cfg(target_os = "macos")]
#[path = "mac/tasks.rs"]
mod tasks;
#[cfg(target_os = "macos")]
#[path = "mac/wall.rs"]
mod wall;
#[cfg(target_os = "macos")]
#[path = "mac/win.rs"]
mod win;

fn main() {
    start::main()
}
