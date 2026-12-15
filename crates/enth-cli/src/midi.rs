//! A Standard MIDI File reader (lane PRF): the chunks, variable-length quantities, running status, meta and system
//! exclusive events of SMF formats 0 and 1, and the tempo map that turns ticks into seconds. Written here rather than
//! taken from a crate: the reader is small, and when it was written the one maintained pure-Rust reader (`midly`) was
//! under a licence `deny.toml` did not list (the Unlicense, allowed since; ADR-0004). It stays: it is tested here and
//! times events exactly the way `enth perf from-midi` needs.
//!
//! Times are exact: a tick's time is the sum of `ticks * microseconds per quarter note` over the tempo map's
//! segments, in integers, divided once at the end (`ticks / division` per quarter note; SMPTE divisions are seconds
//! per tick directly). Format 2 (independent sequences) is refused: its tracks share no time line.

use std::fmt;

/// What a file's ticks count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Division {
    /// Ticks per quarter note (the tempo map sets the quarter note's length).
    Ticks(u16),
    /// SMPTE: frames per second (24, 25, 29 for 29.97 drop-frame, 30) and ticks per frame.
    Smpte { fps: u8, ticks_per_frame: u8 },
}

impl fmt::Display for Division {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Division::Ticks(t) => write!(f, "{t} ticks per quarter note"),
            Division::Smpte {
                fps,
                ticks_per_frame,
            } => write!(f, "SMPTE {fps} fps, {ticks_per_frame} ticks per frame"),
        }
    }
}

/// A channel message or the meta and system events the converter names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A note-on with a velocity of 1 to 127 (a note-on at velocity 0 is read as a note-off).
    NoteOn { channel: u8, key: u8, vel: u8 },
    /// A note-off.
    NoteOff { channel: u8, key: u8 },
    /// A control change.
    Cc { channel: u8, cc: u8, value: u8 },
    /// Pitch bend, the 14-bit value (8192 the centre).
    Bend { channel: u8, value: u16 },
    /// A program change.
    Program { channel: u8 },
    /// Channel pressure (aftertouch), 7-bit.
    ChannelPressure { channel: u8, value: u8 },
    /// Polyphonic key pressure on `key`, 7-bit.
    KeyPressure { channel: u8, key: u8, value: u8 },
    /// A tempo meta event: microseconds per quarter note.
    Tempo(u32),
    /// A meta event other than the tempo, the track name and the end of track (its type byte).
    Meta(u8),
    /// A system exclusive message.
    Sysex,
}

/// One event at its absolute tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    /// Ticks from the start of the track.
    pub tick: u64,
    /// What it is.
    pub kind: Kind,
}

/// One track.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Track {
    /// Its name (meta event 3), if it has one.
    pub name: Option<String>,
    /// Its events in file order.
    pub events: Vec<Event>,
}

/// A parsed file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Smf {
    /// 0 (one track) or 1 (tracks played together).
    pub format: u16,
    /// What a tick is.
    pub division: Division,
    /// The tracks.
    pub tracks: Vec<Track>,
}

/// The tempo a file has before its first tempo event: 120 beats per minute.
pub const DEFAULT_TEMPO_US: u32 = 500_000;

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn byte(&mut self) -> Result<u8, String> {
        let b = *self
            .bytes
            .get(self.at)
            .ok_or_else(|| format!("the file ends inside a chunk at byte {}", self.at))?;
        self.at += 1;
        Ok(b)
    }

    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self
            .at
            .checked_add(n)
            .filter(|e| *e <= self.bytes.len())
            .ok_or_else(|| {
                format!(
                    "a length of {n} bytes at byte {} runs past the end",
                    self.at
                )
            })?;
        let s = &self.bytes[self.at..end];
        self.at = end;
        Ok(s)
    }

    /// A variable-length quantity: at most 4 bytes, 7 bits each.
    fn vlq(&mut self) -> Result<u32, String> {
        let mut v = 0u32;
        for _ in 0..4 {
            let b = self.byte()?;
            v = (v << 7) | u32::from(b & 0x7f);
            if b & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err(format!(
            "a variable-length number longer than 4 bytes at byte {}",
            self.at
        ))
    }
}

fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

/// Parse a Standard MIDI File.
pub fn parse(bytes: &[u8]) -> Result<Smf, String> {
    if bytes.len() < 14 || &bytes[..4] != b"MThd" {
        return Err("not a Standard MIDI File (no MThd header)".to_owned());
    }
    let head_len = be32(&bytes[4..8]) as usize;
    if head_len < 6 || bytes.len() < 8 + head_len {
        return Err("the MThd header is too short".to_owned());
    }
    let format = u16::from_be_bytes([bytes[8], bytes[9]]);
    let count = u16::from_be_bytes([bytes[10], bytes[11]]);
    let div = u16::from_be_bytes([bytes[12], bytes[13]]);
    let division = if div & 0x8000 == 0 {
        if div == 0 {
            return Err("the division is 0 ticks per quarter note".to_owned());
        }
        Division::Ticks(div)
    } else {
        let fps = (-((div >> 8) as u8 as i8)) as u8;
        let ticks_per_frame = (div & 0xff) as u8;
        if !matches!(fps, 24 | 25 | 29 | 30) || ticks_per_frame == 0 {
            return Err(format!(
                "an SMPTE division of {fps} fps and {ticks_per_frame} ticks per frame"
            ));
        }
        Division::Smpte {
            fps,
            ticks_per_frame,
        }
    };
    match format {
        0 | 1 => {}
        2 => {
            return Err(
                "format 2 (independent sequences) has no common time line; export format 0 or 1"
                    .to_owned(),
            );
        }
        other => return Err(format!("unknown SMF format {other}")),
    }
    let mut r = Reader {
        bytes,
        at: 8 + head_len,
    };
    let mut tracks = Vec::with_capacity(usize::from(count));
    while r.at + 8 <= bytes.len() && tracks.len() < usize::from(count) {
        let id = r.take(4)?.to_owned();
        let len = be32(r.take(4)?) as usize;
        let body = r.take(len)?;
        if id == b"MTrk" {
            tracks.push(parse_track(body)?);
        }
        // Any other chunk type is skipped, as the standard asks.
    }
    if tracks.len() < usize::from(count) {
        return Err(format!(
            "the header announces {count} tracks and the file holds {}",
            tracks.len()
        ));
    }
    Ok(Smf {
        format,
        division,
        tracks,
    })
}

fn parse_track(body: &[u8]) -> Result<Track, String> {
    let mut r = Reader { bytes: body, at: 0 };
    let mut track = Track::default();
    let mut tick = 0u64;
    let mut running: Option<u8> = None;
    while r.at < body.len() {
        tick += u64::from(r.vlq()?);
        let first = r.byte()?;
        let kind = match first {
            0xff => {
                let ty = r.byte()?;
                let len = r.vlq()? as usize;
                let data = r.take(len)?;
                running = None;
                match ty {
                    0x2f => break,
                    0x51 if len == 3 => Some(Kind::Tempo(
                        (u32::from(data[0]) << 16) | (u32::from(data[1]) << 8) | u32::from(data[2]),
                    )),
                    0x03 => {
                        if track.name.is_none() {
                            track.name = Some(String::from_utf8_lossy(data).into_owned());
                        }
                        None
                    }
                    other => Some(Kind::Meta(other)),
                }
            }
            0xf0 | 0xf7 => {
                let len = r.vlq()? as usize;
                r.take(len)?;
                running = None;
                Some(Kind::Sysex)
            }
            0xf1..=0xfe => {
                return Err(format!(
                    "a system message 0x{first:02x} inside a track (only meta and sysex events belong there)"
                ));
            }
            _ => {
                let (status, d1) = if first & 0x80 != 0 {
                    running = Some(first);
                    (first, r.byte()?)
                } else {
                    let status = running.ok_or("a data byte with no running status")?;
                    (status, first)
                };
                let d2 = if matches!(status & 0xf0, 0xc0 | 0xd0) {
                    0
                } else {
                    r.byte()?
                };
                Some(channel_kind(status, d1, d2))
            }
        };
        if let Some(kind) = kind {
            track.events.push(Event { tick, kind });
        }
    }
    Ok(track)
}

/// The channel message with status byte `status` (`0x80..=0xef`) and data bytes `d1`, `d2` (`d2` unused by program
/// changes and channel pressure). A note-on at velocity 0 is a note-off.
fn channel_kind(status: u8, d1: u8, d2: u8) -> Kind {
    let channel = status & 0x0f;
    let (d1, d2) = (d1 & 0x7f, d2 & 0x7f);
    match status & 0xf0 {
        0x80 => Kind::NoteOff { channel, key: d1 },
        0x90 => match d2 {
            0 => Kind::NoteOff { channel, key: d1 },
            vel => Kind::NoteOn {
                channel,
                key: d1,
                vel,
            },
        },
        0xa0 => Kind::KeyPressure {
            channel,
            key: d1,
            value: d2,
        },
        0xb0 => Kind::Cc {
            channel,
            cc: d1,
            value: d2,
        },
        0xc0 => Kind::Program { channel },
        0xd0 => Kind::ChannelPressure { channel, value: d1 },
        _ => Kind::Bend {
            channel,
            value: u16::from(d1) | (u16::from(d2) << 7),
        },
    }
}

/// One complete message as REAPER's `MIDI_GetAllEvts` hands it out (lane CAP): a channel message with its status
/// byte, a meta event (`FF type data…`) or system exclusive (`F0 … F7`). `None` when it is too short for its status,
/// or a system real-time or common message (the performance carries none).
pub fn decode(msg: &[u8]) -> Option<Kind> {
    let (&status, rest) = msg.split_first()?;
    match status {
        0x80..=0xef => {
            let needs = if matches!(status & 0xf0, 0xc0 | 0xd0) {
                1
            } else {
                2
            };
            (rest.len() >= needs).then(|| {
                channel_kind(
                    status,
                    rest[0],
                    rest.get(1).copied().filter(|_| needs == 2).unwrap_or(0),
                )
            })
        }
        0xf0 | 0xf7 => Some(Kind::Sysex),
        0xff => {
            let ty = *rest.first()?;
            Some(match ty {
                0x51 if rest.len() >= 4 => Kind::Tempo(
                    (u32::from(rest[1]) << 16) | (u32::from(rest[2]) << 8) | u32::from(rest[3]),
                ),
                other => Kind::Meta(other),
            })
        }
        _ => None,
    }
}

/// The tempo map of a file: every tempo event of every track, in tick order (same-tick events in track order), with
/// the time each segment starts at in `tick * µs` units.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TempoMap {
    division: Division,
    /// `(tick, µs per quarter note, start in µs·ticks)`: the start is `Σ ticks · µs` of the segments before.
    segments: Vec<(u64, u32, u128)>,
}

impl TempoMap {
    /// The tempo map of `smf`.
    pub fn new(smf: &Smf) -> Self {
        let mut changes: Vec<(u64, u32)> = smf
            .tracks
            .iter()
            .flat_map(|t| t.events.iter())
            .filter_map(|e| match e.kind {
                Kind::Tempo(us) if us > 0 => Some((e.tick, us)),
                _ => None,
            })
            .collect();
        // A stable sort keeps the track order of same-tick events; the last one at a tick wins.
        changes.sort_by_key(|(t, _)| *t);
        let mut segments: Vec<(u64, u32, u128)> = vec![(0, DEFAULT_TEMPO_US, 0)];
        for (tick, us) in changes {
            let (t0, us0, acc0) = *segments.last().unwrap_or(&(0, DEFAULT_TEMPO_US, 0));
            if tick == t0 {
                if let Some(last) = segments.last_mut() {
                    last.1 = us;
                }
                continue;
            }
            let acc = acc0 + u128::from(tick - t0) * u128::from(us0);
            segments.push((tick, us, acc));
        }
        TempoMap {
            division: smf.division,
            segments,
        }
    }

    /// The time of `tick` in seconds.
    pub fn seconds(&self, tick: u64) -> f64 {
        match self.division {
            Division::Smpte {
                fps,
                ticks_per_frame,
            } => {
                // 29 is 29.97 drop-frame: 30000/1001 frames per second.
                let per_second = if fps == 29 {
                    30_000.0 / 1001.0
                } else {
                    f64::from(fps)
                } * f64::from(ticks_per_frame);
                tick as f64 / per_second
            }
            Division::Ticks(per_quarter) => {
                let i = self.segments.partition_point(|(t, ..)| *t <= tick) - 1;
                let (t0, us, acc) = self.segments[i];
                let total = acc + u128::from(tick - t0) * u128::from(us);
                total as f64 / (f64::from(per_quarter) * 1e6)
            }
        }
    }

    /// The tempo at `tick` in beats per minute (a quarter note to the beat).
    pub fn bpm_at(&self, tick: u64) -> f64 {
        let i = self.segments.partition_point(|(t, ..)| *t <= tick) - 1;
        60e6 / f64::from(self.segments[i].1)
    }

    /// The tempo at `seconds` in beats per minute.
    pub fn bpm_at_seconds(&self, seconds: f64) -> f64 {
        let i = self
            .segments
            .partition_point(|(t, ..)| self.seconds(*t) <= seconds)
            .max(1)
            - 1;
        60e6 / f64::from(self.segments[i].1)
    }

    /// How many tempo changes fall strictly inside `(from_s, to_s)` (a change at `from_s` is the window's tempo).
    pub fn changes_inside(&self, from_s: f64, to_s: f64) -> usize {
        self.segments
            .iter()
            .skip(1)
            .filter(|(t, ..)| {
                let s = self.seconds(*t);
                s > from_s && s < to_s
            })
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vlq(mut v: u32) -> Vec<u8> {
        let mut out = vec![(v & 0x7f) as u8];
        v >>= 7;
        while v > 0 {
            out.insert(0, (v & 0x7f) as u8 | 0x80);
            v >>= 7;
        }
        out
    }

    fn file(division: u16, tracks: &[Vec<u8>]) -> Vec<u8> {
        let mut out = b"MThd".to_vec();
        out.extend_from_slice(&6u32.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes());
        out.extend_from_slice(&(tracks.len() as u16).to_be_bytes());
        out.extend_from_slice(&division.to_be_bytes());
        for t in tracks {
            out.extend_from_slice(b"MTrk");
            out.extend_from_slice(&(t.len() as u32).to_be_bytes());
            out.extend_from_slice(t);
        }
        out
    }

    #[test]
    fn running_status_velocity_zero_and_meta_events() {
        let mut t = Vec::new();
        t.extend(vlq(0));
        t.extend([0xff, 0x03, 4]);
        t.extend(b"Bass");
        t.extend(vlq(0));
        t.extend([0x90, 60, 100]);
        // Running status: a second note-on, then a note-on at velocity 0 (a note-off).
        t.extend(vlq(240));
        t.extend([64, 90]);
        t.extend(vlq(240));
        t.extend([60, 0]);
        t.extend(vlq(0));
        t.extend([0xe1, 0x00, 0x60]);
        t.extend(vlq(200_000));
        t.extend([0xb1, 1, 127]);
        t.extend(vlq(0));
        t.extend([0xf0, 2, 0x7e, 0xf7]);
        t.extend(vlq(0));
        t.extend([0xff, 0x2f, 0]);
        let smf = parse(&file(480, &[t])).unwrap();
        let tr = &smf.tracks[0];
        assert_eq!(tr.name.as_deref(), Some("Bass"));
        let kinds: Vec<(u64, Kind)> = tr.events.iter().map(|e| (e.tick, e.kind)).collect();
        assert_eq!(
            kinds,
            vec![
                (
                    0,
                    Kind::NoteOn {
                        channel: 0,
                        key: 60,
                        vel: 100
                    }
                ),
                (
                    240,
                    Kind::NoteOn {
                        channel: 0,
                        key: 64,
                        vel: 90
                    }
                ),
                (
                    480,
                    Kind::NoteOff {
                        channel: 0,
                        key: 60
                    }
                ),
                (
                    480,
                    Kind::Bend {
                        channel: 1,
                        value: 0x60 << 7
                    }
                ),
                (
                    200_480,
                    Kind::Cc {
                        channel: 1,
                        cc: 1,
                        value: 127
                    }
                ),
                (200_480, Kind::Sysex),
            ]
        );
    }

    #[test]
    fn the_tempo_map_is_exact_across_changes() {
        let mut t = Vec::new();
        t.extend(vlq(0));
        t.extend([0xff, 0x51, 3, 0x07, 0xa1, 0x20]); // 500000 µs: 120 bpm
        t.extend(vlq(960));
        t.extend([0xff, 0x51, 3, 0x0a, 0x2c, 0x2b]); // 666667 µs: 90 bpm (rounded)
        t.extend(vlq(0));
        t.extend([0xff, 0x2f, 0]);
        let smf = parse(&file(480, &[t])).unwrap();
        let map = TempoMap::new(&smf);
        assert_eq!(map.seconds(480), 0.5);
        assert_eq!(map.seconds(960), 1.0);
        assert_eq!(map.seconds(1440), 1.0 + 666_667.0 / 1e6);
        assert_eq!(map.bpm_at(0), 120.0);
        assert_eq!(map.bpm_at(960), 60e6 / 666_667.0);
        assert_eq!(map.bpm_at_seconds(0.99), 120.0);
        assert_eq!(map.changes_inside(0.0, 2.0), 1);
        assert_eq!(map.changes_inside(1.0, 2.0), 0);
    }

    #[test]
    fn smpte_ticks_are_seconds_and_bad_files_are_refused() {
        let smf = parse(&file(0xe728, &[vec![0x00, 0xff, 0x2f, 0x00]])).unwrap(); // -25 fps, 40 ticks
        assert_eq!(
            smf.division,
            Division::Smpte {
                fps: 25,
                ticks_per_frame: 40
            }
        );
        assert_eq!(TempoMap::new(&smf).seconds(1000), 1.0);
        assert!(parse(b"RIFF....").is_err());
        let mut f2 = file(480, &[vec![0x00, 0xff, 0x2f, 0x00]]);
        f2[9] = 2;
        assert!(parse(&f2).unwrap_err().contains("format 2"));
        // A track that runs past its chunk.
        assert!(parse(&file(480, &[vec![0x00, 0x90, 60]])).is_err());
        // A data byte with no status before it.
        assert!(parse(&file(480, &[vec![0x00, 60, 100]])).is_err());
    }
}
