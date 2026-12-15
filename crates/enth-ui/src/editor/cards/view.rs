//! The read model: what a card shows, built from the patch and the catalogue every frame (report 02 measured the
//! whole editor's at about 5 % of a frame, so nothing is cached). A card is a module instance or a built-in; a
//! parameter is a `ParamSpec` with its address and plain value. Nothing here is written per module kind.

use std::sync::Arc;

use enth_params::{ParamSpec, Tier};
use enth_patch::asset::Asset;
use enth_patch::catalogue::Builtin;
use enth_patch::{
    ModSource, ModuleId, ModuleInstance, ModuleKind, ParamAddr, Patch, Section, SlotIndex, Target,
};

use super::present;
use crate::editor::add_module::Place;
use crate::editor::modulate::DropCheck;
use crate::editor::overlay::{Emphasis, Pointer};
use crate::editor::sounds::FileState;
use crate::theme::{Category, Score};

/// Which card: a module by its id, or one of the built-ins. Stable across moves, relabels and layouts.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CardKey {
    Module(ModuleId),
    Voice,
    Master,
}

/// What a card presents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardKind {
    Module(ModuleKind),
    Voice,
    Master,
}

/// The tiers a card shows before its "More" disclosure is opened: basic and intermediate, so an oscillator shows
/// its eight sound-design controls and keeps the three phase controls behind "More" (the layout handoff's "~8
/// visible + 3 advanced").
pub const VISIBLE_TIER: Tier = Tier::Intermediate;

/// One route into a parameter, for the status line.
#[derive(Clone, Debug, PartialEq)]
pub struct RouteView {
    pub src: ModSource,
    /// The source's short name ("LFO 1", "Vel", "M1").
    pub name: String,
    /// Percent of the destination's range.
    pub depth: f32,
}

/// One parameter of a card.
#[derive(Clone, Debug, PartialEq)]
pub struct ParamView {
    pub addr: ParamAddr,
    pub spec: &'static ParamSpec,
    /// The plain value in the patch.
    pub value: f32,
    /// The modulated value the engine uses now, normalised, when it differs (the engine's telemetry, lane ED2):
    /// drawn as the knob's modulation arc.
    pub live: Option<f32>,
    /// The routes into this parameter, in summation order.
    pub routes: Vec<RouteView>,
    /// The span its routes can reach, normalised (`enth_patch::modulation_range`), when they move it at all: the
    /// knob's static modulation arc (lane ED2).
    pub range: Option<(f32, f32)>,
    /// While a source's ⊕ is dragged: what dropping it here would do (lane ED2, `editor::modulate`).
    pub drop: Option<DropCheck>,
    /// The host automation slots that drive it, in slot order (the "Automate" menu and the status line).
    pub slots: Vec<SlotIndex>,
    /// How strongly it is shown (the editor's [`Overlay`](crate::editor::overlay::Overlay); normal in P1b).
    pub emphasis: Emphasis,
    /// A score ring from a challenge's results (none in P1b).
    pub score: Option<Score>,
    /// A revealed hint points here (a Recreate round, lane HINT; from the editor's
    /// [`Overlay`](crate::editor::overlay::Overlay)): drawn as an outline, with the way to turn it when the hint says.
    pub hint: Option<Pointer>,
    /// The lesson step locks it (lane LUI; from the editor's [`Overlay`](crate::editor::overlay::Overlay)): drawn with
    /// a lock glyph, and hovering it says why. The session refuses its edits either way. False outside a lesson.
    pub locked: bool,
}

impl ParamView {
    /// The value normalised by the spec's own scale (power, log or linear).
    pub fn norm(&self) -> f32 {
        self.spec.to_norm(self.value)
    }
}

/// One card.
#[derive(Clone, Debug, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "a view model: independent facts a card draws (lane LUI added the lesson's highlight and lock)"
)]
pub struct CardView {
    pub key: CardKey,
    pub kind: CardKind,
    /// The module's label, else its short kind name and number ("Osc 2"), or "Voice" / "Master".
    pub title: String,
    /// The module's enable switch; `None` for the built-ins, which can't be bypassed.
    pub enabled: Option<bool>,
    /// This envelope is the voice's amplitude envelope.
    pub amp_env: bool,
    /// Every parameter, in spec order.
    pub params: Vec<ParamView>,
    /// Parameters up to this tier show; the rest wait behind "More".
    pub visible: Tier,
    /// "More" is open (editor view state the editor keeps, toggled by [`super::Intent::ShowMore`]).
    pub more_open: bool,
    /// The card is a generator that another generator's audio input can take (the patch has one: a `wt`): it shows the
    /// ⊕ handle that makes an audio route by drag (lane EDS). False for everything else, so a P1 patch's cards are
    /// what they were.
    pub audio_source: bool,
    /// The card's audio inputs (`wt`'s `pm` and `am`) show whatever their tier, so a generator's handle can be dropped
    /// on them (lane EDS; a dense layout sets it, layout 1 leaves it false).
    pub audio_shown: bool,
    /// The card is drawn by a dense layout (lane EDS): its cells are narrower, so its labels and values use the shorter
    /// forms of [`present::DENSE_LABELS`] and [`present::DENSE_ITEMS`].
    pub dense: bool,
    /// Where a module sits in its section, for the card's "…" menu (lane AM); `None` for the built-ins, which have
    /// no menu.
    pub place: Option<Place>,
    /// A score ring on the module's enable toggle (a Recreate round's enable-flag row, lane RUI; from the editor's
    /// [`Overlay`](crate::editor::overlay::Overlay)). None outside a round.
    pub enable_score: Option<Score>,
    /// A revealed hint points at this module (a Recreate round, lane HINT; from the editor's
    /// [`Overlay`](crate::editor::overlay::Overlay)): the card is outlined. False outside a round.
    pub hinted: bool,
    /// A lesson step is about this module as a whole (lane LUI; the overlay's `Emphasis::Highlighted` on the module):
    /// the card gets the thin highlight outline. False outside a lesson.
    pub highlighted: bool,
    /// A lesson step locks this module as a whole (lane LUI): the lock glyph on its title row; every parameter is
    /// locked too. False outside a lesson.
    pub locked: bool,
    /// One line the card says where its display would be (lane UIB): an asset kind (`attack`, `grain`) with no sound
    /// stored for it, or whose stored sound's data is missing, plays silence, and its card says so.
    pub note: Option<Note>,
    /// The sound an asset kind plays, when its data is in the patch (lane UIC): the waveform body draws it.
    pub sound: Option<Arc<Asset>>,
    /// The card's sound files (lane UIC, [`sounds`](crate::editor::sounds)): what is being read for it and the last
    /// error. `None` where the editor takes no files (the shell gave it no reader) and on the built-ins; the editor
    /// fills it in.
    pub file: Option<FileState>,
}

/// What a card's one-line note says (lane UIB, [`CardView::note`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    /// An asset kind with no sound stored for it.
    NoSound,
    /// An asset kind whose stored sound is a reference whose data is not in the patch (docs/assets.md).
    SoundMissing,
}

impl Note {
    /// The note of `module` in `patch`: `None` for a kind that plays no asset, and for one whose sound is there.
    pub fn of(patch: &Patch, module: &ModuleInstance) -> Option<Note> {
        if !module.kind.takes_asset() {
            return None;
        }
        match patch.assets.of(&module.id) {
            None => Some(Note::NoSound),
            Some(asset) if !asset.is_present() => Some(Note::SoundMissing),
            Some(_) => None,
        }
    }

    /// The line on the card.
    pub fn text(self) -> &'static str {
        match self {
            Note::NoSound => "No sound stored",
            Note::SoundMissing => "Sound data missing",
        }
    }

    /// What the status line adds over it: how to store one.
    pub fn help(self, module: &ModuleId) -> String {
        match self {
            Note::NoSound => format!(
                "It plays silence until a sound is stored: drop a sound file here (WAV, AIFF, FLAC, Ogg Vorbis, MP3), or enth asset add PATCH SOUND --to {module}"
            ),
            Note::SoundMissing => format!(
                "The patch names a sound whose data it does not hold: it plays silence until the sound is added again (drop the file here, or enth asset add PATCH SOUND --to {module})"
            ),
        }
    }
}

impl CardView {
    /// The card of a module in `patch`.
    pub fn module(patch: &Patch, module: &ModuleInstance) -> Self {
        let params = module
            .kind
            .params()
            .iter()
            .zip(&module.values)
            .filter_map(|(spec, &value)| {
                let addr = ParamAddr::module(module.id.clone(), spec.key).ok()?;
                Some(param_view(patch, addr, spec, value))
            })
            .collect();
        CardView {
            key: CardKey::Module(module.id.clone()),
            kind: CardKind::Module(module.kind),
            title: module
                .label
                .clone()
                .unwrap_or_else(|| title(module.kind, &module.id)),
            enabled: Some(module.enabled),
            amp_env: patch.voice.amp_env == module.id,
            params,
            visible: present::visible_tier(CardKind::Module(module.kind)),
            more_open: false,
            audio_source: false,
            audio_shown: false,
            dense: false,
            place: Place::of(patch, &module.id),
            enable_score: None,
            hinted: false,
            highlighted: false,
            locked: false,
            note: Note::of(patch, module),
            sound: module
                .kind
                .takes_asset()
                .then(|| crate::editor::sounds::sound_of(patch, &module.id))
                .flatten(),
            file: None,
        }
    }

    /// The built-in `voice` card.
    pub fn voice(patch: &Patch) -> Self {
        Self::builtin(patch, Builtin::Voice)
    }

    /// The built-in `master` card.
    pub fn master(patch: &Patch) -> Self {
        Self::builtin(patch, Builtin::Master)
    }

    fn builtin(patch: &Patch, builtin: Builtin) -> Self {
        let (key, kind, title, target) = match builtin {
            Builtin::Voice => (CardKey::Voice, CardKind::Voice, "Voice", Target::Voice),
            Builtin::Master => (CardKey::Master, CardKind::Master, "Master", Target::Master),
        };
        let params = builtin
            .params()
            .iter()
            .filter_map(|spec| {
                let addr = ParamAddr::new(target.clone(), spec.key).ok()?;
                let value = patch.value(&addr)?;
                Some(param_view(patch, addr, spec, value))
            })
            .collect();
        CardView {
            key,
            kind,
            title: title.to_owned(),
            enabled: None,
            amp_env: false,
            params,
            visible: VISIBLE_TIER,
            more_open: false,
            audio_source: false,
            audio_shown: false,
            dense: false,
            place: None,
            enable_score: None,
            hinted: false,
            highlighted: false,
            locked: false,
            note: None,
            sound: None,
            file: None,
        }
    }

    /// With "More" open or closed.
    #[must_use]
    pub fn with_more(mut self, open: bool) -> Self {
        self.more_open = open;
        self
    }

    /// The parameter with this key.
    pub fn param(&self, key: &str) -> Option<&ParamView> {
        self.params.iter().find(|p| p.spec.key == key)
    }

    /// Whether `p` shows before "More": its tier is visible, or it is an audio input and [`audio_shown`](Self::audio_shown).
    /// A kind with a purpose-made body (lane UIB, [`bodies`](super::bodies)) says it for itself.
    fn is_shown(&self, p: &ParamView) -> bool {
        if let Some(body) = super::bodies::of(self.kind) {
            return (body.shown)(self, p);
        }
        p.spec.learn.tier <= self.visible || (self.audio_shown && p.spec.flags.audio)
    }

    /// The parameters shown before "More".
    pub fn shown(&self) -> impl Iterator<Item = &ParamView> {
        self.params.iter().filter(|p| self.is_shown(p))
    }

    /// The parameters behind "More".
    pub fn hidden(&self) -> impl Iterator<Item = &ParamView> {
        self.params.iter().filter(|p| !self.is_shown(p))
    }

    /// A revealed hint points at one of its controls that "More" hides now: the card is outlined instead, so the
    /// player knows where to look (lane HINT).
    pub fn hint_behind_more(&self) -> bool {
        !self.more_open && self.hidden().any(|p| p.hint.is_some())
    }

    /// Whether the card has a "More" disclosure.
    pub fn has_more(&self) -> bool {
        self.hidden().next().is_some()
    }

    /// The parameters drawn now: the shown ones, and the hidden ones when "More" is open.
    pub fn drawn(&self) -> impl Iterator<Item = &ParamView> {
        self.shown().chain(self.hidden().filter(|_| self.more_open))
    }

    /// The category stripe.
    pub fn category(&self) -> Category {
        present::category(self.kind)
    }

    /// The text after the title: the header enum's item ("Saw", "Low-pass"), or "Amp env" for the amplitude
    /// envelope.
    pub fn kind_text(&self) -> Option<&'static str> {
        if self.amp_env {
            return Some("Amp env");
        }
        let key = present::header_enum(self.kind)?;
        let p = self.param(key)?;
        p.spec.enum_item(p.value).map(|i| i.name)
    }

    /// "Filter 1 › Cutoff".
    pub fn path(&self, spec: &ParamSpec) -> String {
        format!("{} {} {}", self.title, crate::theme::glyph::PATH, spec.name)
    }
}

fn param_view(patch: &Patch, addr: ParamAddr, spec: &'static ParamSpec, value: f32) -> ParamView {
    let routes = patch
        .routes
        .iter()
        .filter(|r| r.dst == addr)
        .map(|r| RouteView {
            name: source_name(patch, &r.src),
            src: r.src.clone(),
            depth: r.depth,
        })
        .collect();
    let slots = enth_session::bridge::slots_for(patch, &addr).collect();
    ParamView {
        addr,
        spec,
        value,
        live: None,
        routes,
        range: None,
        drop: None,
        slots,
        emphasis: Emphasis::Normal,
        score: None,
        hint: None,
        locked: false,
    }
}

/// "osc2" → "Osc 2". An id that isn't the kind's prefix and a number is shown as it is.
pub(crate) fn title(kind: ModuleKind, id: &ModuleId) -> String {
    let short = present::short_name(kind);
    match id.as_str().strip_prefix(kind.spec().id_prefix) {
        Some(n) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => format!("{short} {n}"),
        _ => id.as_str().to_owned(),
    }
}

/// A modulation source's short name: the module's card title ("Env 2", "LFO 1"), "Vel", "Key", "Wheel", "M3",
/// "Press", "Timbre".
pub fn source_name(patch: &Patch, src: &ModSource) -> String {
    match src {
        ModSource::Module(id) => match patch.find(id) {
            Some((_, m)) => m.label.clone().unwrap_or_else(|| title(m.kind, id)),
            None => id.as_str().to_owned(),
        },
        ModSource::Velocity => "Vel".to_owned(),
        ModSource::Key => "Key".to_owned(),
        ModSource::ModWheel => "Wheel".to_owned(),
        ModSource::Macro(i) => format!("M{}", i.one_based()),
        ModSource::Pressure => "Press".to_owned(),
        ModSource::Timbre => "Timbre".to_owned(),
    }
}

/// The cards of one section, in order.
pub fn section(patch: &Patch, section: Section) -> Vec<CardView> {
    patch
        .section(section)
        .iter()
        .map(|m| CardView::module(patch, m))
        .collect()
}

/// Every card: the four sections in file order, then `voice` and `master`.
pub fn all(patch: &Patch) -> Vec<CardView> {
    let mut cards: Vec<CardView> = Section::ALL
        .into_iter()
        .flat_map(|s| section(patch, s))
        .collect();
    cards.push(CardView::voice(patch));
    cards.push(CardView::master(patch));
    cards
}
