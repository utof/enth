//! **Owner: lane EUI** (the Ear view, feature `ear`). Pre-declared by lane S0e (R4/R5); **lane SKE** wrote the minimal
//! seam for freeze point F2e, which lane EUI grows into the view's state.
//!
//! The editor's Ear state and the seam to the shell (docs/ear.md, "The session and the Ear view"): [`EarIntent`] (what
//! the view asks for), `Editor::set_ear` (the session's `EarEdit::ear()` read model and what the shell offers,
//! [`ShellEar`], handed over before each frame, as `set_round` hands over a round) and `Editor::apply_ear` (the
//! intents applied to the session's `EarEdit` after the frame, with the shell's clock and a fresh seed). It mirrors
//! `create/state.rs` and `duel/state.rs`.
//!
//! **What lane SKE's skeleton keeps between frames**, besides the read model: whether the panel is open, the level the
//! next run starts at (clamped to the game's ladder when it starts), the queued intents and the last refusal. A run is
//! one game at one level for the number of items the shell lists. **Lane EUI replaces this with the drill player's
//! loop** (`enth-learn`'s `Drill` and the workout composer: a staircase picks each item's level, bursts move Review's
//! boxes): the seam's three calls stay, and the intents and [`ShellEar`] grow.
//!
//! **The editor plays no audio and holds no key.** A question's key reaches the read model only once it is answered
//! (the session hides it), and a clip plays in the shell (`EarEdit::ear_play` asks; the plugin plays it through the
//! Target slot).

use enth_session::ear::{EarAnswer, EarEdit, EarPlan, EarSpec, EarView, MAX_SEED};

use super::HeaderEar;

/// What the Ear panel asks for. The editor queues them while drawing and applies them after the frame
/// ([`Ear::apply`]); the view's own (open or close the panel, the level) take effect at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EarIntent {
    /// Show or hide the Ear panel (the header's **Ear**, the panel's ×). A run stays as it is.
    Toggle,
    /// The level the next run starts at (1 = the easiest).
    Level(u8),
    /// Start a run of this game (its id in [`ShellEar::games`]) at the chosen level.
    Start(u8),
    /// Answer the open question with this option.
    Answer(u8),
    /// Move past the judged question.
    Next,
    /// Play this clip of the open question from the top.
    Play(usize),
    /// Stop playing.
    Stop,
    /// Close the run.
    Close,
}

/// A game the shell can run ([`ShellEar::games`]): the shell reads these from `enth-music` and `enth-challenge`, so
/// the editor names no game of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EarGame {
    /// The game's id (`EarSpec::game`).
    pub id: u8,
    /// Its generator version (`EarSpec::generator`; one per family).
    pub generator: u8,
    /// Its title ("Spot the change").
    pub title: String,
    /// How many levels its ladder has in this build.
    pub levels: u8,
    /// How many questions a run asks.
    pub items: u8,
}

/// What the shell hands the Ear view beside the session's read model ([`Ear::set_ear`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShellEar {
    /// The games it can run, in the order shown.
    pub games: Vec<EarGame>,
    /// What the shell last refused (a clip that cannot play while a round holds the Target slot).
    pub said: Option<String>,
}

/// The editor's Ear state (see the [module docs](self)).
#[derive(Debug)]
pub struct Ear {
    /// The shell hands the editor an ear read model (so the header shows **Ear**).
    available: bool,
    open: bool,
    view: Option<EarView>,
    shell: ShellEar,
    /// The level the next run starts at.
    level: u8,
    queued: Vec<EarIntent>,
    /// The last refusal of the session's, for the panel.
    said: Option<String>,
}

impl Default for Ear {
    fn default() -> Self {
        Ear {
            available: false,
            open: false,
            view: None,
            shell: ShellEar::default(),
            level: 1,
            queued: Vec::new(),
            said: None,
        }
    }
}

impl Ear {
    /// The session's ear run and what the shell offers, before each frame. A shell that calls it says the ear games
    /// are available; a run that appears opens the panel.
    pub fn set_ear(&mut self, view: Option<EarView>, shell: ShellEar) {
        self.available = true;
        if view.is_some() && self.view.is_none() {
            self.open = true;
        }
        self.view = view;
        self.shell = shell;
    }

    /// What the header's Ear hook shows.
    pub fn header(&self) -> HeaderEar {
        HeaderEar {
            available: self.available,
        }
    }

    /// Whether the shell says the ear games are available.
    pub fn available(&self) -> bool {
        self.available
    }

    /// Whether the panel is open.
    pub fn panel_open(&self) -> bool {
        self.available && self.open
    }

    /// Close the panel (the Create panel opened: the two columns are exclusive). A run stays as it is.
    pub fn close_panel(&mut self) {
        self.open = false;
    }

    /// The run's read model, if there is one.
    pub fn view(&self) -> Option<&EarView> {
        self.view.as_ref()
    }

    /// What the shell offers and said.
    pub fn shell(&self) -> &ShellEar {
        &self.shell
    }

    /// The level the next run starts at.
    pub fn level(&self) -> u8 {
        self.level
    }

    /// The most levels any listed game has (the level stepper's top; at least 1).
    pub fn top_level(&self) -> u8 {
        self.shell
            .games
            .iter()
            .map(|g| g.levels)
            .max()
            .unwrap_or(1)
            .max(1)
    }

    /// The last refusal.
    pub fn said(&self) -> Option<&str> {
        self.said.as_deref()
    }

    /// Whether intents wait for [`Ear::apply`] (the editor asks for one more frame then).
    pub fn has_queued(&self) -> bool {
        !self.queued.is_empty()
    }

    /// Take an intent: the panel's own take effect at once, the rest wait for [`Ear::apply`].
    pub fn push(&mut self, intent: EarIntent) {
        match intent {
            EarIntent::Toggle => self.open = !self.open,
            EarIntent::Level(level) => self.level = level.clamp(1, self.top_level()),
            other => self.queued.push(other),
        }
    }

    /// After the frame: the queued intents, applied to the session's ear. `now_ms` is the shell's clock (an answer's
    /// time), `seed` a fresh seed for a run that starts. A refusal is kept for the panel.
    pub fn apply(&mut self, session: &mut dyn EarEdit, now_ms: u64, seed: u64) {
        for intent in std::mem::take(&mut self.queued) {
            let done = match intent {
                EarIntent::Start(id) => self.start(session, id, seed),
                EarIntent::Answer(option) => match session.ear().and_then(|v| v.item) {
                    Some(item) => session
                        .ear_answer(item, EarAnswer::Choice(option), now_ms)
                        .map(|_| ()),
                    None => Ok(()),
                },
                EarIntent::Next => session.ear_next(now_ms),
                EarIntent::Play(example) => session.ear_play(example),
                EarIntent::Stop => {
                    session.ear_stop();
                    Ok(())
                }
                EarIntent::Close => {
                    session.ear_clear();
                    Ok(())
                }
                EarIntent::Toggle | EarIntent::Level(_) => Ok(()),
            };
            self.said = done.err().map(|e| format!("{e}: {}", e.hint()));
        }
    }

    fn start(
        &mut self,
        session: &mut dyn EarEdit,
        id: u8,
        seed: u64,
    ) -> Result<(), enth_session::ear::EarError> {
        let Some(game) = self.shell.games.iter().find(|g| g.id == id) else {
            return Ok(());
        };
        let spec = EarSpec {
            game: game.id,
            generator: game.generator,
            level: self.level.clamp(1, game.levels.max(1)),
            seed: seed & MAX_SEED,
            count: game.items,
        };
        session.ear_start(EarPlan::new(spec)).map(|_| ())
    }
}
