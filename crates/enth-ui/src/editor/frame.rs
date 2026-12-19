//! The editor: one frame drawn from the session through a layout, and its intents applied at the end (lane ED1).
//!
//! [`Editor::frame`] runs inside the shell's lock on the session (the plugin's `Shared::with_session`, the dev
//! window's own session): it reads the patch through [`SessionView`], cuts the window into the layout's regions,
//! draws each region's component from fresh read models (nothing is cached across frames), then applies the frame's
//! intents in order through [`SessionEdit`] ([`Editor::apply`]). It never pumps, folds or drains: the shell does
//! those around it, and forwards host writes after unlocking (docs/plugin.md, docs/editor.md).
//!
//! Editor view state that is not in the patch lives here: the open drag's gesture, the cards whose "More" is open,
//! the layout, the overlay and a notice for the status line. egui's own state (scroll offsets, the "Type value…"
//! field) is keyed by stable ids, so it follows a control through a re-layout.

use std::collections::BTreeSet;
use std::time::Duration;

use egui::{Context, DragAndDrop, Rect, Ui, Vec2};
use enth_patch::history::GestureId;
use enth_patch::modulation::source_span;
use enth_patch::{ModSource, ParamAddr, Patch, Section, modulation_range};
use enth_session::{SessionEdit, SessionView};

use super::add_module::{self, Room};
use super::browser::{self, Presets};
use super::cards::view::{self, CardView, VISIBLE_TIER};
use super::cards::{CardKey, Intent, Intents, ids};
use super::describe;
use super::layout::{Density, Layout, LayoutError, LayoutSpec, Part, Placed, Region};
use super::live::{Fingerprint, Live};
use super::midi::MidiView;
use super::modulate::{self, SourceDrag};
use super::overlay::{self, NoOverlay, Overlay};
use super::regions::{
    CardRegion, Header, HeaderView, MacroView, Macros, MatrixView, Output, OutputState, OutputView,
    Overview, SourceView, Status,
};
use crate::Theme;

/// What the last frame drew, for tests and the dev window: where the regions went and what did not fit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameReport {
    /// The region rectangles, in tree order.
    pub regions: Vec<Placed>,
    /// Content that reached past its region, by part (`"sources"`, …, `"overview.tiles"`, `"overview.matrix"`), in
    /// px per axis. Only entries over half a pixel are listed: an empty list means nothing scrolls.
    pub overflow: Vec<(&'static str, Vec2)>,
    /// The next frame the editor asked egui for (lane ED2): `motion.scope_interval()` (1/60 s; lane AM, R1/S1) while
    /// visible live data changes, `None` when it sleeps on the tap (0 frames until input or new data).
    pub repaint: Option<Duration>,
    /// The density the frame drew with (lane EDS): [`Density::Dense`] for the dense layout, the editor's own or layout 1's
    /// place taken by it for a patch of S2a's kinds.
    pub density: Density,
}

impl FrameReport {
    /// The rectangle of `region`, if the layout gave it space.
    pub fn rect(&self, region: Region) -> Option<Rect> {
        self.regions
            .iter()
            .find(|p| p.region == region)
            .map(|p| p.rect)
    }
}

/// The status line's words when the patch was replaced while a dropped sound file was read (lane FXC, F9): the read
/// belonged to the old patch and is dropped.
const DROP_AGAIN: &str = "The patch changed while a dropped file was read: drop it again";

/// The editor. See the [module docs](self).
pub struct Editor {
    layout: Layout,
    /// The theme the layout's tokens were resolved against.
    resolved_for: Theme,
    /// `resolved_for` with the dense cards' sizes (lane EDS): what the card regions of a dense layout draw with.
    dense_theme: Theme,
    /// The built-in layout `dense` (lane EDS), drawn in `layout`'s place while [`Editor::set_auto_dense`] is on, `layout`
    /// is layout 1 and the patch holds a module of one of S2a's kinds.
    dense_layout: Layout,
    /// Whether a patch of S2a's kinds is drawn in the dense layout (see [`Editor::set_auto_dense`]).
    auto_dense: bool,
    /// Whether the header shows the MIDI menu (see [`Editor::set_midi_settings`]).
    midi_settings: bool,
    /// The gesture a drag opened, until its `End` (or the pointer's release anywhere).
    gesture: Option<GestureId>,
    /// The edits a drag holds back until its release (lane UIB): the structural edits of a kind whose plan takes
    /// longer than a frame to build ([`bodies::held`](crate::editor::cards::bodies::held): a `pad` rebuilds its table,
    /// 30 to 90 ms). The cards show them as they are made; the session gets them all at the release, in the drag's
    /// gesture (one undo step, one plan), so the editor's thread never builds a table a frame.
    held: Vec<(ParamAddr, f32)>,
    /// The patch generation ([`SessionView::patch_generation`](enth_session::SessionView::patch_generation)) the open
    /// drag began in (lane FXC, review 2 F9): the drag and its held edits belong to that patch only.
    drag_generation: u64,
    /// A drag whose patch was replaced under it (a host state load, a preset load, a round's seat): its control goes
    /// on sending values until the pointer's release, and they are dropped, never written into the new patch.
    stale_drag: bool,
    /// The patch generation the last frame drew: when it changes, the field being typed, the rename, the source being
    /// dragged and the files being read are dropped ([`Editor::follow_patch`]).
    seen_generation: u64,
    /// Cards whose "More" disclosure is open.
    more: BTreeSet<CardKey>,
    overlay: Box<dyn Overlay + Send + Sync>,
    /// Shown on the status line's right end (a refused `ENTH_LAYOUT`, the dev window's layout name).
    notice: String,
    /// What the last add or removal did ("Removed Filter 1 and 2 routes"; lane AM), shown on the status line's right
    /// end in the notice's place until the next edit.
    said: Option<String>,
    report: FrameReport,
    /// Telemetry and repaint gating (lane ED2).
    live: Live,
    /// The output region's mode, meters and spectrum.
    output: OutputState,
    /// The preset browser (lane PBU): its store, the sheet over the body, the crash offer.
    presets: Presets,
    /// Sound files dropped on cards (lane UIC): the shell's reader, the jobs on their way, the cards' error lines.
    sounds: super::sounds::Sounds,
    /// egui's input time at the last frame (the meters fall by the time between frames).
    last_time: Option<f64>,
    /// The Recreate bar's state (lane SKR's skeleton): the round view the shell handed over, the round intents
    /// waiting for it, the blind-rating question.
    #[cfg(feature = "recreate")]
    recreate: super::recreate::bar::Recreate,
    /// The Learn state (lane SKL's minimal panel, F2l; lane LUI's view): the shell's lessons, the session's lesson
    /// read model, the pane and the intents waiting for the session.
    #[cfg(feature = "learn")]
    learn: super::learn::Learn,
    /// The built-in layout `learn` (lane LUI), drawn while the lesson pane shows unless `layout` places the `lesson`
    /// region itself.
    #[cfg(feature = "learn")]
    learn_layout: Layout,
    /// The built-in layout `learn_beside` (lane UIL), drawn in `learn_layout`'s place while a column (Create, the duel
    /// card, Ear) is open beside the lesson pane: what the two leave is too narrow for `learn`'s columns of cards.
    #[cfg(feature = "learn")]
    learn_beside_layout: Layout,
    /// The built-in layout `beside` (lane UIL), drawn in layout 1's place while a column (Create, the duel card, Ear)
    /// is open at the window's right edge: dense cards in lanes, so no card is cut by the column.
    #[cfg(any(feature = "create", feature = "duel", feature = "ear"))]
    beside_layout: Layout,
    /// The Create state (lane SK3's minimal panel, F2s; lane PUI's view): the session's create read model, the chosen
    /// file, the panel and the intents waiting for the session.
    #[cfg(feature = "create")]
    create: super::create::Create,
    /// The duel card's state (lane SKD's minimal card, F2d; lane DUI's card): the session's duel read model and the
    /// shell's codes, the paste box, the card and the intents waiting for the session.
    #[cfg(feature = "duel")]
    duel: super::duel::Duel,
    /// The Ear panel's state (lane SKE's minimal panel, F2e; lane EUI's view): the session's ear run, the level, the
    /// queued intents.
    #[cfg(feature = "ear")]
    ear: super::ear::Ear,
}

impl std::fmt::Debug for Editor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Editor")
            .field("layout", &self.layout.name())
            .field("gesture", &self.gesture)
            .field("held", &self.held)
            .field("more", &self.more)
            .finish_non_exhaustive()
    }
}

impl Default for Editor {
    /// The editor with layout 1 ("lanes") for the dark theme.
    fn default() -> Self {
        Editor::new(&Theme::dark())
    }
}

impl Editor {
    /// An editor with layout 1, "lanes".
    pub fn new(theme: &Theme) -> Self {
        let layout = Layout::new(LayoutSpec::lanes(), theme)
            .or_else(|_| Layout::new(LayoutSpec::lanes(), &Theme::dark()))
            .unwrap_or_else(|e| unreachable!("the built-in layout checks: {e}"));
        Editor {
            layout,
            resolved_for: theme.clone(),
            dense_theme: theme.dense(),
            dense_layout: dense_layout(theme),
            auto_dense: false,
            midi_settings: false,
            gesture: None,
            held: Vec::new(),
            drag_generation: 0,
            stale_drag: false,
            seen_generation: 0,
            more: BTreeSet::new(),
            overlay: Box::new(NoOverlay),
            notice: String::new(),
            said: None,
            report: FrameReport::default(),
            live: Live::default(),
            output: OutputState::default(),
            presets: Presets::default(),
            sounds: super::sounds::Sounds::default(),
            last_time: None,
            #[cfg(feature = "recreate")]
            recreate: super::recreate::bar::Recreate::default(),
            #[cfg(feature = "learn")]
            learn: super::learn::Learn::default(),
            #[cfg(feature = "learn")]
            learn_layout: learn_layout(theme),
            #[cfg(feature = "learn")]
            learn_beside_layout: builtin_layout("learn_beside", theme),
            #[cfg(any(feature = "create", feature = "duel", feature = "ear"))]
            beside_layout: builtin_layout("beside", theme),
            #[cfg(feature = "create")]
            create: super::create::Create::default(),
            #[cfg(feature = "duel")]
            duel: super::duel::Duel::default(),
            #[cfg(feature = "ear")]
            ear: super::ear::Ear::default(),
        }
    }

    /// An editor with `spec`, if it checks.
    pub fn with_layout(spec: LayoutSpec, theme: &Theme) -> Result<Self, LayoutError> {
        let mut editor = Editor::new(theme);
        editor.set_layout(spec, theme)?;
        Ok(editor)
    }

    /// Switch to `spec` (between frames; a drag in flight continues, since every control keeps its id). On error the
    /// current layout stays.
    pub fn set_layout(&mut self, spec: LayoutSpec, theme: &Theme) -> Result<(), LayoutError> {
        self.layout = Layout::new(spec, theme)?;
        theme.clone_into(&mut self.resolved_for);
        Ok(())
    }

    /// Whether the header shows the MIDI menu (lane PLG: the instance's bend range and MPE mode, see
    /// [`super::midi`]). Off by default, so the editor's snapshots and the REAPER click points keep their header; the
    /// plugin turns it on.
    pub fn set_midi_settings(&mut self, on: bool) {
        self.midi_settings = on;
    }

    /// Whether a patch with a module of S2a's kinds (see [`holds_s2a`]) is drawn in the built-in `dense` layout while
    /// the editor's own layout is layout 1 (lane EDS). Off by default, so an editor built for a test or a layout
    /// file draws exactly the layout it was given; the shell turns it on unless `ENTH_LAYOUT` named a layout.
    pub fn set_auto_dense(&mut self, on: bool) {
        self.auto_dense = on;
    }

    /// The layout in use.
    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// Lay `overlay` over the editor (Learn and Recreate; P1b keeps [`NoOverlay`]).
    pub fn set_overlay(&mut self, overlay: Box<dyn Overlay + Send + Sync>) {
        self.overlay = overlay;
    }

    /// Text for the status line's right end (`ENTH_LAYOUT` refused, the dev window's layout name); empty for none.
    pub fn set_notice(&mut self, notice: impl Into<String>) {
        self.notice = notice.into();
    }

    /// What the last frame drew.
    pub fn report(&self) -> &FrameReport {
        &self.report
    }

    /// Whether a drag's gesture is open.
    pub fn gesture_open(&self) -> bool {
        self.gesture.is_some()
    }

    /// Whether `card`'s "More" disclosure is open.
    pub fn more_open(&self, card: &CardKey) -> bool {
        self.more.contains(card)
    }

    /// The window opened (the shell's `build()`, every time): live feedback starts from the session's telemetry tap,
    /// now or as soon as the session has one (lane ED2). Until then the editor shows no telemetry and asks for no
    /// frames of its own.
    pub fn open(&mut self, session: &dyn SessionView, theme: &Theme) {
        self.live
            .open(session, usize::from(theme.size.output.scope_samples));
        self.last_time = None;
    }

    /// The window closed (or hid): the tap stops publishing and the editor asks for no more frames.
    pub fn close(&mut self) {
        self.live.close();
        self.presets.closed();
    }

    /// The live state (telemetry, for tests and the dev window).
    pub fn live(&self) -> &Live {
        &self.live
    }

    /// The preset browser (lane PBU): what covers the body, the list, the last message.
    pub fn presets(&self) -> &Presets {
        &self.presets
    }

    /// The preset browser, to hand it the shell's store ([`Presets::set_store`]) and crash reports
    /// ([`Presets::offer_crash`]).
    pub fn presets_mut(&mut self) -> &mut Presets {
        &mut self.presets
    }

    /// Sound files dropped on cards (lane UIC): the jobs on their way and the cards' error lines.
    pub fn sounds(&self) -> &super::sounds::Sounds {
        &self.sounds
    }

    /// Sound files dropped on cards (lane UIC), to hand it the shell's reader ([`Sounds::set_reader`]): until then the
    /// cards take no files.
    ///
    /// [`Sounds::set_reader`]: super::sounds::Sounds::set_reader
    pub fn sounds_mut(&mut self) -> &mut super::sounds::Sounds {
        &mut self.sounds
    }

    /// Before a frame (lane SKR, the Recreate hook): the session's round, from `GameEdit::round()`. A shell that
    /// plays rounds calls it every frame; until one does, the header shows no Recreate bar.
    #[cfg(feature = "recreate")]
    pub fn set_round(&mut self, round: Option<enth_session::game::RoundView>) {
        self.recreate.set_round(round);
    }

    /// After a frame (lane SKR): apply the bar's queued round intents to the shell's `game` (the session, which the
    /// editor otherwise sees only as a `SessionEdit`), with `seed` for a round from settings.
    #[cfg(feature = "recreate")]
    pub fn apply_game(
        &mut self,
        game: &mut dyn enth_session::game::GameEdit,
        seed: &mut dyn FnMut() -> u64,
    ) {
        self.recreate.apply(game, seed);
    }

    /// Before handing worker results back to the session (lane SKR): a score waits while the blind rating is asked.
    #[cfg(feature = "recreate")]
    pub fn hold_scores(
        &mut self,
        results: Vec<(enth_session::game::JobId, enth_session::game::JobResult)>,
    ) -> Vec<(enth_session::game::JobId, enth_session::game::JobResult)> {
        self.recreate.hold_scores(results)
    }

    /// The Recreate bar's state (tests).
    #[cfg(feature = "recreate")]
    pub fn recreate(&self) -> &super::recreate::bar::Recreate {
        &self.recreate
    }

    /// Before a frame (lane SKL, F2l): the session's lesson (`LearnEdit::lesson()`), as `set_round` hands over a
    /// round.
    #[cfg(feature = "learn")]
    pub fn set_lesson(&mut self, lesson: Option<enth_session::learn::LearnView>) {
        self.learn.set_lesson(lesson);
    }

    /// When the window opens (lane SKL): the shell's installed lessons and the packs it refused. Lane LUI's
    /// [`Editor::set_library`] also gives the pack titles, the tracks and the progress file.
    #[cfg(feature = "learn")]
    pub fn set_lessons(&mut self, lessons: Vec<enth_learn::LessonBundle>, problems: Vec<String>) {
        self.learn.set_lessons(lessons, problems);
    }

    /// When the window opens (lane LUI): the shell's library (every installed pack, the refused ones as problems)
    /// and the progress file, for the lesson browser.
    #[cfg(feature = "learn")]
    pub fn set_library(
        &mut self,
        library: &enth_learn::store::Library,
        progress: enth_learn::Progress,
    ) {
        self.learn.set_library(library, progress);
    }

    /// When the window opens (lane LFU): the Packs folder, for the lesson browser's "Open packs folder".
    #[cfg(feature = "learn")]
    pub fn set_packs_folder(&mut self, folder: Option<String>) {
        self.learn.set_packs_folder(folder);
    }

    /// After a frame (lane LFU): whether "Open packs folder" was clicked; the shell makes the folder if missing and
    /// opens it (egui's `OpenUrl`), since the editor does no I/O. Asking clears it.
    #[cfg(feature = "learn")]
    pub fn take_open_packs_folder(&mut self) -> bool {
        self.learn.take_open_packs_folder()
    }

    /// After a frame (lane SKL): the Learn view's intents, applied to the session's `LearnEdit`.
    #[cfg(feature = "learn")]
    pub fn apply_learn(&mut self, session: &mut dyn enth_session::learn::LearnEdit) {
        self.learn.apply(session);
    }

    /// The Learn state (tests and the dev window).
    #[cfg(feature = "learn")]
    pub fn learn(&self) -> &super::learn::Learn {
        &self.learn
    }

    /// The progress file again (lane REV): after the shell writes a round's rings into it, so the Review queue
    /// follows.
    #[cfg(feature = "learn")]
    pub fn set_progress(&mut self, progress: enth_learn::Progress) {
        self.learn.set_progress(progress);
    }

    /// The day it is, as the shell counts it (days since 1970-01-01, UTC; lane REV): the Review queue's day.
    #[cfg(feature = "learn")]
    pub fn set_review_day(&mut self, day: enth_learn::review::Day) {
        self.learn.set_review_day(day);
    }

    /// Before a frame (lane SK3, F2s): the session's create job (`CreateEdit::create()`), as `set_round` hands over a
    /// round. A shell that calls it says create is available: the header shows **Create** and a dropped file is
    /// taken.
    #[cfg(feature = "create")]
    pub fn set_create(&mut self, view: Option<enth_session::create::CreateView>) {
        self.create.set_create(view);
    }

    /// After a frame (lane SK3): the Create view's intents, applied to the session's `CreateEdit`.
    #[cfg(feature = "create")]
    pub fn apply_create(&mut self, session: &mut dyn enth_session::create::CreateEdit) {
        self.create.apply(session);
    }

    /// The Create state (tests and the dev window).
    #[cfg(feature = "create")]
    pub fn create(&self) -> &super::create::Create {
        &self.create
    }

    /// After a frame (lane PUI): the folder the Create view's browser asks the shell to list, if it asked. The shell
    /// lists it (the editor does no I/O) and hands it back with [`Editor::set_create_folder`].
    #[cfg(feature = "create")]
    pub fn take_create_browse(&mut self) -> Option<super::create::BrowseAt> {
        self.create.take_browse()
    }

    /// The shell's listing of the folder the Create view's browser asked for (lane PUI).
    #[cfg(feature = "create")]
    pub fn set_create_folder(&mut self, folder: super::create::Folder) {
        self.create.set_folder(folder);
    }

    /// Before a frame (lane SKD, F2d): the session's duel (`DuelEdit::duel()`) and the shell's codes, as `set_create`
    /// hands over a create job. A shell that calls it says duels are available: **Duel** shows in the overview's
    /// corner, and a duel that opens shows the card.
    #[cfg(feature = "duel")]
    pub fn set_duel(
        &mut self,
        view: Option<enth_session::duel::DuelView>,
        shell: super::duel::ShellDuel,
    ) {
        self.duel.set_duel(view, shell);
    }

    /// After a frame (lane SKD): the duel card's intents, applied to the session's `DuelEdit`.
    #[cfg(feature = "duel")]
    pub fn apply_duel(&mut self, session: &mut dyn enth_session::duel::DuelEdit) {
        self.duel.apply(session);
    }

    /// After a frame (lane SKD): whether the card's **Share result** was clicked. The shell makes the codes (the salt,
    /// the worker) and hands them back with the next [`Editor::set_duel`].
    #[cfg(feature = "duel")]
    pub fn take_duel_share(&mut self) -> bool {
        self.duel.take_share()
    }

    /// After a frame (lane DUI): everything the duel card asks of the shell, taken once: **Share result**, a history
    /// entry to reopen, the codes a Read imported (the shell keeps them in the duel history), the friend's name typed.
    #[cfg(feature = "duel")]
    pub fn take_duel_asks(&mut self) -> super::duel::ShellAsks {
        self.duel.take_asks()
    }

    /// The duel card's state (tests and the dev window).
    #[cfg(feature = "duel")]
    pub fn duel(&self) -> &super::duel::Duel {
        &self.duel
    }

    /// Before a frame (lane SKE, F2e): the session's ear run (`EarEdit::ear()`) and what the shell offers, as
    /// `set_create` hands over a create job. A shell that calls it says the ear games are available: the header shows
    /// **Ear**.
    #[cfg(feature = "ear")]
    pub fn set_ear(
        &mut self,
        view: Option<enth_session::ear::EarView>,
        shell: super::ear::ShellEar,
    ) {
        self.ear.set_ear(view, shell);
    }

    /// After a frame (lane SKE): the Ear panel's intents, applied to the session's `EarEdit`. `now_ms` is the shell's
    /// clock (an answer's time) and `seed` a fresh seed for a run that starts.
    #[cfg(feature = "ear")]
    pub fn apply_ear(
        &mut self,
        session: &mut dyn enth_session::ear::EarEdit,
        now_ms: u64,
        seed: u64,
    ) {
        self.ear.apply(session, now_ms, seed);
    }

    /// After [`Editor::apply_ear`] (lane EUI): what the Ear view leaves for the shell, oldest first: finished drills
    /// for the per-user progress file (`Progress::observe_drill`), the workout's end (`Progress::finish_workout`), a
    /// Match-it round to start.
    #[cfg(feature = "ear")]
    pub fn take_ear_records(&mut self) -> Vec<super::ear::EarRecord> {
        self.ear.take_records()
    }

    /// The Ear panel's state (tests and the dev window).
    #[cfg(feature = "ear")]
    pub fn ear(&self) -> &super::ear::Ear {
        &self.ear
    }

    /// The Ear panel's column (lane SKE, F2e): while it is open, its left edge, `size.ear.pane` from the window's right
    /// edge as the layouts' margin insets their regions (the Create panel's rule).
    #[cfg(feature = "ear")]
    fn ear_column(&self, t: &Theme, rect: Rect) -> Option<f32> {
        self.ear.panel_open().then(|| {
            let right = (rect.right() - t.space.gap).max(rect.left());
            (right - t.size.ear.pane).max(rect.left())
        })
    }

    /// The duel card's column (lane SKD, F2d): while it is open, its left edge, `size.duel.pane` from the window's
    /// right edge as the layouts' margin insets their regions (the Create panel's rule).
    #[cfg(feature = "duel")]
    fn duel_column(&self, t: &Theme, rect: Rect) -> Option<f32> {
        self.duel.card_open().then(|| {
            let right = (rect.right() - t.space.gap).max(rect.left());
            (right - t.size.duel.pane).max(rect.left())
        })
    }

    /// The Create panel (lane SK3, F2s), before the layout: takes a file dropped on the window when create is
    /// available, and, while the panel is open, says where its column starts: `size.create.pane` wide, `space.gap` in
    /// from the window's right edge as the layouts' margin insets their regions. Returns that left edge and whether
    /// files are being dragged over the window.
    #[cfg(feature = "create")]
    fn create_column(&mut self, ctx: &Context, t: &Theme, rect: Rect) -> (Option<f32>, bool) {
        let (dropped, hovering) = ctx.input(|i| {
            (
                i.raw.dropped_files.first().map(|f| f.path().to_path_buf()),
                !i.raw.hovered_files.is_empty(),
            )
        });
        // With sound drops on (lane UIC), a card under the pointer takes the file first: the frame's end hands Create
        // what no card took ([`Editor::frame`]).
        if self.create.available()
            && !self.sounds.available()
            && let Some(path) = dropped
        {
            self.create.push(super::create::CreateIntent::Choose(path));
        }
        let split = self.create.panel_open().then(|| {
            let right = (rect.right() - t.space.gap).max(rect.left());
            (right - t.size.create.pane).max(rect.left())
        });
        (split, hovering)
    }

    /// The cards of one part of `patch`, with "More" state, live values, modulation ranges, the drop check of a
    /// dragged source and the overlay applied.
    fn cards(
        &self,
        patch: &Patch,
        part: Part,
        drag: Option<&ModSource>,
        density: Density,
    ) -> Vec<CardView> {
        let mut cards = match part {
            Part::Generators => view::section(patch, Section::Generators),
            Part::VoiceFx => view::section(patch, Section::VoiceFx),
            Part::Modulators => view::section(patch, Section::Modulators),
            Part::Fx => view::section(patch, Section::Fx),
            Part::Voice => vec![CardView::voice(patch)],
            Part::Master => vec![CardView::master(patch)],
        };
        for card in &mut cards {
            card.more_open = self.more.contains(&card.key);
            // The card's sound files (lane UIC): what is being read for it, its error line.
            if let CardKey::Module(id) = &card.key {
                card.file = self.sounds.file_state(id);
            }
            // A dense layout shows the intermediate tier of every card and the audio inputs (lane EDS).
            if density == Density::Dense {
                card.visible = card.visible.max(VISIBLE_TIER);
                card.audio_shown = true;
                card.dense = true;
            }
            for p in &mut card.params {
                if !p.routes.is_empty() {
                    p.range = modulation_range(patch, &p.addr)
                        .filter(enth_patch::ModulationRange::is_modulated)
                        .map(|r| (r.lo, r.hi));
                    p.live = self.live.value(&p.addr).map(|v| p.spec.to_norm(v));
                }
                if let Some(src) = drag {
                    p.drop = Some(modulate::check(patch, src, &p.addr, p.spec));
                }
            }
        }
        // A generator is an audio source when another generator has an audio input (lane EDS): its ⊕ handle.
        let takes_audio = |id: &enth_patch::ModuleId| {
            patch
                .generators
                .iter()
                .any(|g| g.id != *id && g.kind.params().iter().any(|p| p.flags.audio))
        };
        for card in &mut cards {
            if let (CardKey::Module(id), Part::Generators) = (&card.key, part) {
                card.audio_source = takes_audio(id);
            }
        }
        // A drag's held edits (lane UIB) show on their controls before the session has them.
        for (addr, value) in &self.held {
            if let Some(p) = cards
                .iter_mut()
                .flat_map(|c| c.params.iter_mut())
                .find(|p| p.addr == *addr)
            {
                p.value = *value;
            }
        }
        self.with_overlay(|o| overlay::apply(o, &mut cards));
        cards
    }

    /// Runs `f` with the overlay laid over the cards: a live Recreate round's rings and dimming (lane RUI), a lesson
    /// step's highlights, locks and hidden modules (lane LUI), the round's over the step's in a lesson's Recreate
    /// step, else the one set with [`Editor::set_overlay`].
    fn with_overlay<R>(&self, f: impl FnOnce(&dyn Overlay) -> R) -> R {
        #[cfg(all(feature = "recreate", feature = "learn"))]
        if let (Some(round), Some(lesson)) = (self.recreate.overlay(), self.learn.overlay()) {
            return f(&overlay::Layered {
                top: round,
                base: lesson,
            });
        }
        #[cfg(feature = "recreate")]
        if let Some(round) = self.recreate.overlay() {
            return f(round);
        }
        #[cfg(feature = "learn")]
        if let Some(lesson) = self.learn.overlay() {
            return f(lesson);
        }
        f(self.overlay.as_ref())
    }

    /// The modulation sources, with their live levels in the tiles' 0..1. A module the overlay hides (a lesson step
    /// that does not use it, lane LUI) has no tile either.
    fn sources(&self, patch: &Patch) -> Vec<SourceView> {
        let mut sources = SourceView::all(patch);
        self.with_overlay(|o| {
            sources.retain(
                |s| !matches!(&s.src, ModSource::Module(id) if o.module(id) == overlay::Emphasis::Hidden),
            );
        });
        for s in &mut sources {
            let output = match &s.src {
                ModSource::Module(id) => self.live.modulator(id),
                ModSource::ModWheel => self.live.wheel(),
                _ => None,
            };
            s.level = output.zip(source_span(patch, &s.src)).map(|(v, (lo, hi))| {
                if hi > lo {
                    ((v - lo) / (hi - lo)).clamp(0.0, 1.0)
                } else {
                    0.0
                }
            });
        }
        sources
    }

    /// One frame: draw every region of the layout into `ui`'s rectangle from `session`, then apply the intents.
    /// `pointer_down`: whether any pointer button is held (a drag released anywhere ends its gesture).
    pub fn frame(
        &mut self,
        ui: &mut Ui,
        theme: &Theme,
        session: &mut dyn SessionEdit,
        pointer_down: bool,
    ) {
        if *theme != self.resolved_for {
            if let Ok(layout) = Layout::new(self.layout.spec().clone(), theme) {
                self.layout = layout;
            }
            #[cfg(feature = "learn")]
            {
                self.learn_layout = learn_layout(theme);
                self.learn_beside_layout = builtin_layout("learn_beside", theme);
            }
            #[cfg(any(feature = "create", feature = "duel", feature = "ear"))]
            {
                self.beside_layout = builtin_layout("beside", theme);
            }
            theme.clone_into(&mut self.resolved_for);
            self.dense_theme = theme.dense();
            self.dense_layout = dense_layout(theme);
        }
        let t = theme;
        self.live.refresh(&*session);
        // Lane UIA: in Recreate mode and during a lesson, no hidden module kind is offered and no starting patch is
        // listed or loaded, whatever the instance's "Experimental modules" switch says.
        let restricted = self.restricted(&*session);
        self.presets.set_restricted(restricted);
        let experimental = (!restricted).then(|| session.instance().ui.experimental);
        let ctx = ui.ctx().clone();
        self.follow_patch(&ctx, session);
        // Sound files (lane UIC): the jobs the shell's reader finished (they wait while a drag's gesture is open), then
        // this frame's files over the window, for the cards' drop areas.
        if let Some(said) = self.sounds.poll(session, self.gesture.is_some()) {
            self.said = Some(said);
        }
        self.sounds.begin_frame(&ctx);
        let now = ctx.input(|i| i.time);
        let dt = self.last_time.map_or(0.0, |last| (now - last) as f32);
        self.last_time = Some(now);
        // A source's ⊕ being dragged (drag-to-modulate): every control checks itself against it.
        let drag = DragAndDrop::payload::<SourceDrag>(&ctx);
        let drag = drag.as_deref().map(|d| &d.src);
        let mut fingerprint = Fingerprint::default();
        let rect = ui.max_rect();
        ui.painter()
            .rect_filled(rect, 0.0, t.color.surface.background);
        // The Create panel takes a column at the window's right edge while it is open (lane SK3's minimal panel, F2s),
        // under the layout's top row, and the layout, Learn's included, places the rest beside it ([`beside`]): with
        // both open, the lesson pane sits left of the Create panel. A file dropped anywhere on the window is chosen,
        // whatever the view (lane FK3's advice), once the shell says create is available.
        #[cfg(feature = "create")]
        let (create_split, hovering) = self.create_column(&ctx, t, rect);
        // The duel card takes the same column while it is open (lane SKD, F2d), and wins it over the Create panel.
        #[cfg(feature = "duel")]
        let duel_split = self.duel_column(t, rect);
        #[cfg(all(feature = "create", feature = "duel"))]
        let column = duel_split.or(create_split);
        #[cfg(all(feature = "create", not(feature = "duel")))]
        let column = create_split;
        #[cfg(all(feature = "duel", not(feature = "create")))]
        let column = duel_split;
        // The Ear panel takes the same column while it is open (lane SKE, F2e): under the duel card, and instead of the
        // Create panel (the Ear and Create columns are exclusive: opening one closes the other, in `apply`).
        #[cfg(feature = "ear")]
        let ear_split = {
            let split = self.ear_column(t, rect);
            #[cfg(feature = "duel")]
            let split = split.filter(|_| duel_split.is_none());
            split
        };
        #[cfg(all(feature = "ear", any(feature = "create", feature = "duel")))]
        let column = ear_split.or(column);
        #[cfg(all(feature = "ear", not(any(feature = "create", feature = "duel"))))]
        let column = ear_split;
        // Layout 1 gives way to the dense layout for a patch of S2a's kinds, where the shell turned that on (lane EDS).
        let base = if self.auto_dense
            && self.layout.name() == super::layout::DEFAULT
            && holds_s2a(session.patch())
        {
            &self.dense_layout
        } else {
            &self.layout
        };
        // Beside a column, layout 1 (or `dense` in its place) gives way to the layout `beside` (lane UIL): the column
        // takes more width than layout 1's regions can lose, so its strips were squeezed and its band was cut; `beside`
        // stacks dense cards in lanes, each card whole. A layout of the shell's own (`ENTH_LAYOUT`) is kept.
        #[cfg(any(feature = "create", feature = "duel", feature = "ear"))]
        let base = if column.is_some() && self.layout.name() == super::layout::DEFAULT {
            &self.beside_layout
        } else {
            base
        };
        let place = |layout: &Layout| {
            #[cfg(any(feature = "create", feature = "duel", feature = "ear"))]
            if let Some(split) = column {
                return beside(layout, rect, split);
            }
            layout.regions(rect)
        };
        // While the lesson pane shows, the built-in layout `learn` places it (lane LUI), unless the editor's own layout
        // places the `lesson` region; what no longer fits is in the overflow report.
        #[cfg(feature = "learn")]
        let (regions, layout) = {
            let own = place(base);
            if self.learn.panel_open() && !own.iter().any(|p| p.region == Region::Lesson) {
                // Beside a column as well, `learn`'s cards column is too narrow for its regions (its strips were 72 px
                // wide): `learn_beside` stacks dense cards there (lane UIL).
                #[cfg(any(feature = "create", feature = "duel", feature = "ear"))]
                let learn = if column.is_some() {
                    &self.learn_beside_layout
                } else {
                    &self.learn_layout
                };
                #[cfg(not(any(feature = "create", feature = "duel", feature = "ear")))]
                let learn = &self.learn_layout;
                (place(learn), learn)
            } else {
                (own, base)
            }
        };
        #[cfg(not(feature = "learn"))]
        let (regions, layout) = (place(base), base);
        #[cfg(feature = "duel")]
        let duel_pane =
            duel_split.map(|split| create_pane_rect(&regions, rect, split, t.space.gap));
        #[cfg(all(feature = "create", not(feature = "duel")))]
        let create_pane =
            create_split.map(|split| create_pane_rect(&regions, rect, split, t.space.gap));
        #[cfg(all(feature = "create", feature = "duel"))]
        let create_pane = create_split
            .filter(|_| duel_split.is_none())
            .map(|split| create_pane_rect(&regions, rect, split, t.space.gap));
        #[cfg(all(feature = "ear", feature = "create"))]
        let create_pane = create_pane.filter(|_| ear_split.is_none());
        #[cfg(feature = "ear")]
        let ear_pane = ear_split.map(|split| create_pane_rect(&regions, rect, split, t.space.gap));
        // A preset sheet (lane PBU) covers the body: the regions under it are not drawn at all.
        let body = browser::body(&regions);
        #[cfg(feature = "recreate")]
        let settings_page = self.recreate.covers_body();
        #[cfg(not(feature = "recreate"))]
        let settings_page = false;
        let sheet = body.filter(|_| self.presets.covers_body() || settings_page);
        let mut out = Intents::default();
        let mut overflow = Vec::new();
        let mut status = None;
        {
            let patch = session.patch();
            // The lesson pane first (lane LUI): the `enth:` link it finds under the pointer outlines its control on
            // the cards drawn after it, in the same frame.
            #[cfg(feature = "learn")]
            if let Some(p) = regions.iter().find(|p| p.region == Region::Lesson) {
                let shown = super::learn::pane::show(
                    &self.learn,
                    ui,
                    t,
                    p.rect,
                    patch,
                    &self.live,
                    &mut out,
                );
                overflow.push(("learn", shown.overflow));
                self.learn.set_pointing(shown.pointing);
            }
            for placed in &regions {
                if sheet.is_some_and(|b| browser::covered(placed, b)) {
                    continue;
                }
                let r = placed.rect;
                match placed.region {
                    Region::Header => {
                        let history = session.history();
                        let header = HeaderView {
                            presets: self.presets.header(&*session),
                            patch_name: patch.meta.name.clone(),
                            can_undo: history.can_undo(),
                            can_redo: history.can_redo(),
                            undo: history.next_undo().map(|e| describe::entry(patch, e)),
                            redo: history.next_redo().map(|e| describe::entry(patch, e)),
                            room: Room::all(patch).with_experimental(experimental),
                            #[cfg(feature = "recreate")]
                            recreate: self.recreate.view(),
                            // Lane S0l (R2): lessons are not available until lane LUI hands the editor a Learn state.
                            #[cfg(feature = "learn")]
                            learn: self.learn.header(),
                            // Lane SK3 (F2s): available once the shell hands the editor a create read model.
                            #[cfg(feature = "create")]
                            create: self.create.header(),
                            // Lane SKE (F2e): available once the shell hands the editor an ear read model.
                            #[cfg(feature = "ear")]
                            ear: self.ear.header(),
                            // Lane PLG: the MIDI menu, once the shell turns it on.
                            midi: self.midi_settings.then(|| MidiView::of(session.instance())),
                        };
                        let knobs: Vec<CardView> = layout
                            .parts_in(Region::Header)
                            .flat_map(|part| self.cards(patch, part, drag, Density::Normal))
                            .collect();
                        Header::new(t, &header).knobs(&knobs).show(ui, r, &mut out);
                        mark_cards(&ctx, &knobs, &mut fingerprint);
                    }
                    Region::Macros => {
                        let macro_theme = match layout.density() {
                            Density::Normal => t,
                            Density::Dense => &self.dense_theme,
                        };
                        Macros::new(macro_theme, &MacroView::all(patch)).show(ui, r, &mut out);
                    }
                    Region::Sources | Region::VoiceFx | Region::Modulators | Region::Effects => {
                        let cards: Vec<CardView> = layout
                            .parts_in(placed.region)
                            .flat_map(|part| self.cards(patch, part, drag, layout.density()))
                            .collect();
                        let room = Room::of_parts(patch, layout.parts_in(placed.region))
                            .with_experimental(experimental);
                        // A dense layout draws its cards with the dense sizes (lane EDS).
                        let card_theme = match layout.density() {
                            Density::Normal => t,
                            Density::Dense => &self.dense_theme,
                        };
                        let shown = CardRegion::new(
                            card_theme,
                            placed.region.name(),
                            &cards,
                            placed.arrange,
                        )
                        .room(&room)
                        .fit_rows(layout.density() == Density::Dense)
                        .show(ui, r, &mut out);
                        overflow.push((placed.region.name(), shown.overflow));
                        mark_cards(&ctx, &cards, &mut fingerprint);
                    }
                    // A Recreate round's results drawer takes the overview slot once it has something to show (lane RUI).
                    #[cfg(feature = "recreate")]
                    Region::Overview if self.recreate.drawer_open() => {
                        let shown =
                            super::recreate::results::show(&mut self.recreate, ui, t, r, &mut out);
                        overflow.push(("results", shown.overflow));
                    }
                    Region::Overview => {
                        let sources = self.sources(patch);
                        let matrix = self.with_overlay(|o| {
                            // The routes of a module the overlay hides (a lesson step, lane LUI) are not listed.
                            let hidden = |id: &enth_patch::ModuleId| o.module(id) == overlay::Emphasis::Hidden;
                            let gone = |r: &enth_patch::Route| {
                                matches!(&r.src, ModSource::Module(id) if hidden(id))
                                    || matches!(r.dst.target(), enth_patch::Target::Module(id) if hidden(id))
                            };
                            if patch.routes.iter().any(gone) {
                                let mut shown = patch.clone();
                                shown.routes.retain(|r| !gone(r));
                                MatrixView::of(&shown).scored(|route| o.route(route))
                            } else {
                                MatrixView::of(patch).scored(|route| o.route(route))
                            }
                        });
                        let shown = Overview::new(t, &sources, &matrix).show(ui, r, &mut out);
                        #[cfg(feature = "recreate")]
                        if self.recreate.has_results() {
                            super::recreate::results::reopen(ui, t, r, &mut out);
                        }
                        overflow.push(("overview.tiles", shown.tiles_overflow));
                        overflow.push(("overview.matrix", shown.matrix_overflow));
                        for s in &sources {
                            if let Some(level) = s.level {
                                fingerprint.visible(&ctx, ids::source(&s.src), &s.src, level);
                            }
                        }
                    }
                    Region::Output => {
                        let view = OutputView {
                            scope: self.live.scope(),
                            peaks: self.live.peaks(),
                            dt,
                        };
                        Output::new(t, view).show(
                            ui,
                            r,
                            &mut self.output,
                            &mut fingerprint,
                            &mut out,
                        );
                    }
                    // Drawn last: it shows what the other regions report as hovered.
                    Region::Status => status = Some(r),
                    // Drawn first, above (lane LUI).
                    #[cfg(feature = "learn")]
                    Region::Lesson => {}
                    #[cfg(feature = "recreate")]
                    Region::ChallengeBar | Region::Results => {
                        super::reserved::show(ui, t, r, placed.region);
                    }
                }
            }
            // The Create panel (lane SK3), in its column right of the layout.
            #[cfg(feature = "create")]
            if let Some(p) = create_pane {
                let over =
                    super::create::panel::show(&mut self.create, ui, t, p, hovering, &mut out);
                overflow.push(("create", over));
            }
            // The duel card (lane SKD), in the same column; **Duel** in the overview's corner while it is closed.
            #[cfg(feature = "duel")]
            if let Some(p) = duel_pane {
                let over = super::duel::card::show(&mut self.duel, ui, t, p, &mut out);
                overflow.push(("duel", over));
            }
            // The Ear panel (lane SKE), in the same column.
            #[cfg(feature = "ear")]
            if let Some(p) = ear_pane {
                let over = super::ear::panel::show(&mut self.ear, ui, t, p, &mut out);
                overflow.push(("ear", over));
            }
            #[cfg(feature = "duel")]
            if let Some(o) = regions
                .iter()
                .find(|p| p.region == Region::Overview)
                .filter(|p| !sheet.is_some_and(|b| browser::covered(p, b)))
            {
                super::duel::card::opener(&self.duel, ui, t, o.rect, &mut out);
            }
            if let Some(b) = sheet {
                #[cfg(feature = "recreate")]
                if settings_page {
                    super::recreate::settings::show(&mut self.recreate, ui, t, b, &mut out);
                }
                if !settings_page {
                    self.presets.show(ui, t, b, &*session, &mut out);
                }
            }
        }
        if let Some(r) = status {
            let error = session.status().last_error.map(|e| e.hint());
            // A live Recreate round's readout (lane SKR; kept by lane RUI's bar) takes the notice's place.
            #[cfg(feature = "recreate")]
            let round = self.recreate.readout();
            #[cfg(not(feature = "recreate"))]
            let round: Option<String> = None;
            let right = error
                .as_deref()
                .or(self.said.as_deref())
                .or(round.as_deref())
                .unwrap_or(&self.notice);
            Status::new(t, out.hovered.as_ref())
                .right(right)
                .show(ui, r);
        }
        if let Some(b) = body {
            self.presets.show_notice(ui, t, b, &mut out);
        }
        overflow.retain(|(_, o)| o.x > 0.5 || o.y > 0.5);
        // 1/60 s, not the 30 Hz the design system animates at: baseview 0.4.1 paces redraws at the X Present `msc + 2`
        // (every other vblank), so a 1/30 s request draws about 20 frames a second and a 1/60 s one about 30
        // (Phase 0; docs/editor.md, lane AM).
        let repaint = self
            .live
            .schedule(&ctx, fingerprint.finish(), t.motion.scope_interval());
        self.report = FrameReport {
            regions,
            overflow,
            repaint,
            density: layout.density(),
        };
        let intents = out.take();
        // A dropped file no card took (lane UIC): the Create view takes it where it is on, as it took every drop before.
        match self.sounds.end_frame(&ctx, &intents) {
            super::sounds::Ended::Nothing => {}
            #[cfg(feature = "create")]
            super::sounds::Ended::Elsewhere(path) if self.create.available() => {
                self.create.push(super::create::CreateIntent::Choose(path));
            }
            super::sounds::Ended::Elsewhere(_) => {}
            #[cfg(feature = "create")]
            super::sounds::Ended::Waiting if self.create.available() => {
                if let Some(path) = self.sounds.take_waiting() {
                    self.create.push(super::create::CreateIntent::Choose(path));
                }
            }
            super::sounds::Ended::Waiting => {}
            super::sounds::Ended::Lost => self.said = Some(super::sounds::LOST.to_owned()),
        }
        self.apply(session, intents, pointer_down);
        // A drop's "Reading …", a result or an error line shows in the next pass (lane UIC); while a job runs, a
        // slow tick as well, in case a shell's reader asks for no repaint of its own.
        if self.sounds.take_changed() {
            ctx.request_repaint();
        }
        if self.sounds.busy() {
            ctx.request_repaint_after(t.motion.sound_poll());
        }
        // A sheet that opened or closed at the frame's end shows in the next pass.
        if self.presets.take_changed() {
            ctx.request_repaint();
        }
        // So does a change to the Recreate view (the mode, the drawer, the settings page; lane RUI).
        #[cfg(feature = "recreate")]
        if self.recreate.take_changed() {
            ctx.request_repaint();
        }
        // So do the Learn view's intents (lanes SKL, LUI): the shell applies them after this frame (`apply_learn`), and
        // the next pass shows what they did. Only after a click: never a timer.
        #[cfg(feature = "learn")]
        if self.learn.has_queued() {
            ctx.request_repaint();
        }
        // And the Create view's (lane SK3), the same way: only after a click or a drop.
        #[cfg(feature = "create")]
        if self.create.has_queued() {
            ctx.request_repaint();
        }
        // And the duel card's (lane SKD), the same way: only after a click.
        #[cfg(feature = "duel")]
        if self.duel.has_queued() {
            ctx.request_repaint();
        }
        // And the Ear panel's (lane SKE), the same way: only after a click.
        #[cfg(feature = "ear")]
        if self.ear.has_queued() {
            ctx.request_repaint();
        }
    }

    /// Apply a frame's intents in order: `Begin` opens a gesture, edits inside it merge into one undo step and one
    /// host gesture per parameter, `End` closes it; clicks, toggles, typed values and menu items are one edit each.
    /// An edit the session refuses changes nothing (its error is the session's `last_error`, shown on the status
    /// line). A gesture still open when no pointer button is held is closed: the control that opened it vanished.
    /// Adding, removing, moving, duplicating and renaming a module (lane AM) are one edit each, through the session's
    /// structural path (a recompiled plan); an add or a removal says what it did on the status line.
    pub fn apply(
        &mut self,
        session: &mut dyn SessionEdit,
        intents: Vec<Intent>,
        pointer_down: bool,
    ) {
        for intent in intents {
            self.end_stale_drag(session);
            match &intent {
                Intent::Preset(p) => {
                    // A load ends an open drag first (lane FXC, F9): its held edits land in the patch they were made
                    // on, as its own undo step before the load's.
                    if matches!(
                        p,
                        browser::PresetIntent::Step(_)
                            | browser::PresetIntent::Load { .. }
                            | browser::PresetIntent::Audition(_)
                    ) && self.gesture.is_some()
                    {
                        self.end_drag(session);
                        self.stale_drag = true;
                    }
                    self.presets.apply(session, p);
                }
                #[cfg(feature = "recreate")]
                Intent::Game(g) => self.recreate.push(g.clone()),
                #[cfg(feature = "learn")]
                Intent::Learn(l) => self.learn.push(l.clone()),
                #[cfg(feature = "create")]
                Intent::Create(c) => {
                    self.create.push(c.clone());
                    // The Ear and Create columns are exclusive (lane SKE): the one that opens closes the other.
                    #[cfg(feature = "ear")]
                    if self.create.panel_open() {
                        self.ear.close_panel();
                    }
                }
                #[cfg(feature = "duel")]
                Intent::Duel(d) => self.duel.push(d.clone()),
                #[cfg(feature = "ear")]
                Intent::Ear(e) => {
                    self.ear.push(e.clone());
                    #[cfg(feature = "create")]
                    if self.ear.panel_open() && self.create.panel_open() {
                        self.create.push(super::create::CreateIntent::Toggle);
                    }
                }
                Intent::Begin(_) => {
                    self.release_held(session);
                    self.gesture = Some(session.begin_gesture());
                    self.drag_generation = session.patch_generation();
                    self.stale_drag = false;
                }
                Intent::End(_) => {
                    self.release_held(session);
                    session.end_gesture();
                    self.gesture = None;
                    self.stale_drag = false;
                }
                // The values of a drag whose patch was replaced (lane FXC, F9): dropped until the release.
                Intent::Set { .. } | Intent::SetMacro { .. } | Intent::SetDepth { .. }
                    if self.stale_drag => {}
                // A structural edit of a slow kind inside a drag waits for the drag's release (lane UIB).
                Intent::Set { addr, value }
                    if self.gesture.is_some()
                        && crate::editor::cards::bodies::held(session.patch(), addr) =>
                {
                    match self.held.iter_mut().find(|(a, _)| a == addr) {
                        Some(held) => held.1 = *value,
                        None => self.held.push((addr.clone(), *value)),
                    }
                }
                Intent::ShowMore { card, open } => {
                    if *open {
                        self.more.insert(card.clone());
                    } else {
                        self.more.remove(card);
                    }
                }
                Intent::Sound(s) => self.sound(session, s),
                Intent::BendRange(range) => session.set_bend_range(*range),
                Intent::Mpe(zones) => session.set_mpe(*zones),
                Intent::Experimental(on) => {
                    let ui = enth_session::UiState {
                        experimental: *on,
                        ..session.instance().ui.clone()
                    };
                    session.set_ui(ui);
                }
                Intent::Undo => {
                    self.release_held(session);
                    let _ = session.undo();
                }
                Intent::Redo => {
                    self.release_held(session);
                    let _ = session.redo();
                }
                Intent::Set { .. } | Intent::SetMacro { .. } | Intent::SetDepth { .. } => {
                    let ops = intent.ops(session.patch());
                    if !ops.is_empty() {
                        self.said = None;
                        let _ = session.edit(ops, self.gesture);
                    }
                }
                _ => {
                    let ops = intent.ops(session.patch());
                    if !ops.is_empty() {
                        let note = add_module::note(session.patch(), &intent);
                        self.said = session.edit(ops, None).ok().and(note);
                    }
                }
            }
        }
        self.end_stale_drag(session);
        if self.gesture.is_some() && !pointer_down {
            self.release_held(session);
            session.end_gesture();
            self.gesture = None;
        }
        if !pointer_down {
            self.stale_drag = false;
        }
        self.presets.settle(session, pointer_down);
    }

    /// Follows the session's patch generation at the top of a frame (lane FXC, review 2 F9). When the whole patch was
    /// replaced since the last frame (a host state load between two frames, a preset load, a round's or a lesson's
    /// seat), what the editor held for the old patch is dropped rather than written into the new one: the open drag
    /// and its held edits ([`Editor::end_stale_drag`]), the value or the name being typed, the source being dragged
    /// onto a control, and the sound files being read (the status line says to drop them again).
    fn follow_patch(&mut self, ctx: &Context, session: &mut dyn SessionEdit) {
        self.end_stale_drag(session);
        let generation = session.patch_generation();
        if generation == self.seen_generation {
            return;
        }
        self.seen_generation = generation;
        super::cards::close_entry(ctx);
        add_module::close_rename(ctx);
        if DragAndDrop::has_payload_of_type::<SourceDrag>(ctx) {
            DragAndDrop::clear_payload(ctx);
        }
        if self.sounds.forget_reading() {
            self.said = Some(DROP_AGAIN.to_owned());
        }
    }

    /// Ends the open drag if the patch it began in was replaced (lane FXC, F9): its held edits are dropped, its
    /// gesture closed with nothing written in it, and its control's further values are dropped until the release.
    fn end_stale_drag(&mut self, session: &mut dyn SessionEdit) {
        if self.gesture.is_none() || session.patch_generation() == self.drag_generation {
            return;
        }
        self.held.clear();
        session.end_gesture();
        self.gesture = None;
        self.stale_drag = true;
    }

    /// Recreate mode (a round, a duel, or the mode entered with no round yet) or a live lesson (lane UIA): the editor
    /// then offers no hidden module kind and no starting patch. Read from the instance (a round or a lesson the
    /// session holds) and from the editor's own Recreate and Learn state.
    fn restricted(&self, session: &dyn SessionEdit) -> bool {
        let instance = session.instance();
        let round = instance.game.as_ref().is_some_and(|g| g.round.is_some());
        let lesson = instance
            .learn
            .as_ref()
            .is_some_and(enth_session::learn::LearnState::is_live);
        #[cfg(feature = "recreate")]
        let round = round || self.recreate.in_mode();
        #[cfg(feature = "learn")]
        let lesson = lesson || self.learn.view().is_some();
        round || lesson
    }

    /// Close any drag's gesture: at every open of the window (`build()`) and when it closes.
    pub fn end_drag(&mut self, session: &mut dyn SessionEdit) {
        self.release_held(session);
        session.end_gesture();
        self.gesture = None;
    }

    /// A sound drop or a card's "Remove sound" (lane UIC, [`super::sounds`]). A drop is refused, with a line on the
    /// card, where the editor is [`restricted`](Self::restricted) (Recreate mode, a round, a duel, a live lesson) and on
    /// a module or a list an overlay locks or hides; else the shell's reader starts on it. "Remove sound" is one edit.
    fn sound(&mut self, session: &mut dyn SessionEdit, intent: &super::sounds::SoundIntent) {
        use super::sounds::{SoundIntent, refusal, remove_ops};
        match intent {
            SoundIntent::Drop {
                module,
                target,
                path,
            } => {
                let restricted = self.restricted(&*session);
                let refused =
                    self.with_overlay(|o| refusal(session.patch(), o, restricted, module, *target));
                match refused {
                    Some((line, hint)) => self.sounds.refuse(module, *target, line, hint),
                    None => self.sounds.start(module, *target, path.clone()),
                }
            }
            SoundIntent::Remove(module) => {
                let ops = remove_ops(session.patch(), module);
                if !ops.is_empty() {
                    let title = session.patch().find(module).map_or_else(
                        || module.to_string(),
                        |(_, m)| {
                            m.label
                                .clone()
                                .unwrap_or_else(|| view::title(m.kind, module))
                        },
                    );
                    self.said = session
                        .edit(ops, None)
                        .ok()
                        .map(|_| format!("Removed the sound of {title}"));
                }
            }
            SoundIntent::Dismiss(module) => self.sounds.dismiss(module),
        }
    }

    /// Hands the session the edits the open drag held back (lane UIB): one edit, in the drag's gesture, so one plan
    /// and one undo step. An address that is gone (its module removed meanwhile) is left out.
    fn release_held(&mut self, session: &mut dyn SessionEdit) {
        if self.held.is_empty() {
            return;
        }
        if session.patch_generation() != self.drag_generation {
            self.held.clear(); // made on a patch that is gone (lane FXC, F9)
            return;
        }
        let ops: Vec<_> = std::mem::take(&mut self.held)
            .into_iter()
            .flat_map(|(addr, value)| Intent::Set { addr, value }.ops(session.patch()))
            .collect();
        if !ops.is_empty() {
            self.said = None;
            let _ = session.edit(ops, self.gesture);
        }
    }
}

/// Counts the live rings of `cards` that drew where they can be seen into this frame's fingerprint.
fn mark_cards(ctx: &Context, cards: &[CardView], fingerprint: &mut Fingerprint) {
    for card in cards {
        for p in card.drawn() {
            if let Some(live) = p.live {
                fingerprint.visible(ctx, ids::param(&p.addr), &p.addr, live);
            }
        }
    }
}

/// `layout`'s regions in `rect` beside the Create panel's column, which starts at `split` (lane SK3). As the layout
/// `learn` keeps the header row whole for a lesson's round (lane LUI), the column sits under the layout's top row: the
/// regions of the row the header starts (the header and the output region in both built-ins) keep the window's width,
/// and the rest are placed left of `split`. A layout whose header is not in its top row, or whose regions would
/// overlap that way (a custom one), is placed left of `split` whole, beside a column the window's height.
#[cfg(any(feature = "create", feature = "duel", feature = "ear"))]
fn beside(layout: &Layout, rect: Rect, split: f32) -> Vec<Placed> {
    let narrow = layout.regions(Rect::from_min_max(
        rect.min,
        egui::pos2(split, rect.bottom()),
    ));
    let full = layout.regions(rect);
    let top_row = full
        .iter()
        .find(|p| p.region == Region::Header)
        .map(|h| h.rect)
        .filter(|h| full.iter().all(|p| p.rect.top() >= h.top() - 0.5))
        .map(|h| h.bottom());
    let Some(bottom) = top_row else {
        return narrow;
    };
    let mixed: Vec<Placed> = full
        .iter()
        .filter_map(|p| {
            if p.rect.bottom() <= bottom + 0.5 {
                Some(*p)
            } else {
                narrow.iter().find(|n| n.region == p.region).copied()
            }
        })
        .collect();
    let apart = |a: &Placed, b: &Placed| !a.rect.shrink(0.5).intersects(b.rect.shrink(0.5));
    let clear = mixed.len() == full.len()
        && mixed
            .iter()
            .enumerate()
            .all(|(i, a)| mixed[i + 1..].iter().all(|b| apart(a, b)))
        && mixed
            .iter()
            .all(|p| p.rect.bottom() <= bottom + 0.5 || p.rect.right() <= split + 0.5);
    if clear { mixed } else { narrow }
}

/// The Create panel's rectangle beside `regions` ([`beside`]): from `split` to `gap` in from `rect`'s right edge, and
/// from under the regions that reach past `split` (the layout's top row) to `gap` above the bottom edge, as the
/// layouts' margin insets their regions.
#[cfg(any(feature = "create", feature = "duel", feature = "ear"))]
fn create_pane_rect(regions: &[Placed], rect: Rect, split: f32, gap: f32) -> Rect {
    let top = regions
        .iter()
        .filter(|p| p.rect.right() > split + 0.5)
        .map(|p| p.rect.bottom())
        .fold(rect.top(), f32::max)
        + gap;
    let right = (rect.right() - gap).max(split);
    let bottom = (rect.bottom() - gap).max(top);
    Rect::from_min_max(egui::pos2(split, top), egui::pos2(right, bottom))
}

/// The built-in layout `dense` for `theme` (lane EDS), or layout 1 if it does not resolve (it always does: the unit test
/// in `layout.rs` checks every built-in).
fn dense_layout(theme: &Theme) -> Layout {
    builtin_layout("dense", theme)
}

/// The built-in layout `name` for `theme`, or layout 1 if it does not resolve (it always does: the unit test in
/// `layout.rs` checks every built-in).
fn builtin_layout(name: &str, theme: &Theme) -> Layout {
    LayoutSpec::builtin(name)
        .and_then(|spec| Layout::new(spec, theme).ok())
        .or_else(|| Layout::new(LayoutSpec::lanes(), theme).ok())
        .unwrap_or_else(|| unreachable!("the built-in layouts check"))
}

/// Whether `patch` holds a module of one of S2a's kinds: a patch that can show more cards than layout 1 fits (the
/// growl reference alone overflows three regions), so [`Editor::set_auto_dense`] draws it densely. A list rather than
/// `ModuleSpec::hidden`: INT-S2a clears that flag per kind, and the cards stay as many.
pub fn holds_s2a(patch: &enth_patch::Patch) -> bool {
    use enth_patch::ModuleKind as K;
    patch.modules().any(|(_, m)| {
        matches!(
            m.kind,
            K::Dist
                | K::Wt
                | K::Ott
                | K::Comb
                | K::Formant
                | K::Mseg
                | K::Chorus
                | K::Phaser
                | K::Eq
                | K::Delay
                | K::Ladder
        )
    })
}

/// The built-in layout `learn` for `theme` (lane LUI), or layout 1 if it does not resolve (it always does: the
/// unit test in `layout.rs` checks every built-in).
#[cfg(feature = "learn")]
fn learn_layout(theme: &Theme) -> Layout {
    LayoutSpec::builtin("learn")
        .and_then(|spec| Layout::new(spec, theme).ok())
        .or_else(|| Layout::new(LayoutSpec::lanes(), theme).ok())
        .unwrap_or_else(|| unreachable!("the built-in layouts check"))
}
