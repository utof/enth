//! Lane EUF's session side (`enth_session::ear`, "Match it"): a Dial it in challenge plays as a Recreate round of
//! origin `ear`. It is refused over a round of the player's own, a second one takes the first's place, its origin is
//! written as `ear` (so `gr1-report` leaves it out), and `ear_match_end` ends it and no other round.

mod common;

use enth_challenge::ear::{EarSpec, params};
use enth_challenge::{Challenge, SpecPreset};
use enth_session::Session;
use enth_session::game::{EndChoice, GameEdit, GameError, JobKind, RoundOrigin, RoundSource};

use common::init_patch;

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
    assert!(!refused.hint().is_empty());
    // The player's round is untouched, and `ear_match_end` does not end it.
    s.ear_match_end();
    let record = s.game_record().unwrap();
    assert_eq!((record.id, record.origin), (own, RoundOrigin::Game));
    assert!(!s.ear_match_live());
    s.game_end(EndChoice::Restore).unwrap();
    s.ear_match_start(dial(0)).unwrap();
    assert!(s.ear_match_live());
}
