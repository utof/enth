//! Lane EUF's session side (`enth_session::ear`, "Match it"): a Dial it in challenge plays as a Recreate round of
//! origin `ear`. It is refused over a round of the player's own, a second one takes the first's place, its origin is
//! written as `ear` (so `gr1-report` leaves it out), and `ear_match_end` ends it and no other round.

mod common;

use enth_challenge::ear::{EarSpec, params};
use enth_challenge::{Challenge, SpecPreset};
use enth_patch::model::{ModuleInstance, Section};
use enth_patch::{ModuleKind, Op, Patch, Position, apply_all};
use enth_session::Session;
use enth_session::game::{EndChoice, GameEdit, GameError, JobKind, RoundOrigin, RoundSource};

use common::{custom_patch, id, init_patch};

fn dial(index: u8) -> Challenge {
    let spec = EarSpec {
        game: params::DIAL_IT_IN,
        generator: params::PARAMS_GENERATOR,
        level: 1,
        seed: 42,
        count: 1,
    };
    params::dial_it_in(&spec, index).unwrap()
}

#[test]
fn a_match_it_round_is_a_challenge_round_of_origin_ear() {
    let mut s = Session::new(init_patch());
    assert!(!s.ear_match_live());
    s.ear_match_start(dial(0)).unwrap();
    assert!(s.ear_match_live());
    let record = s.game_record().unwrap();
    assert_eq!(record.origin, RoundOrigin::Ear);
    let first = record.id;
    // The worker is asked to prepare this challenge, as for any challenge round.
    let asked = s.drain_game_requests().any(|r| {
        matches!(
            r,
            enth_session::game::GameRequest::Run(job)
                if matches!(&job.kind, JobKind::PrepareChallenge { challenge } if **challenge == dial(0))
        )
    });
    assert!(asked);
    // The origin is saved as `ear`.
    let saved = serde_json::to_value(s.game_record().unwrap()).unwrap();
    assert_eq!(saved["origin"], "ear");
    // The next round takes its place.
    s.ear_match_start(dial(1)).unwrap();
    let second = s.game_record().unwrap();
    assert_ne!(second.id, first);
    assert_eq!(second.origin, RoundOrigin::Ear);
    // Ending it leaves no round.
    s.ear_match_end();
    assert!(s.game_record().is_none());
    assert!(!s.ear_match_live());
    // And ending again is harmless.
    s.ear_match_end();
}

#[test]
fn a_match_it_round_never_takes_over_the_players_round() {
    let mut s = Session::new(init_patch());
    let spec = SpecPreset::by_id(1).unwrap().spec(1, 7);
    s.game_start(RoundSource::Settings(spec)).unwrap();
    let own = s.game_record().unwrap().id;
    let refused = s.ear_match_start(dial(0)).unwrap_err();
    assert_eq!(refused, GameError::RoundLive);
    assert_eq!(refused.code(), "round_live");
    assert_ne!(refused.hint(), "");
    // The player's round is untouched, and `ear_match_end` does not end it.
    s.ear_match_end();
    let record = s.game_record().unwrap();
    assert_eq!((record.id, record.origin), (own, RoundOrigin::Game));
    assert!(!s.ear_match_live());
    s.game_end(EndChoice::Restore).unwrap();
    s.ear_match_start(dial(0)).unwrap();
    assert!(s.ear_match_live());
}

/// A `pad` (a hidden kind) as the last generator of `patch`.
fn add_pad(patch: &Patch) -> Op {
    Op::AddModule {
        at: Position {
            section: Section::Generators,
            index: patch.generators.len(),
        },
        module: ModuleInstance::new(id("pad1"), ModuleKind::Pad),
    }
}

fn holds_hidden(patch: &Patch) -> bool {
    patch.modules().any(|(_, m)| m.kind.is_hidden())
}

/// Lane EAR (EUF's Dial it in meeting lane FXC, review 2 F8): a Match-it round is a Recreate round, so the session's
/// guard holds in it as in any round. Its patches come from the frozen parameter generator, which knows only the listed
/// kinds; while it is live no preset holding a hidden kind loads, no module of one is added, and a host state holding
/// one is refused with its text kept; once it has ended, the preset loads.
#[test]
fn a_match_it_round_keeps_hidden_kinds_out_as_any_round_does() {
    const REFUSED: &str = "experimental_refused";
    assert!(!holds_hidden(&params::base()), "the generator's base");
    let mut pad = custom_patch();
    let op = add_pad(&pad);
    apply_all(&mut pad, &[op]).unwrap();
    let mut s = Session::new(init_patch());
    s.ear_match_start(dial(0)).unwrap();
    assert!(s.frozen(), "a Match-it round is live");
    let err = s.load_preset(&pad, None).expect_err("refused in a round");
    assert_eq!(err.code(), REFUSED);
    assert!(err.hint().contains("pad"), "{}", err.hint());
    let err = s
        .edit(vec![add_pad(s.patch())], None)
        .expect_err("refused in a round");
    assert_eq!(err.code(), REFUSED);
    assert!(!holds_hidden(s.patch()));
    // Ended, the round brings the player's patch back, and the preset loads.
    s.ear_match_end();
    assert!(!s.frozen());
    assert!(s.load_preset(&pad, None).unwrap().changed);
    assert!(holds_hidden(s.patch()));
    // A host state holding one, in the next Match-it round: refused, the host's text kept, the round goes on.
    s.ear_match_start(dial(1)).unwrap();
    let mut host = s.save(None);
    host.patch = pad.to_json();
    let report = s.load(&host);
    assert_eq!(
        report
            .errors
            .iter()
            .map(enth_session::StateError::code)
            .collect::<Vec<_>>(),
        [REFUSED]
    );
    assert!(s.status().patch_unloaded, "the host's text is kept");
    assert!(s.ear_match_live(), "the round goes on");
}
