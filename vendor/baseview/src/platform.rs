#[cfg(target_os = "macos")]
mod macos;
// enth fork (patch 15): macOS's cursor and drag positions, plain arithmetic so that its tests run
// on every platform.
#[cfg(any(target_os = "macos", test))]
mod view_position;
#[cfg(target_os = "macos")]
pub use macos::*;

#[cfg(target_os = "linux")]
mod x11;
#[cfg(target_os = "linux")]
pub use x11::*;
#[cfg(target_os = "windows")]
mod win;
#[cfg(target_os = "windows")]
pub use win::*;
