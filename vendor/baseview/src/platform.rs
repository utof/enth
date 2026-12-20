#[cfg(target_os = "macos")]
mod macos;
// enth fork (patch 15): macOS's cursor and drag positions, plain arithmetic so that its tests run
// on every platform.
#[cfg(any(target_os = "macos", test))]
mod view_position;
// enth fork (patch 16): Windows's drag point to client pixels (upstream's PR #368), the order of its
// Win32 steps kept apart so that its tests run on every platform.
#[cfg(any(target_os = "windows", test))]
pub(crate) mod drag_point;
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
