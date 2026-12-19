//! **Owner: lane CAP** (2026-12-14). A copy of a REAPER project set up for REAPER's own command-line render
//! (`reaper -renderproject COPY.rpp`) of one passage, as one of three sources (`enth rpp audition`; the I/O is in
//! `cmd/rpp_audition.rs`). Pure text: the project's lines are kept except the few named here, with its line endings.
//!
//! - **The render settings.** Every `RENDER_…` line of the project header and its `<RENDER_CFG` block are replaced
//!   by ours: the folder and file name, WAV 32-bit float ([`WAV_FLOAT_CFG`]), stereo at the given rate, the bounds
//!   given (`RENDER_RANGE 0 start end`), the master mix as the source (`RENDER_STEMS 0`), no tail, no dither, nothing
//!   added to the project.
//! - **The source.** [`Source::Mix`]: nothing else changes. [`Source::Track`]: the instance's track is soloed
//!   (`MUTESOLO`'s second field 1, "solo", not "in place", so its sends to other tracks are not heard) and every other
//!   track unsoloed, its solo defeat cleared too (`MUTESOLO mute solo defeat`'s third field 0: B1 of the fourth review,
//!   lane FXE; a solo-defeated return, click or guide track kept playing through another track's solo); the master's FX are switched off (`MASTER_FX 0`), its fader set to 0 dB and centre
//!   (`MASTER_VOLUME`), its mute and solo cleared (`MASTERMUTESOLO 0`) and its volume, pan and width envelopes made
//!   inactive (`ACT 0`). [`Source::Synth`]: the same, and every FX after the instance in its chain bypassed (the first
//!   field of its `BYPASS` line set to 1).
//!
//! Why not REAPER's "stems (selected tracks)" (`RENDER_STEMS 2` with the track's `SEL 1`)? REAPER 7.82's command-line
//! render stops at a "Nothing to render!" dialog on such a project, the one REAPER itself saved too (measured in the
//! `rpp-audition` scenario, 2026-12-14): the selection is not what it renders from there. A stem is the track before
//! the master; the solo route gets the same signal through a master made transparent, and says what it cannot take
//! out (the track's folder parents, see [`Prepared`]).

use crate::rpp::Instance;

/// REAPER's WAV sink settings for 32-bit float (`evaw`, 32 bits, flags as REAPER writes them), base64.
pub const WAV_FLOAT_CFG: &str = "ZXZhdyAAAQ==";

/// What a render hears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The instance's track with the FX after the instance bypassed: the synth through its track's fader and pan.
    Synth,
    /// The instance's track as it is (its FX, fader and pan).
    Track,
    /// The master mix.
    Mix,
}

impl Source {
    /// `synth`, `track`, `mix` (what `enth audition --signals` calls them).
    pub fn name(self) -> &'static str {
        match self {
            Source::Synth => "synth",
            Source::Track => "track",
            Source::Mix => "mix",
        }
    }

    /// From its name.
    pub fn parse(text: &str) -> Option<Source> {
        match text.trim() {
            "synth" | "dry" => Some(Source::Synth),
            "track" => Some(Source::Track),
            "mix" | "master" => Some(Source::Mix),
            _ => None,
        }
    }
}

/// One render.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan<'a> {
    /// The folder REAPER writes into (absolute).
    pub dir: &'a str,
    /// The file name, without `.wav`.
    pub name: &'a str,
    /// The bounds, project seconds.
    pub start_s: f64,
    pub end_s: f64,
    /// The render's sample rate.
    pub sample_rate: u32,
    pub source: Source,
}

/// A copy, and what the project holds that the render cannot take out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prepared {
    /// The copy's text.
    pub text: String,
    /// The FX after the instance bypassed in it (`Synth`), as the project names them.
    pub bypassed: Vec<String>,
    /// The master's FX switched off in it (`Track`, `Synth`), as the project names them.
    pub master_fx: Vec<String>,
    /// The instance's track is muted in the project: a `Track` or `Synth` render of it is silent.
    pub track_muted: bool,
    /// The instance's track does not send to its parent or the master (`MAINSEND 0`): ditto.
    pub no_master_send: bool,
    /// The folders the instance's track is in (names, outermost first): their FX and faders are in a `Track` or `Synth`
    /// render.
    pub folders: Vec<String>,
    /// The instance's track is a folder: its children play into it, so they are in a `Track` or `Synth` render.
    pub folder_parent: bool,
    /// Other tracks soloed in the project (`Track`, `Synth`: unsoloed in the copy).
    pub unsoloed: usize,
    /// Other tracks with solo defeat on in the project (`Track`, `Synth`: cleared in the copy, so they do not play
    /// through the instance's track's solo).
    pub undefeated: usize,
}

fn head(line: &str) -> &str {
    line.split_whitespace().next().unwrap_or("")
}

/// Seconds as the project file holds them: to the nanosecond, no float noise (`0.1`, not `0.09999999999999998`).
fn seconds(s: f64) -> String {
    format!("{}", (s * 1e9).round() / 1e9)
}

/// `"text"` as REAPER quotes a string (it switches to `'` or a backtick when the text holds a `"`).
fn quoted(text: &str) -> String {
    if !text.contains('"') {
        format!("\"{text}\"")
    } else if !text.contains('\'') {
        format!("'{text}'")
    } else {
        format!("`{text}`")
    }
}

/// The first word after the tag, unquoted (`NAME "lead synth"` gives `lead synth`; `<JS utility/volume ""` gives
/// `utility/volume`).
fn first_arg(line: &str) -> String {
    let rest = line.trim().trim_start_matches('<');
    let mut parts = rest.splitn(2, char::is_whitespace);
    let tag = parts.next().unwrap_or("");
    let after = parts.next().unwrap_or("").trim_start();
    let name = match after.chars().next() {
        Some(q @ ('"' | '\'' | '`')) => after[1..].split(q).next().unwrap_or("").to_owned(),
        _ => after.split_whitespace().next().unwrap_or("").to_owned(),
    };
    if name.is_empty() {
        tag.to_owned()
    } else {
        name
    }
}

/// `line` with its whitespace-separated field `k` (0 is the tag) replaced, its indent and ending kept.
fn with_field(line: &str, k: usize, value: &str, ending: &str) -> String {
    let body = line.trim_end_matches(['\n', '\r']);
    let indent = &body[..body.len() - body.trim_start().len()];
    let mut words: Vec<&str> = body.split_whitespace().collect();
    if words.len() > k {
        words[k] = value;
    }
    format!("{indent}{}{ending}", words.join(" "))
}

const PLUGIN_TAGS: &[&str] = &[
    "VST",
    "CLAP",
    "JS",
    "AU",
    "DX",
    "LV2",
    "VIDEO_EFFECT",
    "CONTAINER",
];

/// A master envelope a `Track` or `Synth` render switches off.
fn master_envelope(tag: &str) -> bool {
    ["MASTERVOLENV", "MASTERPANENV", "MASTERWIDTHENV"]
        .iter()
        .any(|t| tag.starts_with(t))
}

/// The project `text` set up for `plan`, for the instance `inst` (a track instance for `Synth` and `Track`).
///
/// # Errors
/// A message when the project's shape is not one this knows: no project header, the instance's track or its
/// `MUTESOLO` line missing, or an FX after the instance with no `BYPASS` line.
#[expect(
    clippy::too_many_lines,
    reason = "one pass over the lines, each kind of line it changes in turn"
)]
pub fn prepare(text: &str, inst: &Instance, plan: &Plan<'_>) -> Result<Prepared, String> {
    let ending = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    if !lines
        .first()
        .is_some_and(|l| l.trim_start().starts_with("<REAPER_PROJECT"))
    {
        return Err(
            "it does not start with <REAPER_PROJECT: not a project REAPER saved".to_owned(),
        );
    }
    let alone = plan.source != Source::Mix;
    if alone && (inst.chain != "track" || inst.track_index == 0) {
        return Err(format!(
            "the instance is in a {} chain, not on a track: only the mix can be rendered",
            inst.chain
        ));
    }
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 12);
    let mut p = Prepared::default();
    // Blocks open: their heads, outermost first.
    let mut stack: Vec<String> = Vec::new();
    let mut tracks = 0usize;
    let mut inserted = false;
    let mut skipping_cfg = 0usize;
    let mut solo_found = false;
    let mut master_fx_line = false;
    // The folders open at the current track (name, depth change), and the current track's name.
    let mut open_folders: Vec<String> = Vec::new();
    let mut track_name = String::new();
    // In the instance's track chain: plugins seen, and the index in `out` of the BYPASS line waiting for the next one.
    let mut plugins = 0usize;
    let mut pending_bypass: Option<usize> = None;
    let ours = |indent: &str| -> Vec<String> {
        let fmt = |s: String| format!("{indent}{s}{ending}");
        vec![
            fmt(format!("RENDER_FILE {}", quoted(plan.dir))),
            fmt(format!("RENDER_PATTERN {}", quoted(plan.name))),
            fmt(format!("RENDER_FMT 0 2 {}", plan.sample_rate)),
            fmt("RENDER_1X 0".to_owned()),
            fmt(format!(
                "RENDER_RANGE 0 {} {} 0 1000",
                seconds(plan.start_s),
                seconds(plan.end_s)
            )),
            fmt("RENDER_RESAMPLE 3 0 1".to_owned()),
            fmt("RENDER_ADDTOPROJ 0".to_owned()),
            fmt("RENDER_STEMS 0".to_owned()),
            fmt("RENDER_DITHER 0".to_owned()),
            fmt("<RENDER_CFG".to_owned()),
            format!("{indent}  {WAV_FLOAT_CFG}{ending}"),
            fmt(">".to_owned()),
        ]
    };
    for raw in &lines {
        let line = raw.trim_end_matches(['\n', '\r']);
        let trimmed = line.trim();
        let indent = &line[..line.len() - line.trim_start().len()];
        if skipping_cfg > 0 {
            if trimmed.starts_with('<') {
                skipping_cfg += 1;
            } else if trimmed == ">" {
                skipping_cfg -= 1;
            }
            continue;
        }
        let depth = stack.len();
        let word = head(trimmed);
        // The project header's own lines (depth 1: inside <REAPER_PROJECT, not in a sub-block).
        if depth == 1 {
            if trimmed.starts_with("RENDER_") || word == "<RENDER_CFG" {
                if !inserted {
                    out.extend(ours(indent));
                    inserted = true;
                }
                if word == "<RENDER_CFG" {
                    skipping_cfg = 1;
                }
                continue;
            }
            if alone {
                match word {
                    "MASTER_FX" => {
                        master_fx_line = true;
                        out.push(with_field(raw, 1, "0", ending));
                        continue;
                    }
                    "MASTER_VOLUME" => {
                        let v = with_field(raw, 1, "1", ending);
                        out.push(with_field(&v, 2, "0", ending));
                        continue;
                    }
                    "MASTERMUTESOLO" => {
                        out.push(with_field(raw, 1, "0", ending));
                        continue;
                    }
                    _ => {}
                }
            }
        }
        if let Some(rest) = trimmed.strip_prefix('<') {
            let tag = rest.split_whitespace().next().unwrap_or("").to_owned();
            if depth == 1 && tag == "TRACK" {
                tracks += 1;
                track_name.clear();
            }
            // A plugin opening directly in the instance's track chain.
            let in_target_chain = alone
                && tracks == inst.track_index
                && depth == 3
                && stack.get(1).is_some_and(|h| h == "TRACK")
                && stack.get(2).is_some_and(|h| h == "FXCHAIN");
            if in_target_chain && PLUGIN_TAGS.contains(&tag.as_str()) {
                let index = plugins;
                plugins += 1;
                let bypass = pending_bypass.take();
                if plan.source == Source::Synth && index > inst.fx_index {
                    let Some(at) = bypass else {
                        return Err(format!(
                            "FX {} on track {} has no BYPASS line to bypass it with",
                            index + 1,
                            inst.track_index
                        ));
                    };
                    out[at] = with_field(&out[at].clone(), 1, "1", ending);
                    p.bypassed.push(first_arg(trimmed));
                }
            }
            // A plugin in the master's chain (switched off as a whole by MASTER_FX 0).
            if alone
                && depth == 2
                && stack.get(1).is_some_and(|h| h == "MASTERFXLIST")
                && PLUGIN_TAGS.contains(&tag.as_str())
            {
                p.master_fx.push(first_arg(trimmed));
            }
            stack.push(tag);
            out.push((*raw).to_owned());
            continue;
        }
        if trimmed == ">" {
            stack.pop();
            out.push((*raw).to_owned());
            continue;
        }
        let in_track = depth == 2 && stack.get(1).is_some_and(|h| h == "TRACK");
        if alone && in_track {
            match word {
                "NAME" => track_name = first_arg(trimmed),
                // ISBUS 1 1 opens a folder at this track; ISBUS 2 -n closes n after it.
                "ISBUS" if tracks < inst.track_index => {
                    let mut f = trimmed.split_whitespace().skip(1);
                    let (kind, delta) = (
                        f.next().and_then(|x| x.parse::<i64>().ok()).unwrap_or(0),
                        f.next().and_then(|x| x.parse::<i64>().ok()).unwrap_or(0),
                    );
                    if kind == 1 && delta > 0 {
                        open_folders.push(if track_name.is_empty() {
                            format!("track {tracks}")
                        } else {
                            track_name.clone()
                        });
                    } else if delta < 0 {
                        for _ in 0..delta.unsigned_abs() {
                            open_folders.pop();
                        }
                    }
                }
                "MUTESOLO" => {
                    let mut f = trimmed.split_whitespace().skip(1);
                    let mute = f.next().unwrap_or("0");
                    let solo = f.next().unwrap_or("0");
                    let defeat = f.next().unwrap_or("0");
                    if tracks == inst.track_index {
                        solo_found = true;
                        p.track_muted = mute != "0";
                        out.push(with_field(raw, 2, "1", ending));
                    } else {
                        if solo != "0" {
                            p.unsoloed += 1;
                        }
                        // B1: a solo-defeated track ignores the solo and keeps playing.
                        if defeat != "0" {
                            p.undefeated += 1;
                        }
                        let unsoloed = with_field(raw, 2, "0", ending);
                        out.push(with_field(&unsoloed, 3, "0", ending));
                    }
                    continue;
                }
                "ISBUS" if tracks == inst.track_index => {
                    p.folder_parent = trimmed.split_whitespace().nth(1) == Some("1");
                }
                "MAINSEND" if tracks == inst.track_index => {
                    p.no_master_send = trimmed.split_whitespace().nth(1) == Some("0");
                }
                _ => {}
            }
        }
        // A master volume, pan or width envelope: inactive.
        if alone && depth == 2 && stack.get(1).is_some_and(|h| master_envelope(h)) && word == "ACT"
        {
            out.push(with_field(raw, 1, "0", ending));
            continue;
        }
        if alone
            && tracks == inst.track_index
            && depth == 3
            && stack.get(2).is_some_and(|h| h == "FXCHAIN")
            && word == "BYPASS"
        {
            pending_bypass = Some(out.len());
        }
        out.push((*raw).to_owned());
    }
    if !inserted {
        // No render line at all: ours go right after the header line.
        let indent = lines
            .get(1)
            .map_or("  ", |l| &l[..l.len() - l.trim_start().len()]);
        let block = ours(indent);
        out.splice(1..1, block);
    }
    if alone && !solo_found {
        return Err(format!(
            "track {} has no MUTESOLO line to solo it with",
            inst.track_index
        ));
    }
    if alone && !p.master_fx.is_empty() && !master_fx_line {
        return Err("the master has FX but no MASTER_FX line to switch them off with".to_owned());
    }
    p.folders = if alone { open_folders } else { Vec::new() };
    p.text = out.concat();
    Ok(p)
}

/// `{project}` in `template` replaced by `path` quoted for `sh` (single quotes; a `'` inside closed, escaped and
/// reopened). A Windows path keeps its backslashes: inside single quotes `sh` takes them as they are.
pub fn command_line(template: &str, path: &str) -> String {
    template.replace("{project}", &sh_quoted(path))
}

/// `text` in single quotes for `sh` (a `'` inside closed, escaped and reopened).
pub fn sh_quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// The environment variable a Windows `--reaper-command` line reads the copy's path from ([`cmd_line`]).
pub const CMD_PROJECT_VAR: &str = "ENTH_RPP_PROJECT";
/// The environment variable a Windows `--reaper-command` line reads `--reaper-config`'s path from ([`cmd_line`]).
pub const CMD_CONFIG_VAR: &str = "ENTH_RPP_CONFIG";

/// The environment a [`cmd_line`] needs: each variable and its value.
pub type CmdEnv = Vec<(&'static str, String)>;

/// A `--reaper-command` template as Windows' `cmd` is to run it, and the environment that line needs (F13 of the
/// second review, 2026-12-15: the line had `sh`'s single quotes, which `cmd` does not know, so a path with a space
/// split, and `&`, `%` and `^` in it were `cmd`'s to act on). `{project}` becomes `"%ENTH_RPP_PROJECT%"` and
/// `{config}` `"%ENTH_RPP_CONFIG%"`, and the paths go into those variables as they are.
///
/// Why not the path itself in double quotes: `cmd /C` reads its line as a command line, not a batch file, so it has no
/// escape for `%` (`%%` stays `%%` there; only a batch file makes it `%`), and a path holding `%NAME%` of a variable
/// that is set would be expanded. A variable's value is put in once and not looked at again, and inside the quotes
/// spaces, `&`, `^`, `|`, `<`, `>` and `(` `)` are text, so any path a Windows file can have reaches REAPER whole,
/// non-ASCII letters included (the line goes to `CreateProcessW` as UTF-16). [`cmd_arguments`] wraps the line for
/// `cmd`. A path holding `"` (no Windows path can) is refused: it would end the quotes.
///
/// # Errors
/// The path that holds a `"`.
pub fn cmd_line(
    template: &str,
    project: &str,
    config: Option<&str>,
) -> Result<(String, CmdEnv), String> {
    let mut env = Vec::new();
    let mut line = template.to_owned();
    for (key, var, path) in [
        ("{project}", CMD_PROJECT_VAR, Some(project)),
        ("{config}", CMD_CONFIG_VAR, config),
    ] {
        let Some(path) = path else { continue };
        if path.contains('"') {
            return Err(format!("{path}: a path holding \" cannot be handed to cmd"));
        }
        line = line.replace(key, &format!("\"%{var}%\""));
        env.push((var, path.to_owned()));
    }
    Ok((line, env))
}

/// `cmd`'s arguments for running `line` ([`cmd_line`]): `/D` (no `AutoRun` commands from the registry), `/V:OFF` (no `!`
/// expansion, whatever the registry says), `/S /C` and the line in double quotes, which `/S` takes off again whatever
/// the line holds. They are given to `cmd` as they are (`raw_arg`): Rust's own quoting of an argument writes `\"`,
/// which `cmd` does not read as a quote.
pub fn cmd_arguments(line: &str) -> String {
    format!("/D /V:OFF /S /C \"{line}\"")
}

/// The Windows path Wine gives this system's root by default: drive `Z:`.
pub const WINE_ROOT: &str = "Z:\\";

/// How the paths handed to REAPER are written (lane EXC, 2026-12-15): the copy's path (`{project}`, or the argument
/// after `-renderproject`) and the render folder in the copy (`RENDER_FILE`). A native REAPER gets this system's
/// paths. A Windows REAPER under Wine gets Windows paths: each POSIX folder mapped to a Windows one, the longest
/// prefix (by whole path components) first, and `/` to `Z:\` (Wine's default drive) unless a map says otherwise.
/// REAPER writes its renders into the Windows path, which is the same folder seen from here, so they are read back
/// from the POSIX side.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PathMap {
    /// (POSIX folder, Windows path without a trailing `\`), the most components first; empty for a native REAPER.
    maps: Vec<(String, String)>,
}

impl PathMap {
    /// A native REAPER's: paths as they are.
    pub fn native() -> Self {
        Self::default()
    }

    /// A Windows REAPER's under Wine: `given` (from [`PathMap::parse_map`]) and `/` as `Z:\` unless `given` maps `/`.
    pub fn wine(given: &[(String, String)]) -> Self {
        let mut maps: Vec<(String, String)> = Vec::new();
        for (posix, win) in given {
            if let Some(m) = maps.iter_mut().find(|(p, _)| p == posix) {
                m.1.clone_from(win);
            } else {
                maps.push((posix.clone(), win.clone()));
            }
        }
        if !maps.iter().any(|(p, _)| p == "/") {
            maps.push(("/".to_owned(), WINE_ROOT.trim_end_matches('\\').to_owned()));
        }
        maps.sort_by_key(|(p, _)| std::cmp::Reverse(components(p).len()));
        Self { maps }
    }

    /// One `--path-map POSIX=WINDOWS`: an absolute POSIX folder and a Windows path on a drive (`D:\Music`; `/` is taken
    /// as `\`) or a share (`\\server\share`).
    ///
    /// # Errors
    /// What is wrong with it, for the user.
    pub fn parse_map(spec: &str) -> Result<(String, String), String> {
        let (posix, win) = spec
            .split_once('=')
            .ok_or_else(|| format!("'{spec}' is not POSIX=WINDOWS"))?;
        let posix = posix.trim();
        if !posix.starts_with('/') {
            return Err(format!("'{posix}' is not an absolute POSIX folder"));
        }
        let posix = if posix == "/" {
            "/".to_owned()
        } else {
            format!("/{}", components(posix).join("/"))
        };
        let win = win.trim().replace('/', "\\");
        let b = win.as_bytes();
        let drive = b.len() >= 2
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && (b.len() == 2 || b[2] == b'\\');
        let share =
            win.starts_with("\\\\") && win[2..].split('\\').filter(|x| !x.is_empty()).count() >= 2;
        if !(drive || share) {
            return Err(format!(
                "'{win}' is not a Windows path on a drive (D:\\Music) or a share (\\\\server\\share)"
            ));
        }
        let start = if drive {
            2
        } else {
            2 + win[2..].find('\\').unwrap_or(0) + 1
        };
        if let Some(bad) = win[start..]
            .split('\\')
            .filter(|c| !c.is_empty())
            .find(|c| !windows_name(c))
        {
            return Err(format!("'{bad}' in '{win}' cannot be a Windows file name"));
        }
        Ok((posix, win.trim_end_matches('\\').to_owned()))
    }

    /// Windows paths (a Windows REAPER under Wine).
    pub fn is_windows(&self) -> bool {
        !self.maps.is_empty()
    }

    /// The maps as given back, `POSIX=WINDOWS`, longest first (empty for a native REAPER).
    pub fn shown(&self) -> Vec<String> {
        self.maps
            .iter()
            .map(|(p, w)| format!("{p}={}", windows_root(w)))
            .collect()
    }

    /// `path` (absolute) as REAPER is to be given it.
    ///
    /// # Errors
    /// A path that is not absolute, not UTF-8, or (for Windows) holds a name Windows cannot have.
    pub fn path(&self, path: &std::path::Path) -> Result<String, String> {
        let text = path
            .to_str()
            .ok_or_else(|| format!("{} is not UTF-8", path.display()))?;
        if !text.starts_with('/') {
            return Err(format!("{text} is not absolute"));
        }
        if !self.is_windows() {
            return Ok(text.to_owned());
        }
        let parts = components(text);
        let (prefix, win) = self
            .maps
            .iter()
            .find(|(p, _)| {
                let pc = components(p);
                parts.len() >= pc.len() && parts[..pc.len()] == pc[..]
            })
            .ok_or_else(|| format!("{text}: no --path-map covers it"))?;
        let rest = &parts[components(prefix).len()..];
        if let Some(bad) = rest.iter().find(|c| !windows_name(c)) {
            return Err(format!(
                "{text}: '{bad}' cannot be a Windows file name (it holds one of < > : \" | ? * \\ or a control character)"
            ));
        }
        Ok(if rest.is_empty() {
            windows_root(win)
        } else {
            format!("{win}\\{}", rest.join("\\"))
        })
    }
}

/// A POSIX path's names (no empty ones, no `.`).
fn components(posix: &str) -> Vec<&str> {
    posix
        .split('/')
        .filter(|c| !c.is_empty() && *c != ".")
        .collect()
}

/// `Z:` as the folder `Z:\`; anything else as it is.
fn windows_root(win: &str) -> String {
    if win.len() == 2 && win.ends_with(':') {
        format!("{win}\\")
    } else {
        win.to_owned()
    }
}

/// A name Windows can have in a path (`..` included).
fn windows_name(name: &str) -> bool {
    !name.is_empty()
        && !name
            .chars()
            .any(|c| matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\\') || c.is_control())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::rpp;

    const STARTER: &str = include_str!("../../../xtask/src/preset/starter-clap-saved.rpp");

    /// What an instance is, without where its lines are.
    fn same(a: &str, b: &str) -> bool {
        let key = |t: &str| -> Vec<(usize, usize, Option<String>, String, bool)> {
            rpp::instances(t)
                .unwrap()
                .into_iter()
                .map(|i| (i.track_index, i.fx_index, i.fx_guid, i.patch, i.bypassed))
                .collect()
        };
        key(a) == key(b)
    }

    fn plan(source: Source) -> Plan<'static> {
        Plan {
            dir: "/tmp/renders",
            name: "clip",
            start_s: 1.5,
            end_s: 4.25,
            sample_rate: 48000,
            source,
        }
    }

    #[test]
    fn the_mix_replaces_only_the_render_settings() {
        let insts = rpp::instances(STARTER).unwrap();
        let p = prepare(STARTER, &insts[1], &plan(Source::Mix)).unwrap();
        let old: Vec<&str> = STARTER.lines().collect();
        let new: Vec<&str> = p.text.lines().collect();
        let kept = |l: &&str| !l.trim().starts_with("RENDER_");
        // Every line but the render settings and the old <RENDER_CFG block's body is the project's, in order.
        let strip = |ls: &[&str]| -> Vec<String> {
            let mut out = Vec::new();
            let mut skip = 0;
            for l in ls {
                let t = l.trim();
                if skip > 0 {
                    if t == ">" {
                        skip -= 1;
                    }
                    continue;
                }
                if t.starts_with("<RENDER_CFG") {
                    skip = 1;
                    continue;
                }
                if kept(l) {
                    out.push((*l).to_owned());
                }
            }
            out
        };
        assert_eq!(strip(&old), strip(&new));
        assert!(p.text.contains("  RENDER_FILE \"/tmp/renders\"\r\n"));
        assert!(p.text.contains("  RENDER_RANGE 0 1.5 4.25 0 1000\r\n"));
        assert!(p.text.contains("  RENDER_STEMS 0\r\n"));
        assert!(p.text.contains(&format!("    {WAV_FLOAT_CFG}\r\n")));
        assert_eq!(p.text.matches("RENDER_FILE").count(), 1);
        assert_eq!(p.text.matches("<RENDER_CFG").count(), 1);
        assert_eq!(p.bypassed, Vec::<String>::new());
        // The instances read the same.
        assert!(same(&p.text, STARTER));
    }

    #[test]
    fn a_track_render_solos_the_track_through_a_transparent_master() {
        let insts = rpp::instances(STARTER).unwrap();
        let inst = &insts[2];
        // A master with an FX, a fader at -6 dB and a volume envelope; track 1 soloed.
        let project = STARTER
            .replacen("  MASTER_VOLUME 1 0 -1 -1 1\r\n", "  MASTER_VOLUME 0.5 0.25 -1 -1 1\r\n  <MASTERVOLENV2\r\n    EGUID {33333333-3333-3333-3333-333333333333}\r\n    ACT 1 -1\r\n    PT 0 1 0\r\n  >\r\n", 1)
            .replacen("  MASTER_SEL 0\r\n", "  MASTER_SEL 0\r\n  <MASTERFXLIST\r\n    WNDRECT 0 0 0 0\r\n    BYPASS 0 0 0\r\n    <JS \"dynamics/limiter\" \"\"\r\n      0 - -\r\n    >\r\n    WAK 0 0\r\n  >\r\n", 1)
            .replacen("    MUTESOLO 0 0 0\r\n", "    MUTESOLO 0 2 0\r\n", 1);
        assert!(project.contains("<MASTERFXLIST") && project.contains("MASTER_VOLUME 0.5"));
        let p = prepare(&project, inst, &plan(Source::Track)).unwrap();
        assert!(p.text.contains("  RENDER_STEMS 0\r\n"));
        let solos: Vec<&str> = p
            .text
            .lines()
            .filter(|l| l.starts_with("    MUTESOLO "))
            .collect();
        assert_eq!(
            solos,
            [
                "    MUTESOLO 0 0 0",
                "    MUTESOLO 0 0 0",
                "    MUTESOLO 0 1 0",
                "    MUTESOLO 0 0 0"
            ]
        );
        assert_eq!(p.unsoloed, 1);
        assert!(p.text.contains("  MASTER_FX 0\r\n"));
        assert!(p.text.contains("  MASTER_VOLUME 1 0 -1 -1 1\r\n"));
        assert!(p.text.contains("    ACT 0 -1\r\n"));
        assert_eq!(p.master_fx, ["dynamics/limiter"]);
        assert_eq!(p.bypassed, Vec::<String>::new());
        assert!(!p.track_muted && !p.no_master_send && !p.folder_parent);
        assert_eq!(p.folders, Vec::<String>::new());
        assert!(same(&p.text, STARTER));
        // The mix leaves all of it as the project has it.
        let m = prepare(&project, inst, &plan(Source::Mix)).unwrap();
        assert!(m.text.contains("MASTER_VOLUME 0.5 0.25") && m.text.contains("MUTESOLO 0 2 0"));
        assert!(m.text.contains("  MASTER_FX 1\r\n") && m.text.contains("ACT 1 -1"));
    }

    #[test]
    fn folders_mutes_and_sends_are_reported() {
        let insts = rpp::instances(STARTER).unwrap();
        // Track 2 opens a folder holding track 3, which is muted and does not send to its parent.
        let mut lines: Vec<String> = STARTER.split_inclusive('\n').map(str::to_owned).collect();
        let mut track = 0;
        for l in &mut lines {
            if l.starts_with("  <TRACK") {
                track += 1;
            }
            if l.starts_with("    ISBUS ") && track == 2 {
                *l = "    ISBUS 1 1\r\n".to_owned();
            }
            if l.starts_with("    ISBUS ") && track == 3 {
                *l = "    ISBUS 2 -1\r\n".to_owned();
            }
            if l.starts_with("    MUTESOLO ") && track == 3 {
                *l = "    MUTESOLO 1 0 0\r\n".to_owned();
            }
            if l.starts_with("    MAINSEND ") && track == 3 {
                *l = "    MAINSEND 0 0\r\n".to_owned();
            }
        }
        let project = lines.concat();
        let p = prepare(&project, &insts[2], &plan(Source::Synth)).unwrap();
        assert_eq!(p.folders, ["pad"]);
        assert!(p.track_muted && p.no_master_send && !p.folder_parent);
        let parent = prepare(&project, &insts[1], &plan(Source::Track)).unwrap();
        assert!(parent.folder_parent && parent.folders.is_empty());
        let after = prepare(&project, &insts[3], &plan(Source::Track)).unwrap();
        assert_eq!(after.folders, Vec::<String>::new());
    }

    #[test]
    fn the_synth_render_bypasses_the_fx_after_the_instance() {
        // The instance on track 1, then two JS stages after it.
        let with_fx = STARTER.replacen(
            "      WAK 0 0\r\n",
            "      WAK 0 0\r\n      BYPASS 0 0 0\r\n      <JS utility/volume \"\"\r\n        -6 0 - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - -\r\n      >\r\n      FLOATPOS 0 0 0 0\r\n      FXID {11111111-1111-1111-1111-111111111111}\r\n      WAK 0 0\r\n      BYPASS 0 1 0\r\n      <JS \"filters/resonantlowpass\" \"\"\r\n        1000 0.8 - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - -\r\n      >\r\n      FLOATPOS 0 0 0 0\r\n      FXID {22222222-2222-2222-2222-222222222222}\r\n      WAK 0 0\r\n",
            1,
        );
        assert_ne!(with_fx, STARTER, "the fixture has a WAK line to add after");
        let insts = rpp::instances(&with_fx).unwrap();
        let p = prepare(&with_fx, &insts[0], &plan(Source::Synth)).unwrap();
        assert_eq!(p.bypassed, ["utility/volume", "filters/resonantlowpass"]);
        let bypass: Vec<&str> = p
            .text
            .lines()
            .filter(|l| l.trim().starts_with("BYPASS"))
            .collect();
        // The instance's own stays; the two after it are bypassed (an offline flag kept).
        assert_eq!(bypass[0].trim(), "BYPASS 0 0 0");
        assert_eq!(bypass[1].trim(), "BYPASS 1 0 0");
        assert_eq!(bypass[2].trim(), "BYPASS 1 1 0");
        assert!(bypass[3..].iter().all(|l| l.trim() == "BYPASS 0 0 0"));
        // A track render leaves them alone.
        let t = prepare(&with_fx, &insts[0], &plan(Source::Track)).unwrap();
        assert_eq!(t.bypassed, Vec::<String>::new());
        assert_eq!(t.text.matches("BYPASS 1").count(), 0);
    }

    /// B2 (fourth review, 2026-12-15): with an FX container before the instance, the FX after it are still bypassed
    /// in the `synth` copy (the container is one plugin of the track's chain, in `rpp::instances` since lane FXB and
    /// here).
    #[test]
    fn a_container_before_the_instance_leaves_the_fx_after_it_bypassed() {
        let at = "      BYPASS 0 0 0\r\n      <CLAP \"CLAPi: enth (enth)\" dev.enth.synth \"\"\r\n";
        let first = STARTER.find(at).unwrap();
        // Track 1: [CONTAINER {JS volume}, enth, JS lowpass].
        let container = "      BYPASS 0 0 0\r\n      <CONTAINER Container \"\"\r\n        CONTAINER_CFG 2 2 2 0\r\n        SHOW 0\r\n        LASTSEL 0\r\n        DOCKED 0\r\n        BYPASS 0 0 0\r\n        <JS utility/volume \"\"\r\n          -6 0 - - - - - - - - - - - - - - - -\r\n        >\r\n        FLOATPOS 0 0 0 0\r\n        FXID {44444444-4444-4444-4444-444444444444}\r\n        WAK 0 0\r\n      >\r\n      FLOATPOS 0 0 0 0\r\n      FXID {55555555-5555-5555-5555-555555555555}\r\n      WAK 0 0\r\n";
        let mut project = format!("{}{container}{}", &STARTER[..first], &STARTER[first..]);
        let wak = "      FXID {BE34D9F4-CB62-E3D0-CD2C-8F9D05D0162F}\r\n      WAK 0 0\r\n";
        assert_eq!(project.matches(wak).count(), 1);
        project = project.replace(
            wak,
            &format!("{wak}      BYPASS 0 0 0\r\n      <JS \"filters/resonantlowpass\" \"\"\r\n        1000 0.8 - - - - - - - - - - - - - - - -\r\n      >\r\n      FLOATPOS 0 0 0 0\r\n      FXID {{66666666-6666-6666-6666-666666666666}}\r\n      WAK 0 0\r\n"),
        );
        let insts = rpp::instances(&project).unwrap();
        assert_eq!(
            (insts[0].fx_index, insts[0].container.len()),
            (1, 0),
            "enth is FX 1, outside the container"
        );
        let p = prepare(&project, &insts[0], &plan(Source::Synth)).unwrap();
        assert_eq!(p.bypassed, ["filters/resonantlowpass"]);
        let bypass: Vec<&str> = p
            .text
            .lines()
            .filter(|l| l.trim().starts_with("BYPASS"))
            .map(str::trim)
            .collect();
        // The container, the JS inside it and enth stay on; the JS after enth is bypassed.
        assert_eq!(
            bypass[..4],
            [
                "BYPASS 0 0 0",
                "BYPASS 0 0 0",
                "BYPASS 0 0 0",
                "BYPASS 1 0 0"
            ]
        );
    }

    /// B1 (fourth review): a `synth` or `track` copy solos the instance's track and clears every other track's solo
    /// defeat too (`MUTESOLO mute solo defeat`), so a solo-defeated return, click or guide track is not heard in it.
    #[test]
    fn an_alone_render_clears_the_other_tracks_solo_defeat() {
        let mut lines: Vec<String> = STARTER.split_inclusive('\n').map(str::to_owned).collect();
        let mut track = 0;
        for l in &mut lines {
            if l.starts_with("  <TRACK") {
                track += 1;
            }
            if l.starts_with("    MUTESOLO ") && track == 3 {
                *l = "    MUTESOLO 0 0 1\r\n".to_owned();
            }
        }
        let project = lines.concat();
        let insts = rpp::instances(&project).unwrap();
        for source in [Source::Synth, Source::Track] {
            let p = prepare(&project, &insts[0], &plan(source)).unwrap();
            let solos: Vec<&str> = p
                .text
                .lines()
                .filter(|l| l.starts_with("    MUTESOLO "))
                .collect();
            assert_eq!(
                solos,
                [
                    "    MUTESOLO 0 1 0",
                    "    MUTESOLO 0 0 0",
                    "    MUTESOLO 0 0 0",
                    "    MUTESOLO 0 0 0"
                ],
                "{source:?}"
            );
        }
        let p = prepare(&project, &insts[0], &plan(Source::Synth)).unwrap();
        assert_eq!((p.undefeated, p.unsoloed), (1, 0));
        // The mix plays the project as it is.
        let m = prepare(&project, &insts[0], &plan(Source::Mix)).unwrap();
        assert!(m.text.contains("    MUTESOLO 0 0 1\r\n"));
        assert_eq!(m.undefeated, 0);
    }

    #[test]
    fn a_wine_reaper_gets_windows_paths() {
        let p = Path::new;
        let native = PathMap::native();
        assert!(!native.is_windows());
        assert_eq!(
            native.path(p("/home/u/a b/song.rpp")).unwrap(),
            "/home/u/a b/song.rpp"
        );
        assert!(native.path(p("song.rpp")).is_err());
        // The default: / is Z:\.
        let wine = PathMap::wine(&[]);
        assert!(wine.is_windows());
        assert_eq!(wine.shown(), ["/=Z:\\"]);
        assert_eq!(
            wine.path(p("/home/u/My Songs/song.enth-audition-1.rpp"))
                .unwrap(),
            r"Z:\home\u\My Songs\song.enth-audition-1.rpp"
        );
        assert_eq!(wine.path(p("/")).unwrap(), r"Z:\");
        assert_eq!(wine.path(p("/tmp//x/./y/")).unwrap(), r"Z:\tmp\x\y");
        // Names Windows cannot have are refused, never mangled.
        for bad in [
            "/tmp/a:b/x.rpp",
            "/tmp/what?.rpp",
            "/tmp/back\\slash.rpp",
            "/tmp/q\"uote",
        ] {
            assert!(
                wine.path(p(bad))
                    .unwrap_err()
                    .contains("cannot be a Windows file name"),
                "{bad}"
            );
        }
        // Given maps: the longest prefix by whole components wins; / can be moved too.
        let maps: Vec<(String, String)> = [
            "/home/u/Music=D:\\Music\\",
            "/home/u=C:/users/u",
            "/mnt/nas/=\\\\nas\\share",
        ]
        .iter()
        .map(|m| PathMap::parse_map(m).unwrap())
        .collect();
        assert_eq!(
            maps[0],
            ("/home/u/Music".to_owned(), r"D:\Music".to_owned())
        );
        assert_eq!(maps[1], ("/home/u".to_owned(), r"C:\users\u".to_owned()));
        assert_eq!(maps[2], ("/mnt/nas".to_owned(), r"\\nas\share".to_owned()));
        let m = PathMap::wine(&maps);
        assert_eq!(
            m.shown(),
            [
                "/home/u/Music=D:\\Music",
                "/home/u=C:\\users\\u",
                "/mnt/nas=\\\\nas\\share",
                "/=Z:\\"
            ]
        );
        assert_eq!(
            m.path(p("/home/u/Music/a/s.rpp")).unwrap(),
            r"D:\Music\a\s.rpp"
        );
        assert_eq!(
            m.path(p("/home/u/Musicx/s.rpp")).unwrap(),
            r"C:\users\u\Musicx\s.rpp"
        );
        assert_eq!(m.path(p("/home/u/Music")).unwrap(), r"D:\Music");
        assert_eq!(m.path(p("/mnt/nas/x.rpp")).unwrap(), r"\\nas\share\x.rpp");
        assert_eq!(m.path(p("/opt/x.rpp")).unwrap(), r"Z:\opt\x.rpp");
        let moved = PathMap::wine(&[PathMap::parse_map("/=Y:").unwrap()]);
        assert_eq!(moved.shown(), ["/=Y:\\"]);
        assert_eq!(moved.path(p("/a")).unwrap(), r"Y:\a");
        // A later map for the same folder replaces the earlier.
        let twice = PathMap::wine(&[
            PathMap::parse_map("/srv=D:").unwrap(),
            PathMap::parse_map("/srv/=E:\\").unwrap(),
        ]);
        assert_eq!(twice.path(p("/srv/a")).unwrap(), r"E:\a");
        for bad in [
            "/x",
            "x=D:",
            "/x=Music",
            "/x=1:\\a",
            "/x=\\\\nas",
            "/x=D:\\a|b",
            "/x=D:x",
        ] {
            assert!(PathMap::parse_map(bad).is_err(), "{bad}");
        }
        // The copy as a Windows REAPER reads it: RENDER_FILE holds the Windows folder; the line endings are the
        // project's (CRLF here), which REAPER reads on every system.
        let inst = &rpp::instances(STARTER).unwrap()[2];
        let dir = wine
            .path(p("/home/u/clips/renders/01-baseline-mix"))
            .unwrap();
        let mut pl = plan(Source::Mix);
        pl.dir = &dir;
        let prepared = prepare(STARTER, inst, &pl).unwrap();
        assert!(
            prepared
                .text
                .contains("  RENDER_FILE \"Z:\\home\\u\\clips\\renders\\01-baseline-mix\"\r\n")
        );
        assert_eq!(
            prepared.text.matches('\n').count(),
            prepared.text.matches("\r\n").count()
        );
        assert_eq!(
            command_line(
                "wine reaper.exe -renderproject {project}",
                &wine.path(p("/s/it's.rpp")).unwrap()
            ),
            r"wine reaper.exe -renderproject 'Z:\s\it'\''s.rpp'"
        );
    }

    /// What `cmd` runs from a command line, as far as these tests need it: the percent expansion of a command line
    /// (not a batch file: `%NAME%` of a set variable becomes its value, once, and nothing else changes; `%%` stays
    /// `%%`), then the words split at spaces outside double quotes (the quotes dropped), and whether a character
    /// `cmd` acts on (`& | < > ^`) stood outside quotes.
    fn cmd_runs(line: &str, env: &[(&str, &str)]) -> (Vec<String>, bool) {
        let mut expanded = String::new();
        let mut rest = line;
        while let Some(at) = rest.find('%') {
            expanded.push_str(&rest[..at]);
            let after = &rest[at + 1..];
            if let Some((end, value)) = after.find('%').and_then(|end| {
                env.iter()
                    .find(|(k, _)| *k == &after[..end])
                    .map(|(_, v)| (end, v))
            }) {
                expanded.push_str(value);
                rest = &after[end + 1..];
            } else {
                expanded.push('%');
                rest = after;
            }
        }
        expanded.push_str(rest);
        let (mut words, mut word, mut quoted, mut special, mut started) =
            (Vec::new(), String::new(), false, false, false);
        for c in expanded.chars() {
            match c {
                '"' => {
                    quoted = !quoted;
                    started = true;
                }
                ' ' | '\t' if !quoted => {
                    if started {
                        words.push(std::mem::take(&mut word));
                        started = false;
                    }
                }
                _ => {
                    special |= !quoted && matches!(c, '&' | '|' | '<' | '>' | '^');
                    word.push(c);
                    started = true;
                }
            }
        }
        if started {
            words.push(word);
        }
        (words, special)
    }

    /// F13 (review 2, 2026-12-15): on Windows a `--reaper-command` line runs through `cmd`, which does not know
    /// `sh`'s single quotes: a path with a space split, and `&`, `%` and `^` in it were `cmd`'s to act on.
    #[test]
    fn a_command_line_for_cmd_keeps_the_path_whole() {
        let env_of = |env: &[(&'static str, String)]| -> CmdEnv {
            let mut e = env.to_vec();
            // A variable the user has set, named like a folder of the path below.
            e.push(("USERNAME", "someone".to_owned()));
            e
        };
        let runs = |line: &str, env: &[(&'static str, String)]| {
            let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
            cmd_runs(line, &env)
        };
        for path in [
            r"C:\My Songs\take 1.rpp",
            r"C:\R&B\mix & master.rpp",
            r"C:\100% done\%USERNAME%\x.rpp",
            r"C:\up^down\a^^b (x86).rpp",
            r"D:\Grüße\Ñandú 日本\song.rpp",
        ] {
            let (line, env) = cmd_line("reaper.exe -renderproject {project}", path, None).unwrap();
            assert_eq!(line, r#"reaper.exe -renderproject "%ENTH_RPP_PROJECT%""#);
            assert_eq!(env, [(CMD_PROJECT_VAR, path.to_owned())]);
            let (words, special) = runs(&line, &env_of(&env));
            assert_eq!(words, ["reaper.exe", "-renderproject", path], "{line}");
            assert!(!special, "{line}");
            // `/S` takes the outer quotes off again: the line `cmd` reads is this one.
            let args = cmd_arguments(&line);
            let inner = args.strip_prefix("/D /V:OFF /S /C ").unwrap();
            assert_eq!(
                inner.strip_prefix('"').and_then(|t| t.strip_suffix('"')),
                Some(line.as_str())
            );
        }
        // `{config}` the same way, beside a quoted program path in the template.
        let (line, env) = cmd_line(
            r#""C:\Program Files\REAPER (x64)\reaper.exe" -cfgfile {config} -newinst -renderproject {project}"#,
            r"C:\a b\x.rpp",
            Some(r"C:\c&d 100%\reaper.ini"),
        )
        .unwrap();
        assert_eq!(
            runs(&line, &env_of(&env)),
            (
                vec![
                    r"C:\Program Files\REAPER (x64)\reaper.exe".to_owned(),
                    "-cfgfile".to_owned(),
                    r"C:\c&d 100%\reaper.ini".to_owned(),
                    "-newinst".to_owned(),
                    "-renderproject".to_owned(),
                    r"C:\a b\x.rpp".to_owned(),
                ],
                false
            )
        );
        // A `"` would end the quotes: refused (no Windows path holds one).
        assert!(cmd_line("r {project}", r#"C:\a"b.rpp"#, None).is_err());
        assert!(cmd_line("r {config} {project}", r"C:\a.rpp", Some(r#"C:\"x.ini"#)).is_err());
        // What the old line did to the same paths: sh's quotes, which cmd splits.
        let old = command_line(
            "reaper.exe -renderproject {project}",
            r"C:\My Songs\take 1.rpp",
        );
        assert_ne!(runs(&old, &[]).0.len(), 3);
    }

    #[test]
    fn a_command_template_gets_the_path_quoted_for_sh() {
        assert_eq!(
            command_line(
                "reaper -nosplash -newinst -renderproject {project}",
                "/a b/it's.rpp"
            ),
            r"reaper -nosplash -newinst -renderproject '/a b/it'\''s.rpp'"
        );
    }
}
