//! **Owner: lane CRO** (S2, 2026-11-30). The create objective's **pitch guard**: the pitch reading `sound/1` adds
//! to its distance (docs/challenge.md, "The pitch and waveform guard"), measured on the upload and on each
//! candidate's render, as a penalty a shell adds to the log-mel distance it minimises. The waveform reading
//! (`sound/1`'s other guard term) is here too, off by default.
//!
//! Why: a loudness-matched log-mel distance barely sees pitch on bass and FM sounds, so a search that minimises it
//! alone drifts to a patch at another pitch whenever that lowers the distance a little, and `sound/1` (which carries
//! the guard) then scores the result near zero (docs/s2a-templates.md, "Why the objective overshoots": S9 with
//! `fm_bass` went from 94.9 % to 2.1 % while the objective fell from 0.478 to 0.470; 97 % of the JND the falling
//! pairs gained was the pitch term).
//!
//! The guard is **audio-only**: it reads the clip the job was given and each candidate's render of the job's own
//! performance. It never sees a target patch, a challenge or `sound/1` itself, so it gives Recreate nothing to leak.
//!
//! ```text
//! pitch  = max(0, |Δpitch| − pitch_free_ct) / pitch_unit_ct     both have a pitch
//!        = pitch_missing                                         the clip has one, the candidate none
//!        = 0                                                     the clip has none
//! wave   = max(0, |Δodd share| − wave_free) / wave_unit          both have the reading and `wave` is on, else 0
//! penalty = weight · min(pitch + wave, cap)
//! ```
//!
//! The readings are `sound/1`'s: YIN's f0, else the tonal pitch, in cents; the odd share of the harmonic energy over
//! the held part. Scalar FFT path, no shared state: a penalty is a pure function of its candidate's render, so a job
//! gives the same result for any worker count.
//!
//! **Two departures from `sound/1`'s guard,** both measured (docs/s2a-templates.md):
//!
//! - **A candidate that has no pitch where the clip has one pays [`GuardCfg::pitch_missing`].** `sound/1`'s term needs
//!   both readings, so it charges nothing there, and a search under the plain term learnt to shed the penalty by
//!   losing its pitch (detuned oscillators at non-integer intervals, where YIN finds no period): 20 of 51 pitched
//!   targets ended that way, and `sound/1` passed most of them.
//! - **The waveform term is off by default.** It raises `sound/1` (the odd-share term goes to zero) but pays for it
//!   in log-mel and in the MFCC error no arm optimises, so whether it sounds closer is a listening question.

use enth_analysis::descriptors::{Describer, NoteTiming, Want};
use enth_analysis::fft::{FftPath, FftPlanner};
use enth_analysis::harmonics;

/// The metric id of lane OBJ's robust distance with the pitch guard at its default settings ([`GuardCfg::default`]): what
/// `enth.create/1` records as `settings.objective` for a job a shell scored with
/// [`RobustMetricTarget::guarded_worker`](crate::robust::RobustMetricTarget::guarded_worker). A change to the
/// guard's definition or defaults gets a new id.
pub const METRIC_ROBUST_GUARD: &str = "logmel-pool85-robust-guard/1";

/// The guard's settings. [`Default`] is what [`METRIC_ROBUST_GUARD`] names.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuardCfg {
    /// Objective units added per guard unit.
    pub weight: f64,
    /// The pitch unit: this many cents beyond [`pitch_free_ct`](Self::pitch_free_ct) are one guard unit (`sound/1`'s
    /// 25 ct).
    pub pitch_unit_ct: f64,
    /// Pitch difference that costs nothing (cents).
    pub pitch_free_ct: f64,
    /// Whether the waveform term is on.
    pub wave: bool,
    /// The waveform unit: this much odd-share difference beyond [`wave_free`](Self::wave_free) is one guard unit
    /// (`sound/1`'s 0.25).
    pub wave_unit: f64,
    /// Odd-share difference that costs nothing.
    pub wave_free: f64,
    /// The most guard units counted.
    pub cap: f64,
    /// Guard units charged when the clip has a pitch and the candidate has none (see the [module docs](self)); 0 is
    /// `sound/1`'s rule.
    pub pitch_missing: f64,
}

impl Default for GuardCfg {
    /// The measured setting (docs/s2a-templates.md, "Why the objective overshoots"): the pitch term in `sound/1`'s
    /// unit (25 ct), no free band, no cap, 0.1 of the objective per unit, a missing pitch charged like an octave (48
    /// units), and no waveform term. An octave costs 4.8, far above any log-mel gain a search finds (0.003 to 0.2 on
    /// the pairs that fell), while the reading's own jitter (a few cents) costs about 0.01.
    fn default() -> Self {
        GuardCfg {
            weight: 0.1,
            pitch_unit_ct: 25.0,
            pitch_free_ct: 0.0,
            wave: false,
            wave_unit: 0.25,
            wave_free: 0.0,
            cap: f64::INFINITY,
            pitch_missing: 48.0,
        }
    }
}

/// What the guard reads from one clip.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GuardReadings {
    /// f0 in cents re A4 (YIN's, else the tonal pitch).
    pub pitch_ct: Option<f64>,
    /// The odd share of the harmonic energy above the fundamental over the held part, 0–1.
    pub odd_share: Option<f64>,
}

/// The guard of one create target: the clip's readings and the settings. Immutable and shareable between workers.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipGuard {
    sample_rate: f64,
    timing: NoteTiming,
    target: GuardReadings,
    cfg: GuardCfg,
}

impl ClipGuard {
    /// The guard of the clip `mid` at `sample_rate`, its first note at `timing`.
    #[must_use]
    pub fn from_audio(
        mid: &[f32],
        timing: NoteTiming,
        sample_rate: f64,
        cfg: GuardCfg,
    ) -> ClipGuard {
        let mut w = GuardWorker::new(sample_rate);
        let target = w.read(mid, timing, cfg.wave);
        ClipGuard {
            sample_rate,
            timing,
            target,
            cfg,
        }
    }

    /// The guard of a create target: its clip, its rate and its performance's first note.
    #[must_use]
    pub fn from_target(target: &crate::create::Target, cfg: GuardCfg) -> ClipGuard {
        ClipGuard::from_audio(
            &target.audio,
            crate::eval::note_timing(&target.performance()),
            f64::from(target.sample_rate),
            cfg,
        )
    }

    /// The clip's own readings.
    #[must_use]
    pub fn target(&self) -> GuardReadings {
        self.target
    }

    /// The settings.
    #[must_use]
    pub fn cfg(&self) -> &GuardCfg {
        &self.cfg
    }

    /// A worker: its own describer and FFT plans, so one per thread.
    #[must_use]
    pub fn worker(&self) -> GuardWorker {
        GuardWorker::new(self.sample_rate)
    }

    /// The pitch and waveform terms of a candidate's readings, in guard units (uncapped).
    #[must_use]
    pub fn terms(&self, answer: &GuardReadings) -> (f64, f64) {
        let term = |t: Option<f64>, a: Option<f64>, free: f64, unit: f64| match (t, a) {
            (Some(t), Some(a)) => ((a - t).abs() - free).max(0.0) / unit,
            _ => 0.0,
        };
        let c = &self.cfg;
        let pitch = match (self.target.pitch_ct, answer.pitch_ct) {
            (Some(_), None) => c.pitch_missing,
            (t, a) => term(t, a, c.pitch_free_ct, c.pitch_unit_ct),
        };
        let wave = if c.wave {
            term(
                self.target.odd_share,
                answer.odd_share,
                c.wave_free,
                c.wave_unit,
            )
        } else {
            0.0
        };
        (pitch, wave)
    }

    /// The penalty of a candidate's render `mid` (the job's performance at the clip's rate), in objective units.
    pub fn penalty(&self, worker: &mut GuardWorker, mid: &[f32]) -> f64 {
        let r = worker.read(mid, self.timing, self.cfg.wave);
        let (p, w) = self.terms(&r);
        let units = (p + w).min(self.cfg.cap);
        if units.is_finite() {
            self.cfg.weight * units
        } else {
            0.0
        }
    }
}

/// Reads clips for a [`ClipGuard`]; give each thread its own.
pub struct GuardWorker {
    sample_rate: f64,
    describer: Describer,
    planner: FftPlanner,
}

impl GuardWorker {
    fn new(sample_rate: f64) -> GuardWorker {
        GuardWorker {
            sample_rate,
            describer: Describer::with_path(sample_rate, FftPath::Scalar),
            planner: FftPlanner::new(FftPath::Scalar),
        }
    }

    /// The readings of `mid` (a clip the analysis refuses, or a silent one, has none). Without the waveform term the
    /// pitch comes from [`Describer::pitch_only`] (the same bits as the full analysis, at about a third of its
    /// cost), and the full analysis runs only when YIN finds no pitch, for the tonal pitch.
    pub fn read(&mut self, mid: &[f32], timing: NoteTiming, wave: bool) -> GuardReadings {
        let cents = |f: f64| 1200.0 * libm::log2(f / 440.0);
        if !wave
            && let Some(f0) = self
                .describer
                .pitch_only(mid)
                .map(|p| p.f0_hz)
                .filter(|f| f.is_finite() && *f > 0.0)
        {
            return GuardReadings {
                pitch_ct: Some(cents(f0)),
                odd_share: None,
            };
        }
        let want = Want {
            spectrum: false,
            noise: true,
            loudness: false,
        };
        let Ok(d) = self.describer.describe_some(mid, timing, want) else {
            return GuardReadings::default();
        };
        if d.silent {
            return GuardReadings::default();
        }
        let f0 = d
            .pitch
            .as_ref()
            .map(|p| p.f0_hz)
            .or(d.tonal.as_ref().map(|t| t.f0_hz))
            .filter(|f| f.is_finite() && *f > 0.0);
        let mut odd_share = None;
        if wave && let (Some(f0), Some(e)) = (f0, d.envelope) {
            let sr = self.sample_rate;
            let to_sample = |s: f64| ((s * sr) as usize).min(mid.len());
            let from = to_sample(timing.on_s) + ((e.attack_ms.max(30.0) / 1000.0) * sr) as usize;
            let to = timing.off_s.map_or(mid.len(), to_sample);
            odd_share =
                harmonics::measure(&mut self.planner, mid, sr, f0, (from, to)).map(|h| h.odd_share);
        }
        GuardReadings {
            pitch_ct: f0.map(cents),
            odd_share,
        }
    }
}

impl core::fmt::Debug for GuardWorker {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("GuardWorker").finish_non_exhaustive()
    }
}
