//! An Ogg Vorbis stream's comment and setup headers, checked before `lewton` reads them (lane IMP, FXD's open items:
//! "any other unbounded allocation driven by a header field").
//!
//! lewton 0.10.2 sizes allocations from counts in these headers before it reads what they count, and an allocation
//! the system refuses aborts the process (in the plugin, the host with it):
//!
//! - the comment header's comment count: `Vec::with_capacity(count)` of `(String, String)`, 48 bytes each (206 GB for
//!   $2^{32}-1$), and its vendor and comment lengths, `vec![0; length]` each (up to 4 GiB);
//! - a codebook's lookup values, `Vec::with_capacity` of `u32` before the values are read ($2^{40}$ of them for a
//!   type-2 lookup of $2^{24}-1$ entries and 65,535 dimensions), and its vectors, entries times dimensions of `f32`
//!   (4.4 TB);
//! - a codebook's Huffman tree, about a hundred bytes per used entry: an ordered length list gives $2^{23}$ entries in a
//!   few bits, and a setup header may hold 256 codebooks.
//!
//! [`check`] reads the stream's first pages as the `ogg` crate does, takes the packets lewton takes for the two headers
//! (the first packet of the stream is the identification header; the next two of its serial are the comment and the
//! setup header), and walks them as lewton reads them. It refuses what libvorbis refuses (`lib/codebook.c`: the bits
//! of a codebook's dimensions and of its entries sum to at most 24; an ordered list's lengths are at most 32 and hold
//! at most $2^{length}$ entries each), any count larger than what is left of its packet, header packets over
//! [`MAX_HEADER_BYTES`] (claxon's own cap on a FLAC comment block is 10 MiB) and a setup header whose tables would take
//! more than [`SETUP_BUDGET`]. Every file libvorbis decodes passes; the fixture `tone.ogg` (libvorbis, 35 codebooks,
//! the largest 625 entries of 4 dimensions) needs 642,958 bytes of the budget.
//!
//! Where lewton would itself stop before such an allocation (a packet that ends early, a wrong sync pattern or lookup
//! type, a page the `ogg` crate refuses), the check stops too and lets lewton report it as before. A chained stream's
//! headers, which lewton reads only when the decode reaches them, are not checked here (docs/plugin.md, "Decoders").

use std::io::{ErrorKind, Read};

/// The largest comment or setup header read: 10 MiB, claxon's cap on a FLAC file's Vorbis comment block (a comment
/// header with cover art in it is a few megabytes).
pub const MAX_HEADER_BYTES: usize = 10 << 20;

/// The most memory a setup header's codebooks may make lewton allocate, as [`codebook`] estimates it: 64 MiB.
pub const SETUP_BUDGET: u64 = 64 << 20;

/// lewton's memory per used codebook entry, rounded up: the Huffman tree it builds holds about two boxed 32-byte nodes
/// per leaf (48 bytes each with the allocator's overhead) and four `u32` per leaf in its flattened form.
const TREE_BYTES: u64 = 160;

/// Why a stream's headers were not taken.
#[derive(Debug)]
pub enum Refused {
    /// The file could not be read (a stop shows up here too).
    Io(std::io::Error),
    /// What is wrong with the headers, in words.
    Headers(String),
}

impl From<std::io::Error> for Refused {
    fn from(e: std::io::Error) -> Self {
        Refused::Io(e)
    }
}

/// Checks the comment and setup headers of the Ogg Vorbis stream `r` reads from its current position (the file's
/// start), leaving `r` wherever the check stopped.
///
/// # Errors
/// [`Refused::Headers`] for headers lewton would size an allocation from beyond what they hold; [`Refused::Io`] for a
/// read that failed.
pub fn check(r: &mut impl Read) -> Result<(), Refused> {
    let mut stream: Option<u32> = None;
    let mut taken = 0usize;
    // The packet each serial has begun on an earlier page (only the stream's own once its serial is known).
    let mut open: Vec<(u32, Vec<u8>)> = Vec::new();
    while let Some(page) = next_page(r)? {
        if stream.is_some_and(|s| s != page.serial) {
            continue;
        }
        let at = open.iter().position(|(s, _)| *s == page.serial);
        let mut packet = match at {
            Some(i) if page.continued => open.swap_remove(i).1,
            Some(i) => {
                open.swap_remove(i);
                Vec::new()
            }
            None => Vec::new(),
        };
        let mut from = 0usize;
        for &lace in &page.lacing {
            let to = from + usize::from(lace);
            if packet.len() + (to - from) > MAX_HEADER_BYTES {
                return Err(Refused::Headers(format!(
                    "a header packet is over {} MiB",
                    MAX_HEADER_BYTES >> 20
                )));
            }
            packet.extend_from_slice(&page.body[from..to]);
            from = to;
            if lace < 255 {
                let done = std::mem::take(&mut packet);
                if stream.is_none() {
                    // The identification header: lewton reads nothing else unless it is one.
                    if !done.starts_with(b"\x01vorbis") {
                        return Ok(());
                    }
                    stream = Some(page.serial);
                    open.retain(|(s, _)| *s == page.serial);
                } else {
                    taken += 1;
                    if taken == 1 {
                        comment(&done).map_err(Refused::Headers)?;
                    } else {
                        return setup(&done).map(|_| ()).map_err(Refused::Headers);
                    }
                }
            }
        }
        // A page without lacing values goes on with the packet it continues (the `ogg` crate's rule).
        let goes_on = page.lacing.last().map_or(page.continued, |&l| l == 255);
        if goes_on {
            open.push((page.serial, packet));
        }
    }
    Ok(())
}

/// One Ogg page: its serial, whether it continues a packet, its lacing values and its body.
struct Page {
    serial: u32,
    continued: bool,
    lacing: Vec<u8>,
    body: Vec<u8>,
}

/// The next page as the `ogg` crate finds it: the first capture pattern `OggS` from here on, then its header, lacing
/// values and body; `None` at the end of the stream, or at a page the `ogg` crate refuses (a version other than 0, a
/// page cut short), after which lewton reads nothing.
fn next_page(r: &mut impl Read) -> Result<Option<Page>, Refused> {
    let mut last = [0u8; 4];
    let mut seen = 0usize;
    while seen < 4 || &last != b"OggS" {
        let mut b = [0u8; 1];
        if !fill(r, &mut b)? {
            return Ok(None);
        }
        last = [last[1], last[2], last[3], b[0]];
        seen += 1;
    }
    let mut head = [0u8; 23];
    if !fill(r, &mut head)? || head[0] != 0 {
        return Ok(None);
    }
    let serial = u32::from_le_bytes([head[10], head[11], head[12], head[13]]);
    let mut lacing = vec![0u8; usize::from(head[22])];
    if !fill(r, &mut lacing)? {
        return Ok(None);
    }
    let mut body = vec![0u8; lacing.iter().map(|&l| usize::from(l)).sum()];
    if !fill(r, &mut body)? {
        return Ok(None);
    }
    Ok(Some(Page {
        serial,
        continued: head[1] & 1 != 0,
        lacing,
        body,
    }))
}

/// Fills `buf`; false when the stream ends first.
fn fill(r: &mut impl Read, buf: &mut [u8]) -> Result<bool, Refused> {
    match r.read_exact(buf) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == ErrorKind::UnexpectedEof => Ok(false),
        Err(e) => Err(Refused::Io(e)),
    }
}

/// The comment header as lewton reads it (`read_header_comment`): a vendor string, a count, then that many comments,
/// each a 32-bit length and its bytes. lewton allocates each length and the count before it reads them.
fn comment(p: &[u8]) -> Result<(), String> {
    if !p.starts_with(b"\x03vorbis") {
        return Ok(());
    }
    let u32_at = |at: usize| {
        p.get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    let mut at = 7;
    let Some(vendor) = u32_at(at) else {
        return Ok(());
    };
    at += 4;
    if vendor > p.len() - at {
        return Err(format!(
            "the comment header's vendor string claims {vendor} bytes, and {} follow",
            p.len() - at
        ));
    }
    at += vendor;
    let Some(count) = u32_at(at) else {
        return Ok(());
    };
    at += 4;
    if count > (p.len() - at) / 4 {
        return Err(format!(
            "the comment header claims {count} comments, and {} bytes follow",
            p.len() - at
        ));
    }
    for _ in 0..count {
        let Some(length) = u32_at(at) else {
            return Ok(());
        };
        at += 4;
        if length > p.len() - at {
            return Err(format!(
                "a comment claims {length} bytes, and {} follow",
                p.len() - at
            ));
        }
        at += length;
    }
    Ok(())
}

/// A packet's bits, least significant first, as Vorbis packs them (lewton's `BitpackCursor`).
struct Bits<'a> {
    p: &'a [u8],
    at: u64,
}

impl Bits<'_> {
    fn left(&self) -> u64 {
        self.p.len() as u64 * 8 - self.at
    }

    /// The next `n` bits (at most 32), or `None` past the packet's end.
    fn read(&mut self, n: u32) -> Option<u64> {
        if self.left() < u64::from(n) {
            return None;
        }
        let mut v = 0u64;
        for k in 0..n {
            let byte = self.p[(self.at / 8) as usize];
            v |= u64::from((byte >> (self.at % 8)) & 1) << k;
            self.at += 1;
        }
        Some(v)
    }
}

/// The bits a value needs (Vorbis's `ilog`: 0 for 0).
fn ilog(v: u64) -> u32 {
    64 - v.leading_zeros()
}

/// The greatest `r` with `r^dims <= entries` (Vorbis's `lookup1_values`), as lewton computes it: for no dimensions it
/// gives `u32::MAX` (for any entries), for 32 or more 1 (0 without entries).
fn lookup1_values(entries: u64, dims: u64) -> u64 {
    if dims == 0 {
        return if entries == 0 { 0 } else { u64::from(u32::MAX) };
    }
    if dims >= 32 {
        return u64::from(entries > 0);
    }
    let fits = |r: u64| {
        let mut p = 1u64;
        for _ in 0..dims {
            match p.checked_mul(r) {
                Some(q) if q <= entries => p = q,
                _ => return false,
            }
        }
        true
    };
    let (mut lo, mut hi) = (0u64, entries.max(1));
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    lo
}

/// The setup header's codebooks as lewton reads them (`read_header_setup`, `read_codebook`), and what their tables
/// take ([`codebook`]); what follows them (floors, residues, mappings, modes) allocates by fields of at most 8 bits.
fn setup(p: &[u8]) -> Result<u64, String> {
    if !p.starts_with(b"\x05vorbis") {
        return Ok(0);
    }
    let mut b = Bits { p: &p[7..], at: 0 };
    let Some(count) = b.read(8) else {
        return Ok(0);
    };
    let mut cost = 0u64;
    for n in 0..=count {
        let Some(c) = codebook(&mut b).map_err(|why| format!("codebook {n} {why}"))? else {
            return Ok(cost);
        };
        cost += c;
        if cost > SETUP_BUDGET {
            return Err(format!(
                "its codebooks' tables would take more than {} MiB (codebook {n} brings them to {:.0} MiB)",
                SETUP_BUDGET >> 20,
                cost as f64 / f64::from(1 << 20)
            ));
        }
    }
    Ok(cost)
}

/// One codebook: the bytes lewton's tables for it take, roughly; `Ok(None)` where lewton stops by itself before any
/// allocation this check bounds (the packet ends, a wrong sync pattern or lookup type).
fn codebook(b: &mut Bits<'_>) -> Result<Option<u64>, String> {
    if b.read(24) != Some(0x56_4342) {
        return Ok(None);
    }
    let (Some(dims), Some(entries), Some(ordered)) = (b.read(16), b.read(24), b.read(1)) else {
        return Ok(None);
    };
    if ilog(dims) + ilog(entries) > 24 {
        return Err(format!(
            "has {dims} dimensions and {entries} entries; libvorbis reads a codebook whose two counts take at most 24 \
             bits together"
        ));
    }
    let used = if ordered == 0 {
        let Some(sparse) = b.read(1) else {
            return Ok(None);
        };
        // At least a bit an entry (5 without `sparse`): a list the packet cannot hold ends lewton's read by itself.
        let per_entry = if sparse == 1 { 1 } else { 5 };
        if entries * per_entry > b.left() {
            return Ok(None);
        }
        let mut used = 0u64;
        for _ in 0..entries {
            let present = if sparse == 1 { b.read(1) } else { Some(1) };
            match present {
                None => return Ok(None),
                Some(0) => {}
                Some(_) => {
                    if b.read(5).is_none() {
                        return Ok(None);
                    }
                    used += 1;
                }
            }
        }
        used
    } else {
        let Some(first) = b.read(5) else {
            return Ok(None);
        };
        let mut length = first + 1;
        let mut i = 0u64;
        while i < entries {
            let Some(num) = b.read(ilog(entries - i)) else {
                return Ok(None);
            };
            if length > 32 || num > entries - i || (num > 0 && (num - 1) >> (length - 1) > 1) {
                return Err(format!(
                    "gives {num} entries a codeword length of {length}; libvorbis reads at most 2^length of each \
                     length up to 32"
                ));
            }
            i += num;
            length += 1;
        }
        entries
    };
    let Some(lookup) = b.read(4) else {
        return Ok(None);
    };
    let (values, vectors) = match lookup {
        0 => (0, 0),
        1 | 2 => {
            let (Some(_), Some(_), Some(bits), Some(_)) =
                (b.read(32), b.read(32), b.read(4), b.read(1))
            else {
                return Ok(None);
            };
            let values = if lookup == 1 {
                lookup1_values(entries, dims)
            } else {
                entries * dims
            };
            let need = values.saturating_mul(bits + 1);
            if need > b.left() {
                return Err(format!(
                    "claims {values} lookup values of {} bits, and {} bits are left",
                    bits + 1,
                    b.left()
                ));
            }
            b.at += need;
            (values, entries * dims)
        }
        _ => return Ok(None),
    };
    Ok(Some(entries + TREE_BYTES * used + 4 * values + 4 * vectors))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup1_values_is_the_greatest_root() {
        assert_eq!(lookup1_values(81, 4), 3);
        assert_eq!(lookup1_values(80, 4), 2);
        assert_eq!(lookup1_values(625, 4), 5);
        assert_eq!(lookup1_values(289, 2), 17);
        assert_eq!(lookup1_values(290, 2), 17);
        assert_eq!(lookup1_values(1, 1), 1);
        assert_eq!(lookup1_values(0, 3), 0);
        assert_eq!(lookup1_values(1 << 24, 1), 1 << 24);
        assert_eq!(lookup1_values((1 << 24) - 1, 31), 1);
        assert_eq!(lookup1_values((1 << 24) - 1, 65_535), 1);
        assert_eq!(lookup1_values(5, 0), u64::from(u32::MAX));
        assert_eq!(lookup1_values(0, 0), 0);
    }

    #[test]
    #[allow(
        clippy::disallowed_methods,
        reason = "the test reads a decoder fixture"
    )]
    fn the_fixture_s_headers_pass_well_within_the_budget() {
        let b = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../enth-plugin/tests/fixtures/create/tone.ogg"
        ))
        .unwrap();
        // Its second page holds the comment (64 bytes) and setup (3,189 bytes) headers.
        let body = 58 + 27 + 14;
        assert_eq!(comment(&b[body..body + 64]), Ok(()));
        let setup_bytes = &b[body + 64..body + 64 + 3_189];
        assert_eq!(setup(setup_bytes), Ok(642_958));
        assert!(check(&mut std::io::Cursor::new(&b)).is_ok());
    }

    #[test]
    fn a_comment_header_holds_what_it_counts() {
        let header = |vendor: u32, count: u32, comments: &[(u32, &[u8])]| {
            let mut p = b"\x03vorbis".to_vec();
            p.extend_from_slice(&vendor.to_le_bytes());
            p.extend(std::iter::repeat_n(b'v', vendor.min(64) as usize));
            p.extend_from_slice(&count.to_le_bytes());
            for (len, text) in comments {
                p.extend_from_slice(&len.to_le_bytes());
                p.extend_from_slice(text);
            }
            p.push(1);
            p
        };
        assert_eq!(comment(&header(5, 1, &[(7, b"TITLE=a")])), Ok(()));
        assert_eq!(comment(&header(0, 0, &[])), Ok(()));
        let e = comment(&header(0, u32::MAX, &[])).unwrap_err();
        assert!(e.contains("4294967295 comments"), "{e}");
        let e = comment(&header(u32::MAX - 16, 0, &[])).unwrap_err();
        assert!(e.contains("vendor string"), "{e}");
        let e = comment(&header(5, 1, &[(1 << 30, b"A=b")])).unwrap_err();
        assert!(e.contains("a comment claims 1073741824 bytes"), "{e}");
        // Cut short: lewton reports it itself, after no allocation this bounds.
        assert_eq!(comment(b"\x03vorbis\x00\x00"), Ok(()));
        assert_eq!(comment(b"\x01vorbis"), Ok(()));
    }
}
