//! Sound files dropped on cards (lane UIC; docs/editor.md, "Sound files"): a file dropped on an `attack` or a `grain`
//! card is stored as its sound, as `enth asset add PATCH FILE --to <module>` stores it; one dropped on a profile's bars
//! (`spectrum`, `pad`) or a partial table (`partials`, `modal`) is measured into it, as `enth spectrum FILE --into` and
//! `--partials` measure it. The code is the CLI's own, in `enth-import`.
//!
//! **Who reads the file.** The editor does no file I/O and starts no thread (`clippy.toml`), so a drop hands the shell
//! a [`Job`] through the [`SoundReader`] it was given ([`Sounds::set_reader`]; the plugin's runs on its `enth-sounds`
//! thread, the dev window's on a thread per job, the tests' at once). The reader never blocks: the editor polls it at
//! the top of every frame, and the shell asks for a repaint when a job ends. Until then the card says "Reading …".
//! Nothing here runs on the audio thread: the session hands the new patch to the engine as any edit does.
//!
//! **What a result does.** A sound is one edit (one undo step): the CLI's ops, `SetAsset` then `UseAsset`, after the
//! removal of the card's old sound when no other module plays it ([`store_ops`]). A measured list is one gesture
//! (`Begin(Grip::Body)`, the sets, `End`): one undo step and one table build. "Remove sound" in the card's menu is one
//! edit too ([`remove_ops`]). A reading error stays on the card in one line, the CLI's message, until the next drop
//! there; the status line reads the hint.
//!
//! **Where it lands.** The bodies call [`target`] with their drop areas: while files hover the window, each area that
//! takes them is outlined, the one under the pointer washed; a drop there pushes [`SoundIntent::Drop`]. A drop
//! elsewhere does nothing (the Create view, where it is on, takes it as before). The editor refuses a drop, with one
//! line on the card, wherever it is restricted (Recreate mode, a round, a duel, a live lesson: the flag lane UIA's Add
//! menus use) and on a module or a list the overlay locks or hides.
//!
//! **The drop's position.** During an OS drag the window gets no cursor moves (on X11 the drag's source holds the
//! pointer), so egui knows the pointer only if the integration says where the drag is. egui-baseview's patch 14 does on
//! X11, Windows and macOS (there with baseview's patch 15, which converts the drag's point into the view): the drag's
//! position is egui's pointer while the files hover and in the frame of the drop, and a drag that leaves takes it away,
//! so [`target`] lights the area under the file and the drop lands there. Where a drop still comes with no position
//! (the dev window: eframe's egui-winit forwards none) it waits up to [`WAIT_S`] for the pointer's first position (the
//! window's next cursor move), then is let go with [`LOST`] on the status line.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use egui::{Context, Id, Pos2, Rect, Ui};
use enth_import::asset::Provenance;
use enth_import::{ImportError, Job, Moment, Read};
use enth_patch::catalogue::PartialField;
use enth_patch::spectra::{self, Which};
use enth_patch::{ModuleId, Op, Patch, partial_lists};
use enth_session::SessionEdit;

use super::cards::{CardKey, CardView, Hovered, Intent, Intents};
use crate::Theme;

/// Names a job from its start to its result.
pub type Ticket = u64;

/// What the shell gives the editor to read sound files with ([`Sounds::set_reader`]). Both calls return at once.
pub trait SoundReader: Send {
    /// Start reading `job` (on the shell's own thread).
    fn start(&mut self, ticket: Ticket, job: Job);
    /// The jobs that ended since the last call, oldest first.
    fn finished(&mut self) -> Vec<(Ticket, Result<Read, ImportError>)>;
}

/// Where on a card a file was dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// An `attack`'s or a `grain`'s sound.
    Sound,
    /// A profile's 24 levels (`spectrum`, `pad`): A (`false`) or B (`true`).
    Profile(bool),
    /// The bank of a `partials` or `modal` table: ratios, levels and (when read) decays.
    Bank,
}

/// What the editor's sound drops ask for.
#[derive(Clone, Debug, PartialEq)]
pub enum SoundIntent {
    /// A file dropped on a card's target.
    Drop {
        module: ModuleId,
        target: Target,
        path: PathBuf,
    },
    /// The card menu's "Remove sound".
    Remove(ModuleId),
    /// A click on a card's error line clears it.
    Dismiss(ModuleId),
}

/// A card's file state, for its body ([`CardView::file`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileState {
    /// The files being read for it ("piano.wav"), and where each goes: one per target, so a `spectrum`'s or a `pad`'s
    /// profiles A and B are read side by side (review 6, F4, lane FXD).
    pub reading: Vec<(String, Target)>,
    /// The last reading's error: the CLI's message and hint.
    pub error: Option<(String, String)>,
    /// Where the drop that failed was aimed.
    pub error_on: Option<Target>,
}

impl FileState {
    /// The file being read for `target`, if one is.
    pub fn reading_on(&self, target: Target) -> Option<&str> {
        self.reading
            .iter()
            .find(|(_, on)| *on == target)
            .map(|(name, _)| name.as_str())
    }
}

/// How long a drop with no pointer position waits for one (s of egui's input time): the fallback for a host that does
/// not say where a drag is (see the [module docs](self)).
pub const WAIT_S: f64 = 0.5;

/// A job on its way.
#[derive(Clone, Debug)]
struct Pending {
    ticket: Ticket,
    target: Target,
    file: String,
}

/// A dropped file that no target has taken yet.
#[derive(Clone, Debug)]
struct Waiting {
    path: PathBuf,
    /// egui's input time at the drop.
    since: f64,
}

/// The editor's sound drops (see the [module docs](self)).
#[derive(Default)]
pub struct Sounds {
    reader: Option<Box<dyn SoundReader>>,
    next: Ticket,
    /// One job per drop target of a card (its module and [`area_index`]): a new drop there replaces the job (the old
    /// one's result is ignored); a drop on the card's other target does not (review 6, F4: a second drop on profile B
    /// used to discard profile A's file with no word).
    pending: BTreeMap<(ModuleId, u8), Pending>,
    /// Results that wait while a drag holds a gesture open.
    ready: Vec<(Ticket, Result<Read, ImportError>)>,
    errors: BTreeMap<ModuleId, (String, String, Target)>,
    waiting: Option<Waiting>,
    /// Something the cards show changed since the last frame (a job started or ended, an error line came or went).
    changed: bool,
}

impl std::fmt::Debug for Sounds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sounds")
            .field("reader", &self.reader.is_some())
            .field("pending", &self.pending)
            .field("errors", &self.errors)
            .finish_non_exhaustive()
    }
}

/// The frame's files over the window, which the bodies read through [`target`].
#[derive(Clone, Debug, Default)]
struct FileDrag {
    /// Files hover the window.
    hovering: bool,
    /// A dropped file no target has taken yet.
    dropped: Option<PathBuf>,
    /// The pointer, when egui knows where it is.
    at: Option<Pos2>,
}

fn drag_id() -> Id {
    Id::unique("enth.sounds.file_drag")
}

impl Sounds {
    /// The shell's reader: from now on the cards take dropped files.
    pub fn set_reader(&mut self, reader: Box<dyn SoundReader>) {
        self.reader = Some(reader);
    }

    /// Whether the cards take dropped files (the shell gave a reader).
    pub fn available(&self) -> bool {
        self.reader.is_some()
    }

    /// Whether something the cards show changed since the last call (asking clears it).
    pub(crate) fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// Whether a job is on its way.
    pub fn busy(&self) -> bool {
        !self.pending.is_empty() || !self.ready.is_empty()
    }

    /// The file state of `module`'s card; `None` when the cards take no files.
    pub fn file_state(&self, module: &ModuleId) -> Option<FileState> {
        self.available().then(|| FileState {
            reading: self
                .pending
                .iter()
                .filter(|((m, _), _)| m == module)
                .map(|(_, p)| (p.file.clone(), p.target))
                .collect(),
            error: self
                .errors
                .get(module)
                .map(|(line, hint, _)| (line.clone(), hint.clone())),
            error_on: self.errors.get(module).map(|e| e.2),
        })
    }

    /// Before the cards: this frame's files over the window, for [`target`]. A new drop waits for a target. The editor
    /// calls it each frame; a card drawn alone (a test, a gallery) may, to show its drop area under a hovering file.
    pub fn begin_frame(&mut self, ctx: &Context) {
        let (dropped, hovering, at, now) = ctx.input(|i| {
            (
                i.raw.dropped_files.first().map(|f| f.path().to_path_buf()),
                !i.raw.hovered_files.is_empty(),
                i.pointer.latest_pos(),
                i.time,
            )
        });
        if !self.available() {
            return;
        }
        if let Some(path) = dropped {
            self.waiting = Some(Waiting { path, since: now });
        }
        let drag = FileDrag {
            hovering,
            dropped: self.waiting.as_ref().map(|w| w.path.clone()),
            at,
        };
        ctx.data_mut(|d| d.insert_temp(drag_id(), drag));
    }

    /// After the cards: whether a target took the waiting drop. One that came with the pointer's position and found
    /// no target was dropped elsewhere, and is handed back (the Create view takes it where it is on); one with no
    /// position waits up to [`WAIT_S`], then is let go with a line for the status line.
    pub(crate) fn end_frame(&mut self, ctx: &Context, intents: &[Intent]) -> Ended {
        let took = intents
            .iter()
            .any(|i| matches!(i, Intent::Sound(SoundIntent::Drop { .. })));
        let Some(waiting) = self.waiting.take() else {
            return Ended::Nothing;
        };
        if took {
            return Ended::Nothing;
        }
        let (at, now) = ctx.input(|i| (i.pointer.latest_pos(), i.time));
        if at.is_some() {
            return Ended::Elsewhere(waiting.path);
        }
        if now - waiting.since > WAIT_S {
            return Ended::Lost;
        }
        self.waiting = Some(waiting);
        ctx.request_repaint();
        Ended::Waiting
    }

    /// A drop that came with no position and found no target yet, to hand to the Create view when it is on.
    #[cfg(feature = "create")]
    pub(crate) fn take_waiting(&mut self) -> Option<PathBuf> {
        self.waiting.take().map(|w| w.path)
    }

    /// Start reading the file dropped on `module`'s `target`.
    pub(crate) fn start(&mut self, module: &ModuleId, target: Target, path: PathBuf) {
        let Some(reader) = self.reader.as_mut() else {
            return;
        };
        self.next += 1;
        let ticket = self.next;
        let file =
            enth_import::asset::file_name(&path).unwrap_or_else(|| path.display().to_string());
        let job = match target {
            Target::Sound => Job::Asset { path },
            Target::Profile(_) => Job::Harmonics { path, start_s: 0.0 },
            Target::Bank => Job::Bank { path, start_s: 0.0 },
        };
        reader.start(ticket, job);
        self.changed = true;
        self.errors.remove(module);
        self.pending.insert(
            (module.clone(), area_index(target)),
            Pending {
                ticket,
                target,
                file,
            },
        );
    }

    /// A drop the editor refuses: its reason on the card.
    pub(crate) fn refuse(
        &mut self,
        module: &ModuleId,
        target: Target,
        message: String,
        hint: String,
    ) {
        self.changed = true;
        self.errors.insert(module.clone(), (message, hint, target));
    }

    /// Clear `module`'s error line.
    pub(crate) fn dismiss(&mut self, module: &ModuleId) {
        self.changed |= self.errors.remove(module).is_some();
    }

    /// Forgets the files being read and the results waiting (lane FXC, review 2 F9): the patch they were dropped on
    /// was replaced, so a later result is ignored rather than stored in a card of the new patch. Returns whether a
    /// file was being read.
    pub(crate) fn forget_reading(&mut self) -> bool {
        let reading = !self.pending.is_empty() || !self.ready.is_empty();
        self.pending.clear();
        self.ready.clear();
        self.changed |= reading;
        reading
    }

    /// Forgets the files being read for cards that left the patch, and their error lines (review 6, F1, lane FXD):
    /// a card added later takes the lowest free id of its kind, which may be the removed card's, and a late result
    /// would land in it. Nothing is said: the card the file was dropped on is gone.
    fn forget_removed(&mut self, patch: &Patch) {
        let before = (self.pending.len(), self.errors.len());
        self.pending.retain(|(m, _), _| patch.find(m).is_some());
        self.errors.retain(|m, _| patch.find(m).is_some());
        self.changed |= (self.pending.len(), self.errors.len()) != before;
    }

    /// At the top of a frame: the jobs that ended, applied to `session` (unless `hold`: a drag's gesture is open, and
    /// they wait for its end); a job whose card left the patch is forgotten first. Returns what to say on the status
    /// line (what was measured).
    pub(crate) fn poll(&mut self, session: &mut dyn SessionEdit, hold: bool) -> Option<String> {
        if let Some(reader) = self.reader.as_mut() {
            self.ready.extend(reader.finished());
        }
        self.forget_removed(session.patch());
        if hold || self.ready.is_empty() {
            return None;
        }
        let mut said = None;
        self.changed = true;
        for (ticket, result) in std::mem::take(&mut self.ready) {
            let Some(slot) = self
                .pending
                .iter()
                .find(|(_, p)| p.ticket == ticket)
                .map(|(slot, _)| slot.clone())
            else {
                continue; // a later drop there replaced it, or its card left the patch
            };
            let pending = self.pending.remove(&slot).expect("found");
            let module = slot.0;
            let outcome = match result {
                Ok(read) => apply(session, &module, pending.target, read),
                Err(e) => Err(error_line(&e)),
            };
            match outcome {
                Ok(line) => said = line.or(said),
                Err((line, hint)) => {
                    self.errors.insert(module, (line, hint, pending.target));
                }
            }
        }
        said
    }
}

/// What [`Sounds::end_frame`] found.
#[derive(Debug)]
pub(crate) enum Ended {
    /// No drop waited, or a target took it.
    Nothing,
    /// Dropped where no target takes files.
    Elsewhere(
        #[cfg_attr(
            not(feature = "create"),
            allow(dead_code, reason = "the Create view takes it")
        )]
        PathBuf,
    ),
    /// Still waiting for the pointer's position.
    Waiting,
    /// It waited [`WAIT_S`] and no position came.
    Lost,
}

/// The status line's words for a drop that came with no position ([`Ended::Lost`]).
pub const LOST: &str = "The host did not say where the file was dropped: drop it again on a card";

/// An error's one line on the card: the CLI's message, and its hint for the status line.
fn error_line(e: &ImportError) -> (String, String) {
    (e.message.clone(), e.hint.clone())
}

/// Applies one result to `session`. `Ok` holds what to say on the status line.
fn apply(
    session: &mut dyn SessionEdit,
    module: &ModuleId,
    target: Target,
    read: Read,
) -> Result<Option<String>, (String, String)> {
    let refused = |e: enth_session::SessionError| (e.to_string(), e.hint());
    match (target, read) {
        (Target::Sound, Read::Asset(sound)) => {
            let name = sound.name.clone().unwrap_or_default();
            let ops = store_ops(session.patch(), module, sound).map_err(|e| error_line(&e))?;
            session.edit(ops, None).map_err(refused)?;
            Ok(Some(format!("Stored {name} in {module}")))
        }
        (Target::Profile(b), Read::Harmonics { list, moment }) => {
            let which = if b { Which::B } else { Which::A };
            let levels = spectra::parse(which, &serde_json::Value::String(list))
                .map_err(|(_, e)| (e.to_string(), String::new()))?;
            gesture(session, spectra::set_ops(module, which, &levels)).map_err(refused)?;
            Ok(Some(measured(&moment)))
        }
        (
            Target::Bank,
            Read::Bank {
                ratios,
                levels,
                decays,
                moment,
            },
        ) => {
            let mut ops = Vec::new();
            for (field, list) in [
                (PartialField::Ratio, Some(ratios)),
                (PartialField::Level, Some(levels)),
                (PartialField::Decay, decays),
            ] {
                let Some(list) = list else { continue };
                let values = partial_lists::parse(field, &serde_json::Value::String(list))
                    .map_err(|(_, e)| (e.to_string(), String::new()))?;
                ops.extend(partial_lists::set_ops(module, field, &values));
            }
            gesture(session, ops).map_err(refused)?;
            Ok(Some(measured(&moment)))
        }
        // A result of another kind than the drop asked for cannot come (the job follows the target).
        _ => Ok(None),
    }
}

/// `ops` as one gesture over the body, as a stroke over the bars is (`Begin(Grip::Body)`, the sets, `End`), its sets
/// in one transaction: one undo step and one table build (a `pad`'s 30 to 90 ms once, not once a level).
fn gesture(session: &mut dyn SessionEdit, ops: Vec<Op>) -> Result<(), enth_session::SessionError> {
    let g = session.begin_gesture();
    let result = session.edit(ops, Some(g));
    session.end_gesture();
    result.map(|_| ())
}

/// The status line's words for a measurement: "Measured piano.wav at 0.00 s (250 ms): 220.0 Hz, A3".
fn measured(moment: &Moment) -> String {
    format!("Measured {}", moment.line())
}

/// The ops that store `sound` as `module`'s: the CLI's (`SetAsset` with the entry, then `UseAsset`), after taking the
/// module's old sound out of the patch when no other module plays it (so a few drops never fill the patch's 8
/// entries), the unbinding first so no cap is crossed on the way.
///
/// # Errors
/// The CLI's (`enth_import::asset::store`).
pub fn store_ops(
    patch: &Patch,
    module: &ModuleId,
    sound: enth_import::asset::Sound,
) -> Result<Vec<Op>, ImportError> {
    let stored = enth_import::asset::store(patch, sound, Provenance::default(), Some(module))?;
    let mut ops = Vec::new();
    if let Some(old) = patch.assets.uses.get(module)
        && *old != stored.id
    {
        ops = remove_ops(patch, module);
    }
    ops.extend(stored.ops);
    Ok(ops)
}

/// The ops that take `module`'s sound away: it plays none, and the entry leaves the patch when no other module plays
/// it. Empty when it has none.
pub fn remove_ops(patch: &Patch, module: &ModuleId) -> Vec<Op> {
    let Some(id) = patch.assets.uses.get(module) else {
        return Vec::new();
    };
    let mut ops = vec![Op::UseAsset {
        module: module.clone(),
        asset: None,
    }];
    if patch.assets.users(id).len() == 1 {
        ops.push(Op::SetAsset {
            id: *id,
            asset: None,
        });
    }
    ops
}

/// A body's drop area for `target` (see the [module docs](self)): outlined while files hover the window, washed while
/// the pointer is over it, and a drop there pushes [`SoundIntent::Drop`]. Nothing on a card that takes no files.
pub(crate) fn target(
    ui: &Ui,
    t: &Theme,
    view: &CardView,
    rect: Rect,
    target: Target,
    out: &mut Intents,
) {
    let (Some(_), CardKey::Module(module)) = (&view.file, &view.key) else {
        return;
    };
    // The area is a node of its own, named for what a drop does there (assistive tech, the tests).
    let label = area_label(&view.title, target);
    ui.interact(
        rect,
        super::cards::ids::card(&view.key).with(("sound drop", area_index(target))),
        egui::Sense::hover(),
    )
    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Group, true, &label));
    let drag: FileDrag = ui.ctx().data(|d| d.get_temp(drag_id())).unwrap_or_default();
    let here = drag.at.is_some_and(|at| rect.contains(at));
    if drag.hovering {
        let painter = ui.painter();
        let c = &t.color;
        if here {
            painter.rect_filled(rect, t.radius.small, c.accent.value_wash);
            painter.rect_stroke(
                rect,
                t.radius.small,
                t.stroke.thick(c.accent.value),
                egui::StrokeKind::Inside,
            );
            out.hovered = Some(Hovered {
                path: view.title.clone(),
                value: what(target).to_owned(),
                modulation: format!("Drop to {}", lower_first(what(target))),
            });
        } else {
            painter.rect_stroke(
                rect,
                t.radius.small,
                t.stroke.thin(c.accent.value),
                egui::StrokeKind::Inside,
            );
        }
    }
    if here && let Some(path) = drag.dropped {
        out.push(Intent::Sound(SoundIntent::Drop {
            module: module.clone(),
            target,
            path,
        }));
    }
}

/// A card's file line for `target` (lane UIC), drawn in `rect` at `align`: "Reading piano.wav…" while a file dropped
/// there is read, or the error of the last one in the error colour (the status line reads its hint, a click clears it).
/// Whether it drew one; `false` leaves `rect` to what it shows otherwise. The waveform body draws its own (its line).
pub(crate) fn file_line(
    ui: &Ui,
    t: &Theme,
    view: &CardView,
    rect: Rect,
    target: Target,
    align: egui::Align2,
    out: &mut Intents,
) -> bool {
    let (Some(file), CardKey::Module(module)) = (&view.file, &view.key) else {
        return false;
    };
    let (line, hint) = match (file.reading_on(target), &file.error, file.error_on) {
        (Some(name), _, _) => (reading_text(name), None),
        (None, Some((line, hint)), Some(on)) if on == target => (line.clone(), Some(hint.clone())),
        _ => return false,
    };
    let c = &t.color;
    let painter = ui.painter().with_clip_rect(rect);
    let at = align.pos_in_rect(&rect.shrink2(egui::vec2(t.space.tight, 0.0)));
    let ink = if hint.is_some() {
        c.score.bad
    } else {
        c.text.label
    };
    let galley = painter.layout_no_wrap(line.clone(), t.text.label.clone(), ink);
    let text = align.anchor_size(at, galley.size());
    painter.rect_filled(text.expand(t.space.tight), t.radius.small, c.surface.card);
    painter.galley(text.min, galley, ink);
    let response = ui.interact(
        text,
        super::cards::ids::card(&view.key).with(("file line", area_index(target))),
        egui::Sense::click(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &line));
    if response.hovered() {
        out.hovered = Some(Hovered {
            path: view.title.clone(),
            value: line,
            modulation: hint.clone().unwrap_or_default(),
        });
    }
    if hint.is_some() && response.clicked() {
        out.push(Intent::Sound(SoundIntent::Dismiss(module.clone())));
    }
    true
}

/// The name of a card's drop area: "Attack 1 sound", "Spectrum 1 profile A", "Partials 1 partials".
pub fn area_label(title: &str, target: Target) -> String {
    match target {
        Target::Sound => format!("{title} sound"),
        Target::Profile(false) => format!("{title} profile A"),
        Target::Profile(true) => format!("{title} profile B"),
        Target::Bank => format!("{title} partials"),
    }
}

fn area_index(target: Target) -> u8 {
    match target {
        Target::Sound => 0,
        Target::Profile(false) => 1,
        Target::Profile(true) => 2,
        Target::Bank => 3,
    }
}

/// What a drop on `target` does, in a few words.
pub fn what(target: Target) -> &'static str {
    match target {
        Target::Sound => "Store this sound",
        Target::Profile(false) => "Measure profile A from this sound",
        Target::Profile(true) => "Measure profile B from this sound",
        Target::Bank => "Measure the partials from this sound",
    }
}

/// `text` with only its first letter in lower case ("Measure profile A …" becomes "measure profile A …": the
/// profile letter keeps its case, which a whole-string `to_lowercase` lost).
fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The reading line a card shows while its job runs: "Reading piano.wav…".
pub fn reading_text(file: &str) -> String {
    format!("Reading {file}{}", crate::theme::glyph::MENU)
}

/// The patch's sound of `module`, for its card: the entry when its data is there.
pub fn sound_of(patch: &Patch, module: &ModuleId) -> Option<Arc<enth_patch::asset::Asset>> {
    patch.assets.of(module).filter(|a| a.is_present()).cloned()
}

/// A drop refused before reading: the editor is `restricted` (Recreate mode, a round, a duel or a live lesson: the
/// editor's own flag, lane UIA), or the module or a list the drop sets is locked or hidden by the overlay. The line and
/// hint the card shows.
pub(crate) fn refusal(
    patch: &Patch,
    overlay: &dyn super::overlay::Overlay,
    restricted: bool,
    module: &ModuleId,
    target: Target,
) -> Option<(String, String)> {
    use super::overlay::Emphasis;
    if restricted {
        return Some((
            "No sounds are dropped in Recreate or a lesson".to_owned(),
            "a round compares your patch with its target and a lesson step keeps what it teaches: drop the file in the Synth editor".to_owned(),
        ));
    }
    let (_, m) = patch.find(module)?;
    let keys: Vec<String> = match target {
        Target::Sound => Vec::new(),
        Target::Profile(b) => (1..=enth_patch::catalogue::SPECTRUM_HARMONICS)
            .map(|k| format!("{}{k}", if b { 'b' } else { 'a' }))
            .collect(),
        Target::Bank => ["r", "l", "d"]
            .iter()
            .flat_map(|f| (1..=enth_patch::catalogue::PARTIALS).map(move |k| format!("{f}{k}")))
            .collect(),
    };
    let blocked = overlay.module_locked(module)
        || overlay.module(module) == Emphasis::Hidden
        || keys.iter().any(|k| {
            m.kind.params().iter().any(|s| s.key == k)
                && enth_patch::ParamAddr::module(module.clone(), k).is_ok_and(|a| {
                    overlay.locked(&a) || overlay.param(&a).emphasis == Emphasis::Hidden
                })
        });
    blocked.then(|| {
        (
            "Locked in this lesson step".to_owned(),
            "the step keeps this sound as it is, so you hear only what the lesson teaches"
                .to_owned(),
        )
    })
}

#[cfg(test)]
mod lower_first_tests {
    use super::*;

    #[test]
    fn the_status_line_keeps_the_profile_letter() {
        assert_eq!(
            lower_first(what(Target::Profile(false))),
            "measure profile A from this sound"
        );
        assert_eq!(
            lower_first(what(Target::Profile(true))),
            "measure profile B from this sound"
        );
        assert_eq!(lower_first(what(Target::Sound)), "store this sound");
        assert_eq!(lower_first(""), "");
    }
}
