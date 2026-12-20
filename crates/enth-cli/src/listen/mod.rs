//! **Lane AUD (2026-12-14).** The listening-clip core behind `enth audition` and `enth create --listen`: fair,
//! labelled clips that an audio-capable model (or a person) can hear side by side. Pure functions, no I/O: the
//! commands read, render and write; this turns audio into clips and readings.
//!
//! What a real session showed (docs/agent-feedback-backlog.md, "Short, labeled A/B previews"): an audio model in an
//! exec tool hears a clip passed as `data:audio/wav;base64,…` when it is **mono 16-bit PCM WAV at 24 kHz** (32 kHz
//! worked too; a 44.1 kHz stereo try was dropped), a few seconds to about 27 s long, reference and candidate in one
//! call. It zoomed into a band with two 2-pole high-passes, listened to the side channel for width and reverb, and
//! read a small table beside each listen. And louder sounds better and brighter, so a fair A/B is level-matched.
//!
//! Every clip of one call goes through the same steps, in this order:
//!
//! 1. **The view** at the source's own rate: the mid, the mean of the channels (`(L + R) / 2`), or with
//!    [`View::Side`] the side `(L − R) / 2` (silent for a mono source).
//! 2. **The window**: the same length for every clip, from each source's own start; a source that ends inside it is
//!    followed by silence. A [`FADE_MS`] half-cosine fade-in where the window starts inside the source's sound (a
//!    cut), and a fade-out at the end where the source fills the window (the sound is cut there): a cut never clicks,
//!    and a patch's attack at its first frame is never faded.
//! 3. **The rate**: [`resample`] to the clip rate, one linear-phase filter for every clip, so onsets stay aligned.
//! 4. **The band** ([`band`]), when asked.
//! 5. **The level**: BS.1770-4 integrated loudness (`enth_challenge::loudness::integrated_lufs`, the scorer's own,
//!    bit-exact everywhere) of each clip **as heard** (view, band, rate). Matched: each clip gains
//!    [`TARGET_LUFS`]` − lufs` (a boost at most [`MAX_BOOST_DB`]); then `extra_db` on every clip; then, if any clip's
//!    sample peak would pass [`CEILING_DBFS`], one common cut for all, so the match holds and nothing clips. Unmatched:
//!    only `extra_db` and the common cut. The original level and the gain are reported, never lost.
//! 6. **16-bit PCM**: `round(x · 32767)`, clamped (no dither: it would need a seed, and at −20 LUFS the rounding is
//!    about 75 dB below the clip). The level of the samples written is measured again (`out`).
//!
//! Deterministic: `f64` arithmetic in a fixed order, transcendentals from the pinned `libm`; the same inputs give the
//! same bytes on every run, machine and thread count.

pub mod band;
pub mod resample;

use enth_challenge::loudness::integrated_lufs;
use enth_dsp::util::math;

pub use band::Band;

/// The clip rate unless `--rate` says otherwise: what an audio model was heard to accept.
pub const DEFAULT_RATE: u32 = 24_000;
/// Rates an audio model accepted in a real session (2026-12-13).
pub const PROVEN_RATES: [u32; 2] = [24_000, 32_000];
/// The lowest and highest clip rates.
pub const MIN_RATE: u32 = 8_000;
/// See [`MIN_RATE`].
pub const MAX_RATE: u32 = 48_000;
/// The loudness every matched clip is brought to (LUFS): the reference script's −20 dBFS RMS level, 3 dB above the
/// scorer's −23 so a band view is plainly audible.
pub const TARGET_LUFS: f64 = -20.0;
/// The largest boost the match applies (dB); a quieter clip stays quieter and a note says so.
pub const MAX_BOOST_DB: f64 = 40.0;
/// No sample of any clip passes this (dBFS): one common cut for all clips keeps the match.
pub const CEILING_DBFS: f64 = -1.0;
/// The fades at a cut window's edges (ms).
pub const FADE_MS: f64 = 2.0;
/// The silence between parts of a joined clip unless `--gap` says otherwise (s).
pub const DEFAULT_GAP_S: f64 = 0.6;
/// The measure the match uses, as the output names it.
pub const MEASURE: &str =
    "BS.1770-4 integrated loudness (LUFS: K-weighted, gated) of each clip as heard";
/// 16-bit full scale.
const FULL_SCALE: f64 = 32_767.0;

/// Which signal a clip carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// The mean of the channels: what a mono speaker plays.
    Mid,
    /// `(L − R) / 2`: what is only in the sides (width, reverb, chorus).
    Side,
}

impl View {
    /// Its name in the output.
    pub const fn name(self) -> &'static str {
        match self {
            View::Mid => "mid",
            View::Side => "side",
        }
    }
}

/// How every clip of one call is made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// The clip rate (Hz).
    pub rate: u32,
    /// The window (s): every clip is this long.
    pub window_s: f64,
    /// Mid or side.
    pub view: View,
    /// The ear zoom, if any.
    pub band: Option<Band>,
    /// Level-match the clips ([`TARGET_LUFS`]).
    pub matched: bool,
    /// Extra dB on every clip.
    pub extra_db: f64,
    /// Join the clips into one with this much silence between them (s).
    pub gap_s: Option<f64>,
}

/// One source's audio, as a command read or rendered it.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    /// Its label (for notes).
    pub label: String,
    /// One buffer per channel, all the same length.
    pub channels: Vec<Vec<f32>>,
    /// Their rate (Hz, at least 4 kHz).
    pub rate: u32,
    /// The window's first frame.
    pub start: usize,
    /// The window starts inside the source's sound (a cut into a file or a render): fade in.
    pub cut_in: bool,
}

/// A level reading.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Level {
    /// Integrated loudness (LUFS); `None` when silent (at or below −70 LUFS).
    pub lufs: Option<f64>,
    /// The largest absolute sample (dBFS); `None` when every sample is 0.
    pub peak_dbfs: Option<f64>,
}

/// One finished clip.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    /// The source's seconds inside the window (less than the window when it ends inside it).
    pub source_s: f64,
    /// Whether it was faded in (the window starts inside the sound).
    pub fade_in: bool,
    /// Whether it was faded out (the source fills the window).
    pub fade_out: bool,
    /// The source's mid over the window, full band, at its own rate, before any gain.
    pub original: Level,
    /// The clip as heard (view, band, clip rate) before the gain: what the match measures.
    pub heard: Level,
    /// The gain applied (dB): the match, the extra dB and the common cut.
    pub gain_db: f64,
    /// The level of the 16-bit samples written.
    pub out: Level,
    /// The samples.
    pub pcm: Vec<i16>,
}

/// The clips joined into one (`--concat`).
#[derive(Clone, Debug, PartialEq)]
pub struct Joined {
    /// Where each part starts (s).
    pub at_s: Vec<f64>,
    /// The silence between parts (s).
    pub gap_s: f64,
    /// The samples.
    pub pcm: Vec<i16>,
}

/// What [`make`] gives.
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    /// The clips, in source order.
    pub clips: Vec<Clip>,
    /// The joined clip, with `gap_s`.
    pub joined: Option<Joined>,
    /// The common cut (dB, 0 or below) every clip got so that none passes the ceiling.
    pub cut_db: f64,
    /// What a listener should know.
    pub notes: Vec<String>,
}

fn db(x: f64) -> Option<f64> {
    (x > 0.0).then(|| 20.0 * math::log10(x))
}

fn peak(x: &[f32]) -> f64 {
    x.iter().fold(0.0f64, |m, v| m.max(f64::from(v.abs())))
}

fn level(x: &[f32], rate: u32) -> Level {
    Level {
        lufs: integrated_lufs(x, rate),
        peak_dbfs: db(peak(x)),
    }
}

/// The frames of `seconds` at `rate`, rounded.
pub fn frames(seconds: f64, rate: u32) -> usize {
    enth_import::asset::frames(seconds, rate)
}

/// The view of a source over its window at its own rate: `frames` samples, zeros past its end.
fn view_of(src: &Source, view: View, frames: usize) -> (Vec<f64>, Vec<f32>, usize) {
    let len = src.channels.first().map_or(0, Vec::len);
    let n = len.saturating_sub(src.start).min(frames);
    let ch = src.channels.len().max(1) as f64;
    let at = |c: usize, i: usize| f64::from(src.channels[c][src.start + i]);
    let mut out = vec![0.0f64; frames];
    let mut mid = vec![0.0f32; n];
    for i in 0..n {
        let mut s = 0.0f64;
        for c in 0..src.channels.len() {
            s += at(c, i);
        }
        let m = s / ch;
        mid[i] = m as f32;
        out[i] = match view {
            View::Mid => m,
            View::Side if src.channels.len() >= 2 => 0.5 * (at(0, i) - at(1, i)),
            View::Side => 0.0,
        };
    }
    (out, mid, n)
}

/// A half-cosine ramp over `n` samples, applied from the start (`rising`) or at the end of `x[..len]`.
fn fade(x: &mut [f64], len: usize, n: usize, rising: bool) {
    let n = n.min(len);
    for i in 0..n {
        let g = 0.5 - 0.5 * math::cos(core::f64::consts::PI * (i as f64 + 0.5) / n as f64);
        let at = if rising { i } else { len - 1 - i };
        x[at] *= g;
    }
}

fn to_pcm(x: &[f32], gain_db: f64) -> Vec<i16> {
    let amp = math::pow(10.0, gain_db / 20.0);
    x.iter()
        .map(|v| {
            (f64::from(*v) * amp * FULL_SCALE)
                .round()
                .clamp(-FULL_SCALE - 1.0, FULL_SCALE) as i16
        })
        .collect()
}

fn pcm_level(pcm: &[i16], rate: u32) -> Level {
    let x: Vec<f32> = pcm
        .iter()
        .map(|s| (f64::from(*s) / FULL_SCALE) as f32)
        .collect();
    level(&x, rate)
}

/// Make the clips of one call ([module docs](self)). `sources` are in output order.
pub fn make(sources: &[Source], s: &Settings) -> Made {
    let out_frames = frames(s.window_s, s.rate);
    let mut notes = Vec::new();
    // Steps 1 to 4: the view, the window, the rate, the band.
    let mut heard: Vec<(Vec<f32>, Clip)> = Vec::with_capacity(sources.len());
    for src in sources {
        let win = frames(s.window_s, src.rate);
        let (mut x, mid, n) = view_of(src, s.view, win);
        let original = level(&mid, src.rate);
        let fade_n = frames(FADE_MS / 1000.0, src.rate).max(1);
        let fade_in = src.cut_in && n > 0;
        let fade_out = n == win && n > 0;
        if fade_in {
            fade(&mut x, n, fade_n, true);
        }
        if fade_out {
            fade(&mut x, n, fade_n, false);
        }
        let source_s = n as f64 / f64::from(src.rate);
        if n == 0 {
            notes.push(format!(
                "{}: nothing of it is in the window (it ends before its start)",
                src.label
            ));
        } else if n < win {
            notes.push(format!(
                "{}: it ends {source_s:.2} s into the {:.2} s window; silence follows",
                src.label, s.window_s
            ));
        }
        if s.view == View::Side && src.channels.len() < 2 {
            notes.push(format!("{}: mono, so its side is silent", src.label));
        }
        let y = resample::resample(&x, src.rate, s.rate, out_frames);
        let mut clip: Vec<f32> = y.iter().map(|v| *v as f32).collect();
        if let Some(b) = s.band {
            band::apply(&mut clip, b, s.rate);
        }
        let h = level(&clip, s.rate);
        heard.push((
            clip,
            Clip {
                source_s,
                fade_in,
                fade_out,
                original,
                heard: h,
                gain_db: 0.0,
                out: Level::default(),
                pcm: Vec::new(),
            },
        ));
    }
    // Step 5: the gains, then one common cut.
    for ((_, c), src) in heard.iter_mut().zip(sources) {
        let mut g = 0.0;
        match c.heard.lufs {
            None => notes.push(format!(
                "{}: silent in this view (below -70 LUFS); left as is",
                src.label
            )),
            Some(l) if s.matched => {
                g = TARGET_LUFS - l;
                if g > MAX_BOOST_DB {
                    notes.push(format!(
                        "{}: it needed {g:.1} dB to reach {TARGET_LUFS} LUFS; boosted {MAX_BOOST_DB} dB only, so it stays {:.1} dB quieter than the others",
                        src.label,
                        g - MAX_BOOST_DB
                    ));
                    g = MAX_BOOST_DB;
                }
            }
            Some(_) => {}
        }
        c.gain_db = g + s.extra_db;
    }
    let worst = heard
        .iter()
        .filter_map(|(_, c)| c.heard.peak_dbfs.map(|p| p + c.gain_db))
        .fold(f64::NEG_INFINITY, f64::max);
    let cut_db = if worst > CEILING_DBFS {
        CEILING_DBFS - worst
    } else {
        0.0
    };
    if cut_db < 0.0 {
        notes.push(format!(
            "every clip was lowered {:.1} dB more so that none passes {CEILING_DBFS} dBFS (the match holds)",
            -cut_db
        ));
    }
    // Step 6: 16-bit samples, and their level.
    let clips: Vec<Clip> = heard
        .into_iter()
        .map(|(x, mut c)| {
            c.gain_db += cut_db;
            c.pcm = to_pcm(&x, c.gain_db);
            c.out = pcm_level(&c.pcm, s.rate);
            c
        })
        .collect();
    let joined = s.gap_s.map(|gap_s| {
        let gap = frames(gap_s, s.rate);
        let mut pcm = Vec::with_capacity(clips.len() * (out_frames + gap));
        let mut at_s = Vec::with_capacity(clips.len());
        for (i, c) in clips.iter().enumerate() {
            if i > 0 {
                pcm.resize(pcm.len() + gap, 0);
            }
            at_s.push(pcm.len() as f64 / f64::from(s.rate));
            pcm.extend_from_slice(&c.pcm);
        }
        Joined { at_s, gap_s, pcm }
    });
    Made {
        clips,
        joined,
        cut_db,
        notes,
    }
}

/// The bytes of a mono 16-bit PCM WAV: `RIFF`/`WAVE`, a 16-byte `fmt ` chunk, `data`. Nothing else, so every
/// reader takes it.
pub fn wav_bytes(pcm: &[i16], rate: u32) -> Vec<u8> {
    let data = (pcm.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + pcm.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for s in pcm {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// Standard base64 (RFC 4648, with padding).
pub fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, shift) in [18u32, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(char::from(ABC[((n >> shift) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A `data:` URI for a WAV's bytes: what an exec tool hands to an audio model as is.
pub fn data_uri(wav: &[u8]) -> String {
    format!("data:audio/wav;base64,{}", base64(wav))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f64, amp: f64, rate: u32, seconds: f64) -> Vec<f32> {
        (0..frames(seconds, rate))
            .map(|i| {
                (amp * math::sin(core::f64::consts::TAU * hz * i as f64 / f64::from(rate))) as f32
            })
            .collect()
    }

    fn settings() -> Settings {
        Settings {
            rate: DEFAULT_RATE,
            window_s: 1.0,
            view: View::Mid,
            band: None,
            matched: true,
            extra_db: 0.0,
            gap_s: None,
        }
    }

    fn src(label: &str, channels: Vec<Vec<f32>>, rate: u32) -> Source {
        Source {
            label: label.to_owned(),
            channels,
            rate,
            start: 0,
            cut_in: false,
        }
    }

    #[test]
    fn matched_clips_land_on_the_target_within_a_tenth_of_a_db() {
        let a = src("a", vec![tone(220.0, 0.8, 48_000, 1.2)], 48_000);
        let quiet = tone(1_000.0, 0.02, 44_100, 1.0);
        let b = src("b", vec![quiet.clone(), quiet], 44_100);
        let m = make(&[a, b], &settings());
        assert_eq!(m.clips.len(), 2);
        for c in &m.clips {
            assert_eq!(c.pcm.len(), 24_000);
            let out = c.out.lufs.unwrap();
            assert!((out - TARGET_LUFS).abs() < 0.1, "{out}");
            assert!(c.out.peak_dbfs.unwrap() <= CEILING_DBFS + 1e-9);
        }
        // The quiet one was boosted by about the difference.
        assert!(m.clips[1].gain_db > m.clips[0].gain_db + 25.0);
        assert!(m.clips[1].original.lufs.unwrap() < m.clips[0].original.lufs.unwrap() - 25.0);
    }

    #[test]
    fn the_same_input_gives_the_same_bytes() {
        let make_once = || {
            let a = src("a", vec![tone(220.0, 0.8, 48_000, 1.2)], 48_000);
            let b = src("b", vec![tone(330.0, 0.1, 32_000, 0.5)], 32_000);
            let m = make(&[a, b], &settings());
            m.clips
                .iter()
                .map(|c| wav_bytes(&c.pcm, 24_000))
                .collect::<Vec<_>>()
        };
        let first = make_once();
        // Real clips, not two empty lists: one per source, each half a second at least (16-bit, 24 kHz).
        assert_eq!(first.len(), 2);
        assert!(
            first.iter().all(|wav| wav.len() > 24_000),
            "{:?}",
            first.iter().map(Vec::len).collect::<Vec<_>>()
        );
        assert_eq!(first, make_once());
    }

    #[test]
    fn a_hot_clip_lowers_every_clip_by_one_cut_and_the_match_holds() {
        // A square-ish wave has a low crest factor: at -20 LUFS a spiky one would peak above -1 dBFS.
        let mut spiky = vec![0.0f32; 48_000];
        for i in (0..48_000).step_by(4_800) {
            spiky[i] = 0.9;
        }
        let a = src("spiky", vec![spiky], 48_000);
        let b = src("tone", vec![tone(440.0, 0.3, 48_000, 1.0)], 48_000);
        let m = make(&[a, b], &settings());
        assert!(m.cut_db < 0.0, "{}", m.cut_db);
        let la = m.clips[0].out.lufs.unwrap();
        let lb = m.clips[1].out.lufs.unwrap();
        assert!((la - lb).abs() < 0.1, "{la} {lb}");
        assert!(m.notes.iter().any(|n| n.contains("lowered")));
        for c in &m.clips {
            assert!(c.out.peak_dbfs.unwrap() <= CEILING_DBFS + 0.01);
        }
    }

    #[test]
    fn unmatched_keeps_the_level_difference() {
        let s = Settings {
            matched: false,
            ..settings()
        };
        let a = src("a", vec![tone(440.0, 0.5, 48_000, 1.0)], 48_000);
        let b = src("b", vec![tone(440.0, 0.25, 48_000, 1.0)], 48_000);
        let m = make(&[a, b], &s);
        assert_eq!(m.clips[0].gain_db, 0.0);
        let d = m.clips[0].out.lufs.unwrap() - m.clips[1].out.lufs.unwrap();
        assert!((d - 6.02).abs() < 0.05, "{d}");
    }

    #[test]
    fn side_of_a_mono_source_is_silent_and_said() {
        let s = Settings {
            view: View::Side,
            ..settings()
        };
        let t = tone(440.0, 0.5, 48_000, 1.0);
        let inv: Vec<f32> = t.iter().map(|v| -v).collect();
        let wide = src("wide", vec![t.clone(), inv], 48_000);
        let mono = src("mono", vec![t], 48_000);
        let m = make(&[wide, mono], &s);
        assert!(m.clips[0].heard.lufs.is_some());
        assert_eq!(m.clips[1].heard.lufs, None);
        assert!(m.clips[1].pcm.iter().all(|v| *v == 0));
        assert!(m.notes.iter().any(|n| n.starts_with("mono: mono")));
        assert!(m.notes.iter().any(|n| n.contains("silent in this view")));
    }

    #[test]
    fn windows_pad_cut_and_fade_at_the_right_edges() {
        let t = tone(440.0, 0.5, 48_000, 2.5);
        // 1.000 27 s into a 440 Hz tone: not a zero crossing, so only the fade brings the first sample near 0.
        let late = Source {
            start: 48_013,
            cut_in: true,
            ..src("late", vec![t.clone()], 48_000)
        };
        let short = src("short", vec![tone(440.0, 0.5, 48_000, 0.5)], 48_000);
        let m = make(&[late, short], &settings());
        assert!(m.clips[0].fade_in && m.clips[0].fade_out);
        assert!(!m.clips[1].fade_in && !m.clips[1].fade_out);
        assert!((m.clips[1].source_s - 0.5).abs() < 1e-9);
        assert!(
            m.notes
                .iter()
                .any(|n| n.starts_with("short: it ends 0.50 s"))
        );
        // The second half of the short clip is silence (the resampler's tail aside).
        assert!(m.clips[1].pcm[13_000..].iter().all(|v| *v == 0));
        // A fade-in starts the cut clip near zero.
        assert!(m.clips[0].pcm[0].unsigned_abs() < 200);
    }

    #[test]
    fn joined_clips_have_their_parts_at_the_offsets() {
        let s = Settings {
            gap_s: Some(0.5),
            ..settings()
        };
        let a = src("a", vec![tone(440.0, 0.5, 48_000, 1.0)], 48_000);
        let b = src("b", vec![tone(660.0, 0.5, 48_000, 1.0)], 48_000);
        let m = make(&[a, b], &s);
        let j = m.joined.unwrap();
        assert_eq!(j.at_s, vec![0.0, 1.5]);
        assert_eq!(j.pcm.len(), 24_000 * 2 + 12_000);
        assert_eq!(&j.pcm[36_000..], m.clips[1].pcm.as_slice());
    }

    #[test]
    fn the_wav_header_says_mono_16_bit_at_the_rate() {
        let w = wav_bytes(&[0, 1, -1, 32_767], 24_000);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(w[4..8].try_into().unwrap()), 36 + 8);
        assert_eq!(&w[8..16], b"WAVEfmt ");
        assert_eq!(u16::from_le_bytes([w[20], w[21]]), 1, "PCM");
        assert_eq!(u16::from_le_bytes([w[22], w[23]]), 1, "channels");
        assert_eq!(u32::from_le_bytes(w[24..28].try_into().unwrap()), 24_000);
        assert_eq!(u16::from_le_bytes([w[34], w[35]]), 16, "bits");
        assert_eq!(&w[36..40], b"data");
        assert_eq!(w.len(), 44 + 8);
        let r = hound::WavReader::new(std::io::Cursor::new(&w)).unwrap();
        let spec = r.spec();
        assert_eq!(
            (spec.channels, spec.sample_rate, spec.bits_per_sample),
            (1, 24_000, 16)
        );
    }

    #[test]
    fn base64_matches_rfc_4648() {
        for (raw, enc) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(raw.as_bytes()), enc);
        }
        assert_eq!(base64(&[0xff, 0xfe, 0xfd]), "//79");
        assert!(data_uri(b"RIFF").starts_with("data:audio/wav;base64,UklGRg"));
    }
}
