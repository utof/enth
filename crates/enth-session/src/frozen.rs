//! **Owner: lane FXC** (review 2, F8). The frozen modes keep the hidden module kinds out.
//!
//! A Recreate round (a duel is played as one) and a lesson run on frozen pieces: the generator's catalogue, the answer
//! codes, the scorers and a lesson's checks know only the listed kinds ([`ModuleKind::listed`]). The hidden kinds
//! ([`ModuleSpec::hidden`](enth_patch::catalogue::ModuleSpec::hidden), the editor's "experimental modules") must never
//! reach one. The editor keeps them out of its menus and its browser while it is restricted (lane UIA,
//! docs/editor.md); this module is the guard nothing can bypass: **while a round or a lesson is live, the session
//! seats no patch that holds a hidden kind and adds no module of one**, whichever way it comes.
//!
//! | Path | While a round or a lesson is live |
//! | --- | --- |
//! | [`Session::load_preset`]: every editor preset load (a click, ◀ ▶, a favourite, the search, ▶ held), Create's "Use this", a duel's "Use their answer" | refused with [`SessionError::Experimental`]; nothing changes |
//! | [`Session::edit`] with an `AddModule` of a hidden kind (the menus never offer one there; another caller might) | refused the same way |
//! | [`Session::load_patch`]: a host state load (REAPER's Undo, the apply action, a project reload) | refused: the patch the session holds plays on (the round's or the step's) and the round or the lesson sees no load; **every save writes the patch that plays** (review 8, F1: before, the host's text, so a reopen resumed the round without its patch) until the first change (an edit, an undo or redo, a preset load, the round's or the lesson's end), with the saved `enth` field's `patch_unloaded` flag saying why (`experimental_refused`, lane FXA's flag) and which text it refused (`refused`: FNV-1a 64 of the host's text, [`PatchUnloaded::refused`](crate::PatchUnloaded)); the report holds [`StateError::Experimental`] and `last_error` the session's error. Unlike a patch this build cannot read, what plays is no stand-in, so edits are not refused (`Session::plays_stand_in`) |
//!
//! "Live" is the instance's: a round record in any phase (from preparing to broken: the editor restricts them all) or
//! a live lesson ([`Session::frozen`]). A host state load sets the `enth` field before the `patch` field
//! (docs/plugin.md), so a host state without the round (REAPER's Undo back past the round's start) ends it first and
//! its patch loads as usual.
//!
//! **The other way round**, a frozen mode entered while the patch holds a hidden kind, needs no guard: a round deals
//! its own start patch (generated from the listed kinds) and keeps the player's patch in its stash as text until the
//! end (Restore brings it back byte for byte, Keep keeps the round's), and a lesson does the same with its step
//! patches and its own stash. While a first round prepares, the player's patch still plays; a host load refused then
//! is not stashed: the stash is the player's patch, the text a save writes ([`Session::own_patch_text`]).
//!
//! Every refusal says the same thing ([`message`], [`hint`]), so the editor shows one message whatever the path.

use enth_patch::{ModuleKind, Op, Patch};

use crate::model::{Session, SessionError};
use crate::state::{LoadReport, StateError, decode_patch};

/// The hidden kinds `patch` holds, in catalogue order, each once.
pub fn hidden_kinds(patch: &Patch) -> Vec<ModuleKind> {
    sorted(
        patch
            .modules()
            .map(|(_, m)| m.kind)
            .filter(|k| k.is_hidden())
            .collect(),
    )
}

/// The hidden kinds `ops` add (`AddModule`), in catalogue order, each once.
pub fn added_hidden_kinds(ops: &[Op]) -> Vec<ModuleKind> {
    sorted(
        ops.iter()
            .filter_map(|op| match op {
                Op::AddModule { module, .. } if module.kind.is_hidden() => Some(module.kind),
                _ => None,
            })
            .collect(),
    )
}

fn sorted(mut kinds: Vec<ModuleKind>) -> Vec<ModuleKind> {
    kinds.sort_unstable();
    kinds.dedup();
    kinds
}

/// The kinds' keys, as the patch file and `enth modules` name them: `pad, glottis`.
fn keys(kinds: &[ModuleKind]) -> String {
    kinds.iter().map(|k| k.key()).collect::<Vec<_>>().join(", ")
}

/// What a refusal is, in one sentence ([`SessionError::Experimental`]'s and [`StateError::Experimental`]'s `Display`).
pub fn message(kinds: &[ModuleKind]) -> String {
    format!(
        "experimental modules ({}) are refused while a Recreate round or a lesson is live",
        keys(kinds)
    )
}

/// What to do about it: the line the editor's status line and browser show.
pub fn hint(kinds: &[ModuleKind]) -> String {
    format!(
        "experimental modules ({}) stay out of Recreate rounds, duels and lessons: end the round or the lesson first",
        keys(kinds)
    )
}

impl Session {
    /// Whether a frozen mode is live: a Recreate round in any phase (a duel is played as one) or a lesson. See the
    /// [module docs](self).
    pub fn frozen(&self) -> bool {
        self.game_record().is_some() || self.learn_live()
    }

    /// Refuse `kinds` (if any) while frozen: the error, also kept as `last_error` for the status line.
    fn frozen_refuse(&mut self, kinds: Vec<ModuleKind>) -> Result<(), SessionError> {
        if kinds.is_empty() || !self.frozen() {
            return Ok(());
        }
        let err = SessionError::Experimental { kinds };
        self.last_error = Some(err.clone());
        Err(err)
    }

    /// [`Session::load_preset`]'s guard: a preset holding a hidden kind is refused while frozen.
    pub(crate) fn frozen_refuse_patch(&mut self, patch: &Patch) -> Result<(), SessionError> {
        if !self.frozen() {
            return Ok(());
        }
        self.frozen_refuse(hidden_kinds(patch))
    }

    /// [`Session::edit`]'s guard: a transaction that adds a module of a hidden kind is refused whole while frozen.
    pub(crate) fn frozen_refuse_ops(&mut self, ops: &[Op]) -> Result<(), SessionError> {
        self.frozen_refuse(added_hidden_kinds(ops))
    }

    /// [`Session::load_patch`]'s guard: `Some(report)` when the host's `text` is refused (frozen, and it decodes to a
    /// patch holding a hidden kind). The session keeps the patch it holds and the history, and nothing is delivered.
    /// It keeps `text` until the first change, for the saved flag's `refused` and the editor's line: saves write the
    /// patch that plays (review 8, F1). `None` lets the load go on (a text that does not decode takes the load's own
    /// error path).
    ///
    /// The refusal is also the reason kept for the saved `enth` field's `patch_unloaded` flag (lane FXA, review F2:
    /// what "enth: apply patch" reads back) and for the editor's "Not loaded" line, so both say this refusal and
    /// not the fallback for a reason not kept, nor an earlier load's.
    pub(crate) fn frozen_refuse_load(&mut self, text: &str) -> Option<LoadReport> {
        if !self.frozen() {
            return None;
        }
        let loaded = decode_patch(text).ok()?;
        let kinds = hidden_kinds(&loaded.patch);
        self.frozen_refuse(kinds.clone()).err()?;
        let why = StateError::Experimental { kinds };
        self.unloaded_patch = Some(text.to_owned());
        self.unloaded_why = Some(why.clone());
        Some(LoadReport {
            patch_schema: Some(loaded.from_schema),
            notes: loaded.notes,
            errors: vec![why],
            ..LoadReport::default()
        })
    }

    /// Whether the patch that plays stands in for a stored one that did not load (lane FXA, review F2): the init
    /// patch, while [`Session::save_patch`] writes the stored text back. Edits and preset saves are refused then
    /// ([`SessionError::PatchUnloaded`]), as they would only change the stand-in and drop the stored text.
    ///
    /// A host load refused here ([`Session::frozen_refuse_load`]) keeps the host's text too, but what plays is no
    /// stand-in: it is the round's or the step's own patch, which the player goes on editing and which every save
    /// writes (review 8, F1). So it is not one, and the first change drops the host's text and its flag
    /// ([`Session::drop_refused_load`]): the rule this build had for every unread text before lane FXA.
    pub(crate) fn plays_stand_in(&self) -> bool {
        self.unloaded_patch.is_some() && !self.holds_refused_load()
    }

    /// Whether the text kept is a host load refused here, not a patch that did not load.
    pub(crate) fn holds_refused_load(&self) -> bool {
        self.unloaded_patch.is_some()
            && matches!(self.unloaded_why, Some(StateError::Experimental { .. }))
    }

    /// The player's patch as a save writes it ([`Session::save_patch`] without the host fold): the stored text while
    /// the init patch stands in for it ([`Session::plays_stand_in`]), else the patch that plays, a host load refused
    /// here included (review 8, F1). What a round's or a lesson's stash keeps.
    pub(crate) fn own_patch_text(&self) -> String {
        match &self.unloaded_patch {
            Some(text) if self.plays_stand_in() => text.clone(),
            _ => self.patch.to_json(),
        }
    }

    /// After a change (an edit) of the patch that plays: a host load refused here is dropped, so the next save writes
    /// the patch that plays and no `patch_unloaded` flag.
    pub(crate) fn drop_refused_load(&mut self) {
        if self.holds_refused_load() {
            self.unloaded_patch = None;
            self.unloaded_why = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use enth_patch::model::ModuleInstance;
    use enth_patch::{ModuleId, Position};

    use super::*;

    fn add(kind: ModuleKind, id: &str) -> Op {
        Op::AddModule {
            at: Position {
                section: kind.section(),
                index: 0,
            },
            module: ModuleInstance::new(ModuleId::new(id).unwrap(), kind),
        }
    }

    #[test]
    fn the_hidden_kinds_are_listed_once_in_catalogue_order() {
        let mut p = Patch::init();
        assert_eq!(hidden_kinds(&p), []);
        let ops = [
            add(ModuleKind::Pad, "pad1"),
            add(ModuleKind::Glottis, "glottis1"),
            add(ModuleKind::Pad, "pad2"),
            add(ModuleKind::Svf, "filter1"),
        ];
        enth_patch::apply_all(&mut p, &ops).unwrap();
        let mut want = vec![ModuleKind::Glottis, ModuleKind::Pad];
        want.sort_unstable();
        assert_eq!(hidden_kinds(&p), want);
        assert_eq!(added_hidden_kinds(&ops), want);
        assert_eq!(added_hidden_kinds(&ops[3..]), []);
        assert!(hint(&want).contains("pad") && hint(&want).contains("glottis"));
    }
}
