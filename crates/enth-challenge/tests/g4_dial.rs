//! **Owner: lane G4.** Dial it in's ladder through the real round (docs/ear.md, "The parameter games' ladder"):
//! `ear-check` measures Spot the change and Ear check, whose answers are choices; Dial it in is a Recreate round
//! that `sound/1` scores, so its distances are held here.
//!
//! For every distinct round the first 64 items of a seed give at each level: the untouched start is at least 6 JND
//! from the target at level 1 and 2 JND above it, and at least a JND beyond the level's pass tolerance, so the
//! start never passes; the target passes; and the pass mark is the level's.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use enth_challenge::ear::{EarSpec, ladder, params};
use enth_challenge::model::Target;
use enth_challenge::{prepare_challenge, score_round};

#[test]
fn dial_it_in_starts_far_enough_and_never_passes_untouched() {
    let base = params::base();
    let phrase = params::phrase();
    let mut table = String::new();
    for level in 1..=params::top_level(params::DIAL_IT_IN) {
        let lvl = params::level(params::DIAL_IT_IN, level).unwrap();
        let tolerance = ladder::DIAL_TOLERANCE[usize::from(level) - 1];
        let floor = if level == 1 { 6.0 } else { 2.0 };
        let spec = EarSpec {
            game: params::DIAL_IT_IN,
            generator: params::PARAMS_GENERATOR,
            level,
            seed: 20_261_129,
            count: 8,
        };
        // The distinct rounds, by what they set.
        let mut rounds = BTreeMap::new();
        for index in 0..64 {
            let c = params::dial_it_in(&spec, index).unwrap();
            let Target::Draw(draw) = &c.target else {
                panic!("a draw target")
            };
            rounds
                .entry(serde_json::to_string(&draw.items).unwrap())
                .or_insert(c);
        }
        let mut controls = Vec::new();
        let mut closest = f64::INFINITY;
        for (what, challenge) in rounds {
            assert_eq!(
                challenge.scoring.pass_mark, lvl.pass_mark,
                "L{level} {what}"
            );
            let Target::Draw(draw) = &challenge.target else {
                unreachable!()
            };
            let target = draw.draw(&base, phrase).unwrap().patch;
            let control = challenge.constraints.editable[0].to_string();
            if !controls.contains(&control) {
                controls.push(control);
            }
            let round = prepare_challenge(challenge).unwrap();
            let untouched = score_round(&round, &base).unwrap();
            let jnd = untouched.sound.jnd;
            assert!(
                !untouched.passed,
                "L{level} {what}: the start passes ({jnd:.2} JND)"
            );
            assert!(
                jnd >= floor,
                "L{level} {what}: {jnd:.2} JND from the start, {floor} needed"
            );
            assert!(
                jnd >= tolerance + 1.0,
                "L{level} {what}: {jnd:.2} JND from the start, within a JND of the tolerance {tolerance}"
            );
            assert!(
                score_round(&round, &target).unwrap().passed,
                "L{level} {what}: the target passes"
            );
            closest = closest.min(jnd);
        }
        assert_eq!(
            controls.len(),
            lvl.moves.len(),
            "L{level}: 64 items reach every control of the pool ({controls:?})"
        );
        let _ = writeln!(
            table,
            "L{level}: tolerance {tolerance} JND (pass mark {}), closest start {closest:.1} JND, {} controls",
            lvl.pass_mark,
            lvl.moves.len()
        );
    }
    // `cargo test -p enth-challenge --test g4_dial -- --nocapture` prints the ladder's table.
    println!("{table}");
}
