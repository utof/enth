//! Motion tokens (component tier): repaint rates and transition time (docs/design-system.md, "Motion").

use serde::{Deserialize, Serialize};

use super::primitives as p;

/// Animation rates. Nothing animates unless it is visible and its data changed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Motion {
    /// Live rings and source tiles (Hz).
    pub animated_hz: f32,
    /// A visible scope with fresh data (Hz).
    pub scope_hz: f32,
    /// egui's own transitions (collapsing, scrolling), in seconds.
    pub transition: f32,
    /// While a dropped sound file is read (lane UIC): how often the editor looks for the result (Hz), in case the
    /// shell's reader asks for no repaint of its own. The plugin's does; this is the fallback.
    #[serde(default = "sound_poll_hz")]
    pub sound_poll_hz: f32,
}

/// [`Motion::sound_poll_hz`]'s value, and its default for theme files written before it.
fn sound_poll_hz() -> f32 {
    4.0
}

impl Motion {
    /// The dark theme's rates.
    pub(super) fn dark() -> Self {
        Self {
            animated_hz: p::RATE_ANIMATED,
            scope_hz: p::RATE_SCOPE,
            transition: 0.1,
            sound_poll_hz: sound_poll_hz(),
        }
    }
}

impl Motion {
    /// Delay between frames while something animated is visible.
    pub fn animated_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs_f32(1.0 / self.animated_hz)
    }

    /// Delay between looks for a sound file's reading while one runs (lane UIC).
    pub fn sound_poll(&self) -> std::time::Duration {
        std::time::Duration::from_secs_f32(1.0 / self.sound_poll_hz)
    }

    /// Delay between frames while a scope is visible and fed.
    pub fn scope_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs_f32(1.0 / self.scope_hz)
    }
}
