//! **Lane TSH.** The sample sizes of the statistical tests (the `ds1` and `ds2` samplers' rate and coverage tests):
//! the gate draws a quarter of each test's full count, the nightly all of it (`ENTH_FULL_SAMPLES=1`, which
//! `.github/workflows/nightly.yml` sets beside `PROPTEST_CASES`; the same pattern: a smaller fixed sample in the gate, the
//! larger one off the critical path). At their full counts the `ds2` tests took 13 to 33 s each, about 220 test-seconds
//! (the remote build machine, four at a time); a quarter keeps each under 10 s.
//!
//! The limits scale with the sample, so a limit is as many standard errors wide in the gate as in the nightly: a count
//! the full sample must pass, by the share drawn ([`Count::scaled`]); a rate's tolerance, by the square root of the
//! ratio, as the binomial standard error grows ([`Count::tolerance`]). The gate still fails on a rule broken in every
//! draw and on a rate off by about twice the nightly's tolerance; a finer bias is the nightly's to find (the broken
//! samplers lane TSH tried are in its report).

/// The gate draws one in `GATE_SHARE` of a statistical test's full count.
const GATE_SHARE: u64 = 4;

/// Whether this run draws the full counts: `ENTH_FULL_SAMPLES=1`.
#[allow(
    clippy::disallowed_methods,
    reason = "a test reads its sample size from the environment, as proptest reads PROPTEST_CASES"
)]
fn full_samples() -> bool {
    std::env::var_os("ENTH_FULL_SAMPLES").is_some_and(|v| v == "1")
}

/// A statistical test's sample: `full` draws in the nightly, a quarter of them in the gate.
#[derive(Clone, Copy, Debug)]
pub struct Count {
    /// The draws this run takes.
    pub n: u64,
    /// The draws of the full sample.
    pub full: u64,
}

impl Count {
    /// `full` draws in the nightly, a quarter of them in the gate.
    pub fn of(full: u64) -> Count {
        let n = if full_samples() {
            full
        } else {
            full / GATE_SHARE
        };
        Count { n, full }
    }

    /// A count the full sample must pass, for this sample.
    pub fn scaled(self, full: usize) -> usize {
        usize::try_from(full as u64 * self.n / self.full).unwrap()
    }

    /// A rate's tolerance at the full count, for this sample.
    pub fn tolerance(self, full: f64) -> f64 {
        full * (self.full as f64 / self.n as f64).sqrt()
    }
}

#[test]
fn a_count_scales_its_limits() {
    let c = Count {
        n: 1_000,
        full: 4_000,
    };
    assert_eq!(c.scaled(100), 25);
    assert!((c.tolerance(0.04) - 0.08).abs() < 1e-12);
    let whole = Count {
        n: 4_000,
        full: 4_000,
    };
    assert_eq!(whole.scaled(100), 100);
    assert!((whole.tolerance(0.04) - 0.04).abs() < 1e-12);
}

/// The nightly draws the full counts: `.github/workflows/nightly.yml` sets `ENTH_FULL_SAMPLES=1` where it runs the
/// workspace's tests. Without it the gate's quarter samples would be the only ones ever drawn.
#[test]
fn the_nightly_draws_the_full_counts() {
    let nightly = include_str!("../../../.github/workflows/nightly.yml");
    assert!(
        nightly.contains("ENTH_FULL_SAMPLES: \"1\""),
        "nightly.yml sets ENTH_FULL_SAMPLES=1 for the workspace's tests"
    );
}
