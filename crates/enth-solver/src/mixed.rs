//! **Owner: lane MIX** (S2b). A mixed-variable CMA-ES: continuous, integer and categorical variables in one
//! distribution, each discrete marginal held above a lower bound (the margin) so no value's probability dies.
//!
//! The method is **`CatCMA` with Margin** (`CatCMAwM`): R. Hamano, M. Nomura, S. Saito, K. Uchida and S. Shirakawa,
//! "`CatCMA` with Margin: Stochastic Optimization for Continuous, Integer, and Categorical Variables", arXiv
//! 2504.07884 v6 (2026-01-07). Equation numbers below are that version's. In short:
//!
//! - **Continuous and integer variables** share one Gaussian `N(m, σ² A C A)` with a diagonal `A` (§2.2.1). An integer
//!   variable is the Gaussian coordinate cut at the midpoints between its allowed values. Active CMA (negative
//!   weights in the covariance update only), cumulative step-size adaptation.
//! - **Integer margin** (§4.1, §4.2, appendix A): after each update, the mean and `A` of every integer coordinate
//!   are corrected so the probability of sampling a neighbouring value is at least `α`, and no more than it was the
//!   generation before unless a neighbouring value just made it into the better half (a *successful integer
//!   mutation*). Better-half samples are moved by integer centring (Marty et al. 2024) before the update.
//! - **Categorical variables** have one probability vector each, moved along the natural gradient with an adapted
//!   trust radius (ASNG; §2.3), then clamped so every item keeps at least `α / (K − 1)` (eqs 30–31).
//! - **The margin** defaults to the paper's `α = 1 − 0.73^(1 / (N_int + N_cat))` (eqs 49–50): with every discrete
//!   variable converged, about 27 % of a generation carries some non-best discrete value, so the better half is
//!   almost always clean and the continuous search is not disturbed.
//!
//! **Provenance.** The update rules are written from the paper. It leaves four things to its references, and for
//! those the authors' MIT implementation was read (`CyberAgentAILab/cmaes`, `cmaes/_catcmawm.py`,
//! `THIRD_PARTY_NOTICES.md`): the constants (`α_snr = 1.5`, `Λ_min = 1e-30`, the active weights' scaling), the
//! integer-centring procedure, the square-root Fisher approximation of the categorical gradient, and ASNG's
//! normalised accumulation with `β = δ / √Σ(K − 1)` (the paper's eqs 26–28 print it unnormalised with
//! `β = δ / Σ(K − 1)`; this file follows the implementation the paper's experiments ran on).
//!
//! **Where this file departs from both**, on purpose:
//!
//! - **Bounds as [`cmaes`](crate::cmaes) has them:** a continuous sample is clamped into its box and the squared
//!   distance to the clamped point, in units of the box width, is added to its fitness times
//!   [`Mixed::set_penalty_weight`]. (The reference adapts Hansen's 2009 penalty weights instead.)
//! - **A step per variable.** The initial `σ² C` is `diag(step²)`, so a caller sets how far each
//!   variable may move at first: a tight step with bounds keeps a search near a plausible start. After every
//!   update `C` is rescaled to a mean diagonal of 1 with the scale moved into `σ`, which changes nothing but the
//!   rounding and keeps a long run's numbers in range.
//! - **A stream per candidate.** Candidate `i` of generation `g` draws from `derive(derive(seed, g), i)` and nothing
//!   else, so a generation asked in one batch, in pieces, or by any number of workers is the same bits.
//!
//! Like `cmaes`, it is **ask-tell** and pure: no thread, clock, file or global RNG; normals are Box-Muller through
//! `libm`, every other operation is `+ − × ÷ √` in a fixed order. Nothing calls this file yet (lane RCH wires it
//! into create).
//!
//! ```
//! use enth_solver::mixed::{CatVar, ContVar, IntVar, Mixed, Space};
//!
//! // Minimise x² + z² + [c is not item 2] over x ∈ [−3, 3], z ∈ {−3 … 3}, c ∈ {0 … 4}.
//! let space = Space {
//!     cont: vec![ContVar { lower: -3.0, upper: 3.0, start: 2.0, step: 1.0 }],
//!     int: vec![IntVar { values: (-3..=3).map(f64::from).collect(), start: 5, step: 1.0 }],
//!     cat: vec![CatVar::uniform(5)],
//! };
//! let mut es = Mixed::new(space, 8, 42).unwrap();
//! let mut best = f64::INFINITY;
//! for _ in 0..150 {
//!     let points = es.ask();
//!     let fit: Vec<f64> = points
//!         .iter()
//!         .map(|p| {
//!             let z = es.int_value(0, p.int[0]);
//!             p.cont[0] * p.cont[0] + z * z + if p.cat[0] == 2 { 0.0 } else { 1.0 }
//!         })
//!         .collect();
//!     best = fit.iter().copied().fold(best, f64::min);
//!     es.tell(&fit).unwrap();
//! }
//! assert!(best < 1e-6);
//! ```

#![allow(
    clippy::needless_range_loop,
    reason = "dense matrix code indexes several arrays by the same i, j, k, as in the paper; iterator forms hide the algebra"
)]

use core::f64::consts::{PI, SQRT_2};
use core::fmt;

use enth_dsp::util::rng::{Rng, derive};

/// Restart when the widest continuous standard deviation falls below this (the continuous search has collapsed).
pub const TOL_X: f64 = 1e-4;
/// Restart when the covariance condition number exceeds this.
pub const MAX_CONDITION: f64 = 1e14;
/// Restart when the best penalised fitness of a generation hasn't improved by 1 % for this many generations.
pub const STALL_GENERATIONS: usize = 15;
/// The fitness a non-finite value is replaced by, so a failed evaluation ranks last.
pub const WORST_FITNESS: f64 = 1e300;

/// Guards divisions and keeps marginal probabilities strictly inside (0, 0.5).
const EPS: f64 = 1e-8;
/// `Λ_min` of eq. 29: the floor of `σ² · min eig(C)`.
const MIN_EIGENVALUE: f64 = 1e-30;
/// `α_snr` of eq. 28.
const ALPHA_SNR: f64 = 1.5;
/// The floor of C's eigenvalues, C's mean diagonal being 1.
const MIN_RELATIVE_EIGENVALUE: f64 = 1e-20;
/// The step size never grows past this.
const SIGMA_MAX: f64 = 1e32;

/// A continuous variable: a box, a start and an initial step.
#[derive(Clone, Debug, PartialEq)]
pub struct ContVar {
    /// Lower bound (finite).
    pub lower: f64,
    /// Upper bound (finite, above `lower`).
    pub upper: f64,
    /// The initial mean, inside the box.
    pub start: f64,
    /// The initial standard deviation, in the units of the bounds (positive).
    pub step: f64,
}

/// An integer-like variable: an ordered list of allowed values (not necessarily whole numbers or evenly spaced).
#[derive(Clone, Debug, PartialEq)]
pub struct IntVar {
    /// The allowed values, strictly ascending, at least two.
    pub values: Vec<f64>,
    /// The index of the start value in `values`.
    pub start: usize,
    /// The initial standard deviation, in the units of `values` (positive). About the gap between neighbouring
    /// values starts the search on the start value and its neighbours.
    pub step: f64,
}

/// A categorical variable: unordered items with initial probabilities.
#[derive(Clone, Debug, PartialEq)]
pub struct CatVar {
    /// The initial probability of each item (at least two items, each `>= 0`, summing to 1 within 1e-6). They are
    /// raised to the margin before the first generation, so a zero is allowed and still gets sampled.
    pub probs: Vec<f64>,
}

impl CatVar {
    /// `k` items, equally likely.
    #[must_use]
    pub fn uniform(k: usize) -> Self {
        Self {
            probs: vec![1.0 / k.max(1) as f64; k],
        }
    }
}

/// The search space: what [`Mixed`] optimises over.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Space {
    /// Continuous variables.
    pub cont: Vec<ContVar>,
    /// Integer-like variables.
    pub int: Vec<IntVar>,
    /// Categorical variables.
    pub cat: Vec<CatVar>,
}

impl Space {
    /// The number of variables of all three kinds.
    #[must_use]
    pub fn dim(&self) -> usize {
        self.cont.len() + self.int.len() + self.cat.len()
    }
}

/// One candidate, each part in [`Space`] order.
#[derive(Clone, Debug, PartialEq)]
pub struct MixedPoint {
    /// Continuous values, inside their boxes.
    pub cont: Vec<f64>,
    /// Indices into each [`IntVar::values`] ([`Mixed::int_value`] gives the value).
    pub int: Vec<usize>,
    /// Item indices, one per categorical variable.
    pub cat: Vec<usize>,
}

/// Why a run should be abandoned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopReason {
    /// Every continuous standard deviation fell below [`TOL_X`] (only when there is a continuous variable).
    TolX,
    /// The covariance condition number exceeded [`MAX_CONDITION`] (or the step size is no longer finite).
    Condition,
    /// The best fitness of a generation hasn't improved by 1 % for [`STALL_GENERATIONS`] generations.
    Stall,
}

/// A refused setup or a mismatched tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MixedError {
    /// No variables.
    Empty,
    /// A population smaller than 4.
    Lambda,
    /// A continuous variable's bounds are not finite and ordered, its start is outside them, or its step is not
    /// positive and finite. The index is into [`Space::cont`].
    Continuous(usize),
    /// An integer variable has fewer than two values, values that are not finite and strictly ascending, a start
    /// index out of range, or a step that is not positive and finite. The index is into [`Space::int`].
    Integer(usize),
    /// A categorical variable has fewer than two items or probabilities that are negative, not finite, or do not
    /// sum to 1. The index is into [`Space::cat`].
    Categorical(usize),
    /// A margin outside `(0, 0.5)`.
    Margin,
    /// A tell got more fitness values than there are asked candidates still waiting for one, or [`Mixed::tell`]
    /// got fewer than the whole rest of the generation.
    FitnessCount {
        /// How many values the call may take (`tell`: must take).
        expected: usize,
        /// What it got.
        got: usize,
    },
}

impl fmt::Display for MixedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MixedError::Empty => f.write_str("the mixed optimiser needs at least one variable"),
            MixedError::Lambda => {
                f.write_str("the mixed optimiser needs a population of at least 4")
            }
            MixedError::Continuous(i) => write!(
                f,
                "continuous variable {i} needs finite `lower <= start <= upper`, `lower < upper` and a positive step"
            ),
            MixedError::Integer(i) => write!(
                f,
                "integer variable {i} needs at least two finite ascending values, a start index among them and a positive step"
            ),
            MixedError::Categorical(i) => write!(
                f,
                "categorical variable {i} needs at least two items with probabilities >= 0 that sum to 1"
            ),
            MixedError::Margin => f.write_str("the margin must be above 0 and below 0.5"),
            MixedError::FitnessCount { expected, got } => write!(
                f,
                "tell needs one fitness value per asked point: expected {expected}, got {got}"
            ),
        }
    }
}

impl std::error::Error for MixedError {}

/// Ask-tell `CatCMA` with Margin. See the [module docs](self).
#[derive(Clone, Debug)]
pub struct Mixed {
    space: Space,
    /// Thresholds between neighbouring values, per integer variable.
    limits: Vec<Vec<f64>>,
    nco: usize,
    nin: usize,
    nca: usize,
    /// `nco + nin`: the Gaussian's dimension (continuous coordinates first).
    nmi: usize,
    lambda: usize,
    mu: usize,
    /// All `lambda` weights; the first `mu` are positive and sum to 1, the rest are negative (active CMA).
    weights: Vec<f64>,
    weight_sum: f64,
    mueff: f64,
    cc: f64,
    cs: f64,
    c1: f64,
    cmu: f64,
    damps: f64,
    chi_n: f64,
    mean: Vec<f64>,
    sigma: f64,
    cov: Vec<Vec<f64>>,
    b: Vec<Vec<f64>>,
    d: Vec<f64>,
    /// The diagonal of `A`.
    a: Vec<f64>,
    pc: Vec<f64>,
    ps: Vec<f64>,
    /// The margin `α`.
    alpha: f64,
    /// Last generation's mutation rate per integer variable (`p_mut`; 1 before the first tell).
    pmut: Vec<f64>,
    /// Probabilities per categorical variable.
    q: Vec<Vec<f64>>,
    /// ASNG: the trust radius `δ`, the accumulated gradient `s` and its expected squared length `γ`.
    delta: f64,
    asng_s: Vec<f64>,
    asng_gamma: f64,
    generation: usize,
    penalty_weight: f64,
    seed: u64,
    /// This generation's candidates so far: the Gaussian draw before clamping and cutting, and the point handed out.
    raw: Vec<Vec<f64>>,
    points: Vec<MixedPoint>,
    /// Fitness values told so far this generation.
    told: Vec<f64>,
    run_best: f64,
    last_improve_gen: usize,
}

/// Eigen-decomposition of a symmetric matrix by cyclic Jacobi rotations: `(eigenvalues, eigenvectors as columns)`.
/// The same routine as `cmaes.rs`'s private one.
fn jacobi_eigen(a: &[Vec<f64>]) -> (Vec<f64>, Vec<Vec<f64>>) {
    let n = a.len();
    let mut m = a.to_vec();
    let mut v = vec![vec![0.0; n]; n];
    for (i, row) in v.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    for _sweep in 0..50 {
        let mut off = 0.0;
        for i in 0..n {
            for j in i + 1..n {
                off += m[i][j] * m[i][j];
            }
        }
        if off < 1e-30 {
            break;
        }
        for p in 0..n {
            for q in p + 1..n {
                if m[p][q].abs() < 1e-300 {
                    continue;
                }
                let theta = (m[q][q] - m[p][p]) / (2.0 * m[p][q]);
                let t = if theta == 0.0 {
                    1.0
                } else {
                    theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt())
                };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..n {
                    let (mkp, mkq) = (m[k][p], m[k][q]);
                    m[k][p] = c * mkp - s * mkq;
                    m[k][q] = s * mkp + c * mkq;
                }
                for k in 0..n {
                    let (mpk, mqk) = (m[p][k], m[q][k]);
                    m[p][k] = c * mpk - s * mqk;
                    m[q][k] = s * mpk + c * mqk;
                }
                for k in 0..n {
                    let (vkp, vkq) = (v[k][p], v[k][q]);
                    v[k][p] = c * vkp - s * vkq;
                    v[k][q] = s * vkp + c * vkq;
                }
            }
        }
    }
    ((0..n).map(|i| m[i][i]).collect(), v)
}

/// A standard normal by Box-Muller through `libm` (as `cmaes.rs`'s).
fn normal(rng: &mut Rng) -> f64 {
    let u1 = rng.unit_f64().max(1e-300);
    let u2 = rng.unit_f64();
    libm::sqrt(-2.0 * libm::log(u1)) * libm::cos(2.0 * PI * u2)
}

/// The standard normal's upper tail `Pr(X > x)`.
fn upper_tail(x: f64) -> f64 {
    0.5 * libm::erfc(x / SQRT_2)
}

/// The `x >= 0` with `Pr(X > x) = p` for a standard normal and `p` in (0, 0.5]: `√χ²_ppf(1 − 2p)` in the paper's
/// notation (one degree of freedom). Bisection on `erfc`, a fixed number of steps, so it is the same everywhere.
fn tail_quantile(p: f64) -> f64 {
    let (mut lo, mut hi) = (0.0_f64, 40.0_f64);
    for _ in 0..64 {
        let mid = f64::midpoint(lo, hi);
        if upper_tail(mid) > p {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    f64::midpoint(lo, hi)
}

/// The paper's `Enc` for one integer coordinate: the index of the value whose interval holds `v`
/// (`v <= threshold` belongs to the lower value).
fn encode(limits: &[f64], v: f64) -> usize {
    limits.iter().take_while(|l| **l < v).count()
}

/// Eqs 30–31: raise every probability to `qmin` and take the excess from the others in proportion.
fn categorical_margin(q: &mut [f64], qmin: f64) {
    for p in q.iter_mut() {
        *p = p.max(qmin);
    }
    let sum: f64 = q.iter().sum();
    let spare = sum - qmin * q.len() as f64;
    if spare > 0.0 {
        for p in q.iter_mut() {
            *p -= (sum - 1.0) * (*p - qmin) / spare;
        }
    }
    let sum: f64 = q.iter().sum();
    for p in q.iter_mut() {
        *p /= sum;
    }
}

/// The paper's default population: `4 + floor(3 ln n)` for `n` variables of all kinds.
#[must_use]
pub fn default_lambda(n: usize) -> usize {
    4 + libm::floor(3.0 * libm::log(n.max(1) as f64)) as usize
}

/// The paper's default margin `α = 1 − 0.73^(1 / n_discrete)` (eq. 49); 0 without discrete variables.
#[must_use]
pub fn default_margin(n_discrete: usize) -> f64 {
    if n_discrete == 0 {
        0.0
    } else {
        1.0 - libm::pow(0.73, 1.0 / n_discrete as f64)
    }
}

impl Mixed {
    /// A new run over `space` with `lambda` candidates per generation (at least 4; [`default_lambda`] is the
    /// paper's) and `seed` as its only source of randomness.
    ///
    /// # Errors
    /// [`MixedError`] for an empty space, `lambda < 4`, or a variable that is not well formed.
    pub fn new(mut space: Space, lambda: usize, seed: u64) -> Result<Self, MixedError> {
        let (nco, nin, nca) = (space.cont.len(), space.int.len(), space.cat.len());
        let nmi = nco + nin;
        if nmi + nca == 0 {
            return Err(MixedError::Empty);
        }
        if lambda < 4 {
            return Err(MixedError::Lambda);
        }
        for (i, v) in space.cont.iter().enumerate() {
            let ok = v.lower.is_finite()
                && v.upper.is_finite()
                && v.lower < v.upper
                && v.start >= v.lower
                && v.start <= v.upper
                && v.step.is_finite()
                && v.step > 0.0;
            if !ok {
                return Err(MixedError::Continuous(i));
            }
        }
        for (i, v) in space.int.iter().enumerate() {
            let ok = v.values.len() >= 2
                && v.values.iter().all(|x| x.is_finite())
                && v.values.windows(2).all(|w| w[0] < w[1])
                && v.start < v.values.len()
                && v.step.is_finite()
                && v.step > 0.0;
            if !ok {
                return Err(MixedError::Integer(i));
            }
        }
        for (i, v) in space.cat.iter().enumerate() {
            let sum: f64 = v.probs.iter().sum();
            let ok = v.probs.len() >= 2
                && v.probs.iter().all(|p| p.is_finite() && *p >= 0.0)
                && (sum - 1.0).abs() < 1e-6;
            if !ok {
                return Err(MixedError::Categorical(i));
            }
        }

        // Weights: Hansen's, with the negative half scaled for active CMA.
        let mu = lambda / 2;
        let raw_w: Vec<f64> = (0..lambda)
            .map(|i| libm::log(f64::midpoint(lambda as f64, 1.0)) - libm::log((i + 1) as f64))
            .collect();
        let pos_sum: f64 = raw_w[..mu].iter().sum();
        let pos_sq: f64 = raw_w[..mu].iter().map(|w| w * w).sum();
        let mueff = pos_sum * pos_sum / pos_sq;
        let neg_sum: f64 = raw_w[mu..].iter().sum();
        let neg_sq: f64 = raw_w[mu..].iter().map(|w| w * w).sum();
        let mueff_minus = if neg_sq > 0.0 {
            neg_sum * neg_sum / neg_sq
        } else {
            0.0
        };
        // With no Gaussian coordinates these are unused; `nf = 1` keeps them finite.
        let nf = nmi.max(1) as f64;
        let c1 = 2.0 / ((nf + 1.3) * (nf + 1.3) + mueff);
        let cmu = (1.0 - c1 - EPS)
            .min(2.0 * (mueff - 2.0 + 1.0 / mueff) / ((nf + 2.0) * (nf + 2.0) + mueff));
        let min_alpha = (1.0 + c1 / cmu)
            .min(1.0 + 2.0 * mueff_minus / (mueff + 2.0))
            .min((1.0 - c1 - cmu) / (nf * cmu));
        let neg_abs: f64 = raw_w.iter().filter(|w| **w < 0.0).map(|w| -w).sum();
        let weights: Vec<f64> = raw_w
            .iter()
            .enumerate()
            .map(|(i, w)| {
                if i < mu {
                    w / pos_sum
                } else if *w < 0.0 && neg_abs > 0.0 {
                    min_alpha * w / neg_abs
                } else {
                    0.0
                }
            })
            .collect();
        let weight_sum: f64 = weights.iter().sum();
        let cc = (4.0 + mueff / nf) / (nf + 4.0 + 2.0 * mueff / nf);
        let cs = (mueff + 2.0) / (nf + mueff + 5.0);
        let damps = 1.0 + 2.0 * (((mueff - 1.0) / (nf + 1.0)).sqrt() - 1.0).max(0.0) + cs;
        let chi_n = nf.sqrt() * (1.0 - 1.0 / (4.0 * nf) + 1.0 / (21.0 * nf * nf));

        let mut mean = Vec::with_capacity(nmi);
        let mut cov = vec![vec![0.0; nmi]; nmi];
        let mut b = vec![vec![0.0; nmi]; nmi];
        let mut d = Vec::with_capacity(nmi);
        for (i, v) in space.cont.iter().enumerate() {
            mean.push(v.start);
            cov[i][i] = v.step * v.step;
            d.push(v.step);
        }
        for (n, v) in space.int.iter().enumerate() {
            mean.push(v.values[v.start]);
            cov[nco + n][nco + n] = v.step * v.step;
            d.push(v.step);
        }
        // C starts with a mean diagonal of 1 and σ carries the scale, as after every update.
        let sigma = if nmi == 0 {
            1.0
        } else {
            ((0..nmi).map(|i| cov[i][i]).sum::<f64>() / nmi as f64).sqrt()
        };
        for i in 0..nmi {
            b[i][i] = 1.0;
            cov[i][i] /= sigma * sigma;
            d[i] /= sigma;
        }
        let limits: Vec<Vec<f64>> = space
            .int
            .iter()
            .map(|v| {
                v.values
                    .windows(2)
                    .map(|w| f64::midpoint(w[0], w[1]))
                    .collect()
            })
            .collect();

        let alpha = default_margin(nin + nca);
        for v in &mut space.cat {
            let k = v.probs.len();
            categorical_margin(&mut v.probs, alpha / (k - 1) as f64);
        }
        let q: Vec<Vec<f64>> = space.cat.iter().map(|v| v.probs.clone()).collect();
        let free: usize = q.iter().map(|p| p.len() - 1).sum();

        Ok(Self {
            space,
            limits,
            nco,
            nin,
            nca,
            nmi,
            lambda,
            mu,
            weights,
            weight_sum,
            mueff,
            cc,
            cs,
            c1,
            cmu,
            damps,
            chi_n,
            mean,
            sigma,
            cov,
            b,
            d,
            a: vec![1.0; nmi],
            pc: vec![0.0; nmi],
            ps: vec![0.0; nmi],
            alpha,
            pmut: vec![1.0; nin],
            q,
            delta: 1.0,
            asng_s: vec![0.0; free],
            asng_gamma: 0.0,
            generation: 0,
            penalty_weight: 1.0,
            seed,
            raw: Vec::new(),
            points: Vec::new(),
            told: Vec::new(),
            run_best: f64::INFINITY,
            last_improve_gen: 0,
        })
    }

    /// The space, with the categorical probabilities as they started (after the margin).
    #[must_use]
    pub fn space(&self) -> &Space {
        &self.space
    }

    /// Population per generation.
    #[must_use]
    pub fn lambda(&self) -> usize {
        self.lambda
    }

    /// Generations told so far.
    #[must_use]
    pub fn generation(&self) -> usize {
        self.generation
    }

    /// The overall step size `σ`: the root mean square of the Gaussian coordinates' deviations before `A` (at the
    /// start, of the steps). [`Mixed::std_dev`] is one variable's.
    #[must_use]
    pub fn sigma(&self) -> f64 {
        self.sigma
    }

    /// The Gaussian's mean: the continuous variables, then the integer variables on their value axis.
    #[must_use]
    pub fn mean(&self) -> &[f64] {
        &self.mean
    }

    /// The standard deviation of Gaussian coordinate `i` (continuous first, then integer): `σ · A_i · √C_ii`.
    #[must_use]
    pub fn std_dev(&self, i: usize) -> f64 {
        self.sigma * self.a[i] * self.cov[i][i].sqrt()
    }

    /// The current probabilities of categorical variable `n`.
    #[must_use]
    pub fn cat_probs(&self, n: usize) -> &[f64] {
        &self.q[n]
    }

    /// The value of integer variable `n` at `index` (as a [`MixedPoint`] carries it).
    #[must_use]
    pub fn int_value(&self, n: usize, index: usize) -> f64 {
        self.space.int[n].values[index]
    }

    /// The margin `α`: the lowest probability of sampling a neighbouring value of an integer variable, and
    /// `(K − 1)` times the lowest probability of each item of a `K`-item categorical variable.
    #[must_use]
    pub fn margin(&self) -> f64 {
        self.alpha
    }

    /// Replace the margin ([`default_margin`] is the paper's). A larger margin explores discrete values longer and
    /// disturbs the continuous search more; a smaller one risks a discrete variable stuck on a wrong value.
    ///
    /// # Errors
    /// [`MixedError::Margin`] unless `0 < alpha < 0.5`; nothing changes.
    pub fn set_margin(&mut self, alpha: f64) -> Result<(), MixedError> {
        if !(alpha > 0.0 && alpha < 0.5) {
            return Err(MixedError::Margin);
        }
        self.alpha = alpha;
        for q in &mut self.q {
            let k = q.len();
            categorical_margin(q, alpha / (k - 1) as f64);
        }
        Ok(())
    }

    /// Weight of the bound penalty `Σ ((raw − clamped) / (upper − lower))²` added to the fitness of a sample whose
    /// continuous draw fell outside its box (default 1, as `cmaes.rs`'s on a unit box). Scale it with the fitness.
    pub fn set_penalty_weight(&mut self, w: f64) {
        self.penalty_weight = w;
    }

    /// The distribution's best guess: the mean clamped into the boxes, the integer values the mean sits on, and the
    /// most probable item of each categorical variable (the lowest index on a tie).
    #[must_use]
    pub fn mode(&self) -> MixedPoint {
        MixedPoint {
            cont: (0..self.nco)
                .map(|i| self.mean[i].clamp(self.space.cont[i].lower, self.space.cont[i].upper))
                .collect(),
            int: (0..self.nin)
                .map(|n| encode(&self.limits[n], self.mean[self.nco + n]))
                .collect(),
            cat: self
                .q
                .iter()
                .map(|q| {
                    let mut best = 0;
                    for k in 1..q.len() {
                        if q[k] > q[best] {
                            best = k;
                        }
                    }
                    best
                })
                .collect(),
        }
    }

    /// How many candidates of this generation have not been asked for yet.
    #[must_use]
    pub fn remaining(&self) -> usize {
        self.lambda - self.points.len()
    }

    /// Candidate `i` of the current generation, from its own stream.
    fn sample(&self, i: usize) -> (Vec<f64>, MixedPoint) {
        let mut rng = Rng::new(derive(derive(self.seed, self.generation as u64), i as u64));
        let n = self.nmi;
        let z: Vec<f64> = (0..n).map(|_| normal(&mut rng)).collect();
        let mut v = self.mean.clone();
        for r in 0..n {
            let mut acc = 0.0;
            for c in 0..n {
                acc += self.b[r][c] * self.d[c] * z[c];
            }
            v[r] += self.sigma * self.a[r] * acc;
        }
        let cont = (0..self.nco)
            .map(|k| v[k].clamp(self.space.cont[k].lower, self.space.cont[k].upper))
            .collect();
        let int = (0..self.nin)
            .map(|k| encode(&self.limits[k], v[self.nco + k]))
            .collect();
        let cat = self
            .q
            .iter()
            .map(|q| {
                let u = rng.unit_f64();
                let mut cum = 0.0;
                let mut pick = q.len() - 1;
                for (k, p) in q.iter().enumerate() {
                    cum += p;
                    if u < cum {
                        pick = k;
                        break;
                    }
                }
                pick
            })
            .collect();
        (v, MixedPoint { cont, int, cat })
    }

    /// The next `n` candidates of this generation (fewer if fewer remain; none once all `lambda` are out). Asking in
    /// pieces gives the same candidates as one [`Mixed::ask`].
    pub fn ask_some(&mut self, n: usize) -> Vec<MixedPoint> {
        let first = self.points.len();
        let last = (first + n).min(self.lambda);
        for i in first..last {
            let (v, p) = self.sample(i);
            self.raw.push(v);
            self.points.push(p);
        }
        self.points[first..last].to_vec()
    }

    /// The rest of this generation's candidates (all `lambda` if none were asked yet), in a fixed order. Evaluate
    /// them and pass the fitness (lower is better) to [`Mixed::tell`] in the same order.
    pub fn ask(&mut self) -> Vec<MixedPoint> {
        self.ask_some(self.lambda)
    }

    /// Report the fitness of the next asked candidates, in ask order, any number at a time. When the last of the
    /// generation's `lambda` arrives the distribution is updated and `true` is returned. A non-finite fitness
    /// counts as [`WORST_FITNESS`]. Telling in pieces gives the same update as one [`Mixed::tell`].
    ///
    /// # Errors
    /// [`MixedError::FitnessCount`] for more values than asked candidates still waiting; nothing changes.
    pub fn tell_some(&mut self, fitness: &[f64]) -> Result<bool, MixedError> {
        let waiting = self.points.len() - self.told.len();
        if fitness.len() > waiting {
            return Err(MixedError::FitnessCount {
                expected: waiting,
                got: fitness.len(),
            });
        }
        self.told.extend_from_slice(fitness);
        if self.told.len() < self.lambda {
            return Ok(false);
        }
        self.update();
        Ok(true)
    }

    /// Report the fitness of the whole rest of the generation, as `cmaes.rs`'s `tell` does, and update the
    /// distribution.
    ///
    /// # Errors
    /// [`MixedError::FitnessCount`] unless every candidate has been asked and `fitness` has one value for each one
    /// not told yet; nothing changes.
    pub fn tell(&mut self, fitness: &[f64]) -> Result<(), MixedError> {
        let waiting = self.lambda - self.told.len();
        if self.points.len() != self.lambda || fitness.len() != waiting {
            return Err(MixedError::FitnessCount {
                expected: if self.points.len() == self.lambda {
                    waiting
                } else {
                    0
                },
                got: fitness.len(),
            });
        }
        self.tell_some(fitness).map(|_| ())
    }

    /// One generation's update: rank, integer centring, the Gaussian, the integer margin, the categoricals.
    fn update(&mut self) {
        let fit: Vec<f64> = (0..self.lambda)
            .map(|i| {
                let mut pen = 0.0;
                for k in 0..self.nco {
                    let width = self.space.cont[k].upper - self.space.cont[k].lower;
                    let off = (self.raw[i][k] - self.points[i].cont[k]) / width;
                    pen += off * off;
                }
                let f = if self.told[i].is_finite() {
                    self.told[i]
                } else {
                    WORST_FITNESS
                };
                f + self.penalty_weight * pen
            })
            .collect();
        let mut idx: Vec<usize> = (0..self.lambda).collect();
        idx.sort_by(|&a, &b| fit[a].total_cmp(&fit[b]).then(a.cmp(&b)));
        let gen_best = fit[idx[0]];
        if self.run_best.is_infinite() || gen_best < self.run_best - 0.01 * self.run_best.abs() {
            self.run_best = gen_best;
            self.last_improve_gen = self.generation;
        }

        let mut success = vec![false; self.nin];
        if self.nmi > 0 {
            let mut v: Vec<Vec<f64>> = idx.iter().map(|&i| self.raw[i].clone()).collect();
            self.integer_centring(&mut v, &mut success);
            self.update_gaussian(&v);
            self.integer_margin(&success);
        }
        if self.nca > 0 {
            self.update_categorical(&idx);
        }
        self.generation += 1;
        self.raw.clear();
        self.points.clear();
        self.told.clear();
    }

    /// Integer centring (Marty et al. 2024, as the paper's Algorithm 1 line 16 applies it): among the better half,
    /// a sample whose integer differs from the mean's moves onto that integer's value, and the samples that stayed
    /// on the mean's integer move towards its value just far enough to cancel the bias that introduced. Also
    /// records, per integer variable, whether such a successful mutation happened (eq. 33).
    fn integer_centring(&self, v: &mut [Vec<f64>], success: &mut [bool]) {
        for n in 0..self.nin {
            let j = self.nco + n;
            let (limits, values) = (&self.limits[n], &self.space.int[n].values);
            let mean_int = encode(limits, self.mean[j]);
            let old: Vec<f64> = (0..self.mu).map(|i| v[i][j]).collect();
            let (mut bias, mut pos, mut neg) = (0.0, 0.0, 0.0);
            for i in 0..self.mu {
                let zi = encode(limits, old[i]);
                let to_centre = values[zi] - old[i];
                if zi == mean_int {
                    if to_centre > 0.0 {
                        pos += to_centre;
                    } else {
                        neg += to_centre;
                    }
                } else {
                    success[n] = true;
                    v[i][j] = values[zi];
                    bias += to_centre;
                }
            }
            let mut share = 0.0;
            if bias * pos < 0.0 {
                share = (-bias / pos).min(1.0);
            }
            if bias * neg < 0.0 {
                share = (-bias / neg).min(1.0);
            }
            if share > 0.0 {
                for i in 0..self.mu {
                    let zi = encode(limits, old[i]);
                    let to_centre = values[zi] - old[i];
                    if zi == mean_int && bias * to_centre < 0.0 {
                        v[i][j] += share * to_centre;
                    }
                }
            }
        }
    }

    /// §2.2.1: the mean, both evolution paths, the covariance (active) and the step size, then eq. 29's floor.
    /// `v` holds the Gaussian draws best first, the better half already centred.
    fn update_gaussian(&mut self, v: &[Vec<f64>]) {
        let n = self.nmi;
        let nf = n as f64;
        // y ~ N(0, C): undo the mean, σ and A.
        let y: Vec<Vec<f64>> = v
            .iter()
            .map(|vi| {
                (0..n)
                    .map(|i| (vi[i] - self.mean[i]) / (self.sigma * self.a[i]))
                    .collect()
            })
            .collect();
        let mut yw = vec![0.0; n];
        for k in 0..self.mu {
            for i in 0..n {
                yw[i] += self.weights[k] * y[k][i];
            }
        }
        // Eq. 7 (c_m = 1).
        for i in 0..n {
            self.mean[i] += self.sigma * self.a[i] * yw[i];
        }
        // C^{-1/2} x = B D^-1 B^T x.
        let b = &self.b;
        let d = &self.d;
        let inv_sqrt = |x: &[f64]| -> Vec<f64> {
            let mut t = vec![0.0; n];
            for j in 0..n {
                for i in 0..n {
                    t[j] += b[i][j] * x[i];
                }
                t[j] /= d[j];
            }
            let mut out = vec![0.0; n];
            for i in 0..n {
                for j in 0..n {
                    out[i] += b[i][j] * t[j];
                }
            }
            out
        };
        // Eq. 8.
        let cinv_yw = inv_sqrt(&yw);
        let csn = (self.cs * (2.0 - self.cs) * self.mueff).sqrt();
        for i in 0..n {
            self.ps[i] = (1.0 - self.cs) * self.ps[i] + csn * cinv_yw[i];
        }
        let psn = self.ps.iter().map(|p| p * p).sum::<f64>().sqrt();
        // Eq. 10.
        let hsig = psn
            / (1.0 - libm::pow(1.0 - self.cs, 2.0 * (self.generation + 1) as f64)).sqrt()
            < (1.4 + 2.0 / (nf + 1.0)) * self.chi_n;
        let hs = if hsig { 1.0 } else { 0.0 };
        // Eq. 9.
        let ccn = (self.cc * (2.0 - self.cc) * self.mueff).sqrt();
        for i in 0..n {
            self.pc[i] = (1.0 - self.cc) * self.pc[i] + hs * ccn * yw[i];
        }
        // Eq. 12: a negative weight is scaled by the sample's Mahalanobis length, so the update stays positive
        // definite.
        let w: Vec<f64> = (0..self.lambda)
            .map(|k| {
                if self.weights[k] >= 0.0 {
                    self.weights[k]
                } else {
                    let m = inv_sqrt(&y[k]);
                    let len2: f64 = m.iter().map(|x| x * x).sum();
                    self.weights[k] * nf / (len2 + EPS)
                }
            })
            .collect();
        // Eq. 11.
        let keep = 1.0 - self.c1 - self.cmu * self.weight_sum
            + (1.0 - hs) * self.c1 * self.cc * (2.0 - self.cc);
        for i in 0..n {
            for j in 0..=i {
                let mut rmu = 0.0;
                for k in 0..self.lambda {
                    rmu += w[k] * y[k][i] * y[k][j];
                }
                let c = keep * self.cov[i][j] + self.c1 * self.pc[i] * self.pc[j] + self.cmu * rmu;
                self.cov[i][j] = c;
                self.cov[j][i] = c;
            }
        }
        // Eq. 13.
        self.sigma *= libm::exp((self.cs / self.damps) * (psn / self.chi_n - 1.0));
        self.sigma = self.sigma.min(SIGMA_MAX);
        // Keep C's mean diagonal at 1 and the scale in σ. The sampling distribution `σ² A C A`, both paths' roles
        // and every later update are unchanged by this (C and p_c² are homogeneous in the scale; p_σ lives in
        // whitened coordinates), but C no longer drifts towards zero while σ stands still, which a long run with
        // converged continuous variables otherwise does until the eigenvalue floor below distorts it.
        let scale = (0..n).map(|i| self.cov[i][i]).sum::<f64>() / nf;
        if scale.is_finite() && scale > 0.0 {
            let root = scale.sqrt();
            for row in &mut self.cov {
                for c in row.iter_mut() {
                    *c /= scale;
                }
            }
            for p in &mut self.pc {
                *p /= root;
            }
            self.sigma *= root;
        }
        let (ev, b) = jacobi_eigen(&self.cov);
        let floored = ev.iter().any(|e| *e < MIN_RELATIVE_EIGENVALUE);
        let ev: Vec<f64> = ev.iter().map(|e| e.max(MIN_RELATIVE_EIGENVALUE)).collect();
        if floored {
            // Rebuild C from the floored spectrum so it stays positive definite (its diagonal is under a root).
            for i in 0..n {
                for j in 0..=i {
                    let mut c = 0.0;
                    for k in 0..n {
                        c += b[i][k] * ev[k] * b[j][k];
                    }
                    self.cov[i][j] = c;
                    self.cov[j][i] = c;
                }
            }
        }
        self.d = ev.iter().map(|e| e.sqrt()).collect();
        self.b = b;
        // Eq. 29.
        let min_ev = ev.iter().copied().fold(f64::INFINITY, f64::min);
        self.sigma = self.sigma.max((MIN_EIGENVALUE / min_ev).sqrt());
    }

    /// The modified margin correction (appendix A): keep each integer variable's mutation rate at or above `α`,
    /// and at or below last generation's unless a mutation just succeeded, by moving its mean and rescaling `A`.
    fn integer_margin(&mut self, success: &[bool]) {
        let alpha = self.alpha;
        for n in 0..self.nin {
            let j = self.nco + n;
            let limits = &self.limits[n];
            let values = &self.space.int[n].values;
            let m = self.mean[j];
            let m_int = encode(limits, m);
            let cjj = self.cov[j][j].sqrt();
            let sd = self.sigma * self.a[j] * cjj;
            if m_int == 0 || m_int == values.len() - 1 {
                // An end value: one neighbouring threshold.
                let (limit, side) = if m_int == 0 {
                    (limits[0], -1.0)
                } else {
                    (limits[limits.len() - 1], 1.0)
                };
                // Eq. 70, then 71 or 72.
                let mut p = upper_tail((m - limit).abs() / sd).max(alpha);
                if !success[n] {
                    p = p.min(self.pmut[n]).max(alpha);
                }
                let p = p.clamp(EPS, 0.5 - EPS);
                // Eq. 73: the mean can sit on the end value with exactly the margin left.
                let floor =
                    (values[m_int] - limit).abs() / (self.sigma * cjj * tail_quantile(alpha));
                self.a[j] = self.a[j].max(floor);
                // Eq. 74.
                self.mean[j] = limit + side * self.sigma * self.a[j] * cjj * tail_quantile(p);
                self.pmut[n] = p;
            } else {
                // An inner value: a threshold on each side.
                let (lim_low, lim_up) = (limits[m_int - 1], limits[m_int]);
                // Eqs 75–77.
                let mut p_low = upper_tail((m - lim_low) / sd);
                let mut p_up = upper_tail((lim_up - m) / sd);
                let mut p_mid = 1.0 - p_low - p_up;
                // Eqs 78–82 after a successful mutation, 83–88 otherwise.
                p_low = p_low.max(alpha / 2.0);
                p_up = p_up.max(alpha / 2.0);
                let reserved = if success[n] {
                    alpha / 2.0
                } else {
                    p_mid = p_mid.max(1.0 - self.pmut[n]);
                    1.0 - self.pmut[n]
                };
                let sum = p_low + p_up + p_mid;
                let spare = sum - alpha - reserved;
                let shift = if spare > 1e-300 {
                    (1.0 - sum) / spare
                } else {
                    0.0
                };
                p_low += shift * (p_low - alpha / 2.0);
                p_up += shift * (p_up - alpha / 2.0);
                let p_low = p_low.clamp(EPS, 0.5 - EPS);
                let p_up = p_up.clamp(EPS, 0.5 - EPS);
                // Eq. 89, then the mean and A that give exactly these two tails.
                self.pmut[n] = p_low + p_up;
                let (t_low, t_up) = (tail_quantile(p_low), tail_quantile(p_up));
                self.mean[j] = (lim_low * t_up + lim_up * t_low) / (t_low + t_up);
                self.a[j] = (lim_up - lim_low) / (self.sigma * cjj * (t_low + t_up));
            }
        }
    }

    /// §2.3 with the better half's weights (§5): the natural-gradient step of every categorical variable inside
    /// the trust radius `δ`, the radius's adaptation (ASNG), and the margin (eqs 30–31). `idx` ranks the generation.
    fn update_categorical(&mut self, idx: &[usize]) {
        // Eq. 24 over the better half.
        let grad: Vec<Vec<f64>> = (0..self.nca)
            .map(|n| {
                (0..self.q[n].len())
                    .map(|k| {
                        let mut g = 0.0;
                        for r in 0..self.mu {
                            let hit = if self.points[idx[r]].cat[n] == k {
                                1.0
                            } else {
                                0.0
                            };
                            g += self.weights[r] * (hit - self.q[n][k]);
                        }
                        g
                    })
                    .collect()
            })
            .collect();
        // F^{1/2} G on the K − 1 free probabilities of each variable (Akimoto et al. 2019, appendix B).
        let mut sqrt_f = Vec::with_capacity(self.asng_s.len());
        for n in 0..self.nca {
            let k = self.q[n].len();
            let last = self.q[n][k - 1];
            let head: f64 = grad[n][..k - 1].iter().sum();
            for i in 0..k - 1 {
                let r = self.q[n][i].sqrt();
                sqrt_f.push(grad[n][i] / r + r * head / (last + last.sqrt()));
            }
        }
        let norm = sqrt_f.iter().map(|x| x * x).sum::<f64>().sqrt();
        // Eq. 25.
        let rate = self.delta / (norm + EPS);
        for n in 0..self.nca {
            for k in 0..self.q[n].len() {
                self.q[n][k] += rate * grad[n][k];
            }
        }
        // Eqs 26–28, on the normalised gradient (see the module docs).
        let beta = (self.delta / (self.asng_s.len() as f64).sqrt()).min(1.0);
        let gain = (beta * (2.0 - beta)).sqrt();
        for (s, g) in self.asng_s.iter_mut().zip(&sqrt_f) {
            let unit = if norm > 0.0 { g / norm } else { 0.0 };
            *s = (1.0 - beta) * *s + gain * unit;
        }
        self.asng_gamma = (1.0 - beta) * (1.0 - beta) * self.asng_gamma + beta * (2.0 - beta);
        let s2: f64 = self.asng_s.iter().map(|x| x * x).sum();
        self.delta *= libm::exp(beta * (s2 / ALPHA_SNR - self.asng_gamma));
        // Eqs 30–31.
        for q in &mut self.q {
            let k = q.len();
            categorical_margin(q, self.alpha / (k - 1) as f64);
        }
    }

    /// Whether this run should be abandoned (collapsed, ill-conditioned or stalled). The margin keeps discrete
    /// variables moving for ever, so only the continuous variables can collapse.
    #[must_use]
    pub fn stop_reason(&self) -> Option<StopReason> {
        if self.nmi > 0 {
            let dmax = self.d.iter().copied().fold(0.0, f64::max);
            let dmin = self.d.iter().copied().fold(f64::INFINITY, f64::min);
            let cond = (dmax / dmin) * (dmax / dmin);
            if !self.sigma.is_finite() || !cond.is_finite() || cond > MAX_CONDITION {
                return Some(StopReason::Condition);
            }
            if self.nco > 0 && (0..self.nco).all(|i| self.std_dev(i) < TOL_X) {
                return Some(StopReason::TolX);
            }
        }
        if self.generation - self.last_improve_gen > STALL_GENERATIONS {
            return Some(StopReason::Stall);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmaes::Cmaes;

    /// The evaluation budget of one comparison run.
    const BUDGET: usize = 20_000;
    /// The seeds every comparison runs on.
    const SEEDS: core::ops::Range<u64> = 0..20;

    /// A test function over the three kinds of variable: continuous values, integer values, item indices.
    type Func = fn(&[f64], &[f64], &[usize]) -> f64;

    /// A comparison problem: `nco` continuous variables in [−3, 3] starting at 2, `nin` integer variables over
    /// −3…3 starting at 2, `nca` categorical variables of `k` items, all steps 1.
    #[derive(Clone, Copy)]
    struct Problem {
        nco: usize,
        nin: usize,
        nca: usize,
        k: usize,
        f: Func,
        target: f64,
    }

    impl Problem {
        fn space(&self) -> Space {
            Space {
                cont: vec![
                    ContVar {
                        lower: -3.0,
                        upper: 3.0,
                        start: 2.0,
                        step: 1.0
                    };
                    self.nco
                ],
                int: vec![
                    IntVar {
                        values: (-3..=3).map(f64::from).collect(),
                        start: 5,
                        step: 1.0
                    };
                    self.nin
                ],
                cat: vec![CatVar::uniform(self.k); self.nca],
            }
        }

        fn lambda(&self) -> usize {
            default_lambda(self.nco + self.nin + self.nca)
        }

        /// Evaluations until the target is reached by [`Mixed`], or `None` within the budget.
        fn mixed(&self, seed: u64) -> Option<usize> {
            let mut es = Mixed::new(self.space(), self.lambda(), seed).unwrap();
            let mut evals = 0;
            while evals < BUDGET {
                let points = es.ask();
                let mut fit = Vec::with_capacity(points.len());
                for p in &points {
                    let z: Vec<f64> = p.int.iter().map(|&i| es.int_value(0, i)).collect();
                    let v = (self.f)(&p.cont, &z, &p.cat);
                    evals += 1;
                    if v <= self.target {
                        return Some(evals);
                    }
                    fit.push(v);
                }
                es.tell(&fit).unwrap();
            }
            None
        }

        /// The baseline: `cmaes.rs` on one continuous axis per variable, rounded when applied. An integer variable
        /// is rounded to the nearest whole number on [−3.5, 3.5]; a categorical variable is the floor of an axis on
        /// [0, k]. A run that asks to be restarted is restarted from the same start with twice the population
        /// (IPOP, as `search.rs` does), on the same evaluation count.
        fn rounded(&self, seed: u64) -> Option<usize> {
            let n = self.nco + self.nin + self.nca;
            let mut mean = vec![2.0; self.nco + self.nin];
            mean.extend(vec![self.k as f64 / 2.0; self.nca]);
            let mut lower = vec![-3.0; self.nco];
            lower.extend(vec![-3.5; self.nin]);
            lower.extend(vec![0.0; self.nca]);
            let mut upper = vec![3.0; self.nco];
            upper.extend(vec![3.5; self.nin]);
            upper.extend(vec![self.k as f64; self.nca]);
            let mut lambda = self.lambda();
            let mut evals = 0;
            let mut restart = 0_u64;
            while evals < BUDGET {
                let mut es = Cmaes::new(
                    mean.clone(),
                    1.0,
                    lambda,
                    lower.clone(),
                    upper.clone(),
                    derive(seed, restart),
                )
                .unwrap();
                while evals < BUDGET && es.stop_reason().is_none() {
                    let xs = es.ask();
                    let mut fit = Vec::with_capacity(xs.len());
                    for x in &xs {
                        let z: Vec<f64> = x[self.nco..self.nco + self.nin]
                            .iter()
                            .map(|v| v.round().clamp(-3.0, 3.0))
                            .collect();
                        let c: Vec<usize> = x[self.nco + self.nin..n]
                            .iter()
                            .map(|v| (v.floor() as usize).min(self.k - 1))
                            .collect();
                        let v = (self.f)(&x[..self.nco], &z, &c);
                        evals += 1;
                        if v <= self.target {
                            return Some(evals);
                        }
                        fit.push(v);
                    }
                    es.tell(&fit).unwrap();
                }
                lambda *= 2;
                restart += 1;
            }
            None
        }

        /// Both optimisers over [`SEEDS`]: `(solved, median evaluations)` each, an unsolved run counting as the
        /// whole budget.
        fn compare(&self, name: &str) -> ((usize, usize), (usize, usize)) {
            let summary = |runs: Vec<Option<usize>>| {
                let solved = runs.iter().flatten().count();
                let mut counts: Vec<usize> = runs.iter().map(|r| r.unwrap_or(BUDGET)).collect();
                counts.sort_unstable();
                (solved, counts[counts.len() / 2], counts)
            };
            let (ms, mm, mc) = summary(SEEDS.map(|s| self.mixed(s)).collect());
            let (rs, rm, rc) = summary(SEEDS.map(|s| self.rounded(s)).collect());
            println!("{name}: mixed solved {ms}/20 median {mm} evals {mc:?}");
            println!("{name}: rounded cmaes solved {rs}/20 median {rm} evals {rc:?}");
            ((ms, mm), (rs, rm))
        }
    }

    fn mixed_sphere(x: &[f64], z: &[f64], _c: &[usize]) -> f64 {
        x.iter().map(|v| v * v).sum::<f64>() + z.iter().map(|v| v * v).sum::<f64>()
    }

    /// Every categorical variable has one right item (item 3 of 5, so no end of a rounded axis is favoured).
    fn one_max(_x: &[f64], _z: &[f64], c: &[usize]) -> f64 {
        c.iter().filter(|&&k| k != 3).count() as f64
    }

    /// The paper's `MVProximity` (eq. 55) with 5 items: the best continuous and integer values sit at `3 ζ_n`, where
    /// `ζ_n` is variable n's item index over 5, and the items themselves pay `ζ_n`; the optimum is item 0, x = z = 0.
    fn proximity(x: &[f64], z: &[f64], c: &[usize]) -> f64 {
        let mut f = 0.0;
        for n in 0..c.len() {
            let zeta = c[n] as f64 / 5.0;
            f += (x[n] / 3.0 - zeta) * (x[n] / 3.0 - zeta)
                + (z[n] / 3.0 - zeta) * (z[n] / 3.0 - zeta)
                + zeta;
        }
        f
    }

    /// The acceptance comparison: on every seed the mixed optimiser reaches the optimum, and its median evaluation
    /// count is below the rounded baseline's. The counts are printed (`--nocapture`).
    fn assert_fewer_evaluations(name: &str, p: Problem) {
        let ((mixed_solved, mixed_median), (rounded_solved, rounded_median)) = p.compare(name);
        assert_eq!(
            mixed_solved, 20,
            "{name}: the mixed optimiser must solve every seed"
        );
        assert!(mixed_solved >= rounded_solved);
        assert!(
            mixed_median < rounded_median,
            "{name}: mixed median {mixed_median} against rounded {rounded_median}"
        );
    }

    #[test]
    fn the_mixed_sphere_takes_fewer_evaluations_than_rounded_cmaes() {
        assert_fewer_evaluations(
            "mixed sphere, 5 continuous + 5 integer",
            Problem {
                nco: 5,
                nin: 5,
                nca: 0,
                k: 5,
                f: mixed_sphere,
                target: 1e-8,
            },
        );
        assert_fewer_evaluations(
            "mixed sphere, 3 continuous + 10 integer",
            Problem {
                nco: 3,
                nin: 10,
                nca: 0,
                k: 5,
                f: mixed_sphere,
                target: 1e-8,
            },
        );
    }

    #[test]
    fn the_categorical_one_max_takes_fewer_evaluations_than_rounded_cmaes() {
        assert_fewer_evaluations(
            "one-max, 8 categorical of 5 items",
            Problem {
                nco: 0,
                nin: 0,
                nca: 8,
                k: 5,
                f: one_max,
                target: 0.0,
            },
        );
        assert_fewer_evaluations(
            "one-max, 15 categorical of 5 items",
            Problem {
                nco: 0,
                nin: 0,
                nca: 15,
                k: 5,
                f: one_max,
                target: 0.0,
            },
        );
    }

    #[test]
    fn continuous_values_that_depend_on_the_categorical_choice_take_fewer_evaluations() {
        assert_fewer_evaluations(
            "proximity, 4 continuous + 4 integer + 4 categorical",
            Problem {
                nco: 4,
                nin: 4,
                nca: 4,
                k: 5,
                f: proximity,
                target: 1e-8,
            },
        );
    }

    /// Every number of the distribution, as bits.
    fn state_bits(es: &Mixed) -> Vec<u64> {
        let mut out: Vec<u64> = Vec::new();
        out.extend(es.mean.iter().map(|v| v.to_bits()));
        out.push(es.sigma.to_bits());
        out.extend(es.a.iter().map(|v| v.to_bits()));
        out.extend(es.cov.iter().flatten().map(|v| v.to_bits()));
        out.extend(es.b.iter().flatten().map(|v| v.to_bits()));
        out.extend(es.d.iter().map(|v| v.to_bits()));
        out.extend(es.pc.iter().map(|v| v.to_bits()));
        out.extend(es.ps.iter().map(|v| v.to_bits()));
        out.extend(es.pmut.iter().map(|v| v.to_bits()));
        out.extend(es.q.iter().flatten().map(|v| v.to_bits()));
        out.push(es.delta.to_bits());
        out.extend(es.asng_s.iter().map(|v| v.to_bits()));
        out.push(es.asng_gamma.to_bits());
        out
    }

    fn small_problem() -> Problem {
        Problem {
            nco: 3,
            nin: 3,
            nca: 3,
            k: 5,
            f: proximity,
            target: 0.0,
        }
    }

    fn evaluate(es: &Mixed, p: &MixedPoint) -> f64 {
        let z: Vec<f64> = p.int.iter().map(|&i| es.int_value(0, i)).collect();
        proximity(&p.cont, &z, &p.cat)
    }

    #[test]
    fn a_generation_asked_and_told_in_pieces_is_the_same_bits_as_one_batch() {
        let lambda = 12;
        let mut whole = Mixed::new(small_problem().space(), lambda, 77).unwrap();
        // Uneven pieces, a different cut every generation, with tells interleaved between asks.
        let cuts: [&[usize]; 4] = [&[1, 11], &[5, 4, 3], &[12], &[2, 2, 2, 2, 2, 1, 1]];
        let mut pieces = Mixed::new(small_problem().space(), lambda, 77).unwrap();
        for generation in 0..40 {
            let batch = whole.ask();
            assert_eq!(batch.len(), lambda);
            assert!(whole.ask().is_empty(), "a generation is asked once");
            let fit: Vec<f64> = batch.iter().map(|p| evaluate(&whole, p)).collect();
            whole.tell(&fit).unwrap();

            let mut asked = Vec::new();
            let mut updated = false;
            for (i, &n) in cuts[generation % cuts.len()].iter().enumerate() {
                let part = pieces.ask_some(n);
                assert_eq!(part.len(), n);
                let part_fit: Vec<f64> = part.iter().map(|p| evaluate(&pieces, p)).collect();
                asked.extend(part);
                if i % 2 == 0 {
                    // Told straight away, one piece at a time.
                    updated = pieces.tell_some(&part_fit).unwrap();
                } else {
                    // Told value by value.
                    for v in &part_fit {
                        updated = pieces.tell_some(core::slice::from_ref(v)).unwrap();
                    }
                }
            }
            assert!(updated, "the last value of a generation updates");
            assert_eq!(asked, batch, "generation {generation}: the same candidates");
            assert_eq!(
                state_bits(&pieces),
                state_bits(&whole),
                "generation {generation}"
            );
        }
        assert_eq!(whole.generation(), 40);
    }

    #[test]
    fn the_same_seed_gives_the_same_run_bit_for_bit() {
        let run = |seed| {
            let mut es = Mixed::new(small_problem().space(), 10, seed).unwrap();
            let mut all = Vec::new();
            for _ in 0..30 {
                let points = es.ask();
                let fit: Vec<f64> = points.iter().map(|p| evaluate(&es, p)).collect();
                all.extend(fit.iter().map(|v| v.to_bits()));
                es.tell(&fit).unwrap();
            }
            (all, state_bits(&es))
        };
        let (a, b, c) = (run(5), run(5), run(6));
        assert_eq!(a, b);
        assert_ne!(a.0, c.0, "another seed, another stream");
    }

    #[test]
    fn a_best_item_that_starts_at_the_margin_is_still_found() {
        // Six items; the prior puts everything on the five wrong ones and nothing on item 4.
        let mut probs = vec![0.2; 6];
        probs[4] = 0.0;
        let space = Space {
            cat: vec![CatVar { probs }, CatVar::uniform(3)],
            ..Space::default()
        };
        let mut es = Mixed::new(space, 8, 3).unwrap();
        let qmin = es.margin() / 5.0;
        assert!(
            (es.cat_probs(0)[4] - qmin).abs() < 1e-12,
            "a zero prior is raised to the margin, not above it"
        );
        let mut found_at = None;
        for generation in 0..200 {
            let points = es.ask();
            let fit: Vec<f64> = points
                .iter()
                .map(|p| if p.cat[0] == 4 { 0.0 } else { 1.0 })
                .collect();
            es.tell(&fit).unwrap();
            if es.cat_probs(0)[4] > 0.5 {
                found_at = Some(generation + 1);
                break;
            }
        }
        let generations = found_at.expect("the item at the margin must take over");
        println!(
            "margin start: item found after {generations} generations ({} evaluations)",
            generations * 8
        );
        assert_eq!(es.mode().cat[0], 4);
    }

    #[test]
    fn a_categorical_variable_never_stalls_on_one_item() {
        let space = Space {
            cat: vec![CatVar::uniform(5), CatVar::uniform(2), CatVar::uniform(8)],
            ..Space::default()
        };
        let mut es = Mixed::new(space, 8, 11).unwrap();
        let alpha = es.margin();
        let check_floor = |es: &Mixed| {
            for n in 0..3 {
                let q = es.cat_probs(n);
                let qmin = alpha / (q.len() - 1) as f64;
                assert!(
                    q.iter().all(|p| *p >= qmin * (1.0 - 1e-9)),
                    "{q:?} under {qmin}"
                );
                assert!((q.iter().sum::<f64>() - 1.0).abs() < 1e-12);
            }
        };
        // Phase 1: item 0 is best everywhere, for long enough that every other item sits at the floor.
        for _ in 0..300 {
            let points = es.ask();
            let fit: Vec<f64> = points
                .iter()
                .map(|p| p.cat.iter().filter(|&&k| k != 0).count() as f64)
                .collect();
            es.tell(&fit).unwrap();
            check_floor(&es);
        }
        assert_eq!(es.mode().cat, vec![0, 0, 0]);
        for n in 0..3 {
            let k = es.cat_probs(n).len();
            assert!(
                es.cat_probs(n)[0] > 1.0 - alpha - 1e-6,
                "converged onto item 0"
            );
            assert!((es.cat_probs(n)[k - 1] - alpha / (k - 1) as f64).abs() < 1e-9);
        }
        // Even converged, every item is still drawn now and then.
        let mut seen = [vec![false; 5], vec![false; 2], vec![false; 8]];
        for _ in 0..300 {
            let points = es.ask();
            for p in &points {
                for n in 0..3 {
                    seen[n][p.cat[n]] = true;
                }
            }
            let fit: Vec<f64> = points
                .iter()
                .map(|p| p.cat.iter().filter(|&&k| k != 0).count() as f64)
                .collect();
            es.tell(&fit).unwrap();
        }
        assert!(seen.iter().flatten().all(|s| *s), "{seen:?}");
        // Phase 2: the landscape changes and the last item of each variable becomes best. A distribution that had
        // collapsed onto item 0 could never follow.
        let best = [4, 1, 7];
        let mut followed_at = None;
        for generation in 0..400 {
            let points = es.ask();
            let fit: Vec<f64> = points
                .iter()
                .map(|p| (0..3).filter(|&n| p.cat[n] != best[n]).count() as f64)
                .collect();
            es.tell(&fit).unwrap();
            check_floor(&es);
            if es.mode().cat == best {
                followed_at = Some(generation + 1);
                break;
            }
        }
        let generations = followed_at.expect("the distribution must follow the new best items");
        println!("categorical switch followed after {generations} generations");
    }

    #[test]
    fn an_integer_variable_keeps_its_margin_and_follows_a_moved_optimum() {
        let space = Space {
            cont: vec![ContVar {
                lower: -1.0,
                upper: 1.0,
                start: 0.5,
                step: 0.3,
            }],
            int: vec![
                IntVar {
                    values: (0..=8).map(f64::from).collect(),
                    start: 4,
                    step: 1.0,
                },
                // Uneven values, and only two of them: both ends at once.
                IntVar {
                    values: vec![0.01, 1.0],
                    start: 0,
                    step: 0.5,
                },
            ],
            cat: Vec::new(),
        };
        let mut es = Mixed::new(space, 8, 21).unwrap();
        let alpha = es.margin();
        let run = |es: &mut Mixed, best: [usize; 2], generations: usize| -> (usize, [usize; 2]) {
            let mut off_mean = [0_usize; 2];
            let mut reached = generations;
            for generation in 0..generations {
                let mode = es.mode().int;
                let points = es.ask();
                for p in &points {
                    for n in 0..2 {
                        off_mean[n] += usize::from(p.int[n] != mode[n]);
                    }
                }
                let fit: Vec<f64> = points
                    .iter()
                    .map(|p| {
                        let d0 = p.int[0] as f64 - best[0] as f64;
                        let d1 = p.int[1] as f64 - best[1] as f64;
                        p.cont[0] * p.cont[0] + d0 * d0 + d1 * d1
                    })
                    .collect();
                es.tell(&fit).unwrap();
                assert!(
                    state_bits(es)
                        .iter()
                        .all(|b| f64::from_bits(*b).is_finite())
                );
                for n in 0..2 {
                    assert!(
                        es.pmut[n] >= alpha * (1.0 - 1e-6) && es.pmut[n] <= 1.0,
                        "mutation rate {} under the margin {alpha}",
                        es.pmut[n]
                    );
                }
                if reached == generations && es.mode().int == best {
                    reached = generation + 1;
                }
            }
            (reached, off_mean)
        };
        // Long enough for the continuous variable to converge far below the integer spacing: without a margin the
        // integer coordinates' deviation would follow it down and every sample would be the same integer.
        let (_, _) = run(&mut es, [1, 0], 400);
        assert_eq!(es.mode().int, vec![1, 0]);
        assert!(
            es.std_dev(0) < 1e-6,
            "the continuous variable converged: {}",
            es.std_dev(0)
        );
        assert!(
            es.std_dev(1) > 0.1 && es.std_dev(2) > 0.1,
            "the integer coordinates did not"
        );
        // Converged, a neighbouring integer is still sampled at about the margin's rate.
        let (_, off_mean) = run(&mut es, [1, 0], 400);
        for n in 0..2 {
            let rate = off_mean[n] as f64 / (400.0 * 8.0);
            println!("integer variable {n}: mutation rate {rate:.4} at margin {alpha:.4}");
            assert!(
                rate > alpha / 2.0 && rate < alpha * 2.0,
                "rate {rate} at margin {alpha}"
            );
        }
        // The optimum moves six values up, and to the other end of the pair.
        let (reached, _) = run(&mut es, [7, 1], 400);
        println!("integer switch followed after {reached} generations");
        assert_eq!(es.mode().int, vec![7, 1]);
        assert!(reached < 400);
    }

    #[test]
    fn continuous_only_it_minimises_the_sphere_and_rosenbrock() {
        let space = |n: usize, start: f64, step: f64, bound: f64| Space {
            cont: vec![
                ContVar {
                    lower: -bound,
                    upper: bound,
                    start,
                    step
                };
                n
            ],
            ..Space::default()
        };
        let mut es = Mixed::new(space(5, 2.0, 1.0, 5.0), default_lambda(5), 7).unwrap();
        let mut best = f64::INFINITY;
        for _ in 0..150 {
            let points = es.ask();
            let fit: Vec<f64> = points
                .iter()
                .map(|p| p.cont.iter().map(|v| v * v).sum())
                .collect();
            best = fit.iter().copied().fold(best, f64::min);
            es.tell(&fit).unwrap();
        }
        assert!(best < 1e-12, "sphere best {best}");
        let mut es = Mixed::new(space(4, -1.0, 0.5, 3.0), 12, 11).unwrap();
        let mut best = f64::INFINITY;
        for _ in 0..600 {
            let points = es.ask();
            let fit: Vec<f64> = points
                .iter()
                .map(|p| {
                    p.cont
                        .windows(2)
                        .map(|w| {
                            100.0 * (w[1] - w[0] * w[0]) * (w[1] - w[0] * w[0])
                                + (1.0 - w[0]) * (1.0 - w[0])
                        })
                        .sum()
                })
                .collect();
            best = fit.iter().copied().fold(best, f64::min);
            es.tell(&fit).unwrap();
        }
        assert!(best < 1e-8, "rosenbrock best {best}");
    }

    #[test]
    fn samples_stay_inside_the_box_and_an_outside_optimum_lands_on_the_bound() {
        let space = Space {
            cont: vec![
                ContVar {
                    lower: 0.0,
                    upper: 1.0,
                    start: 0.5,
                    step: 0.4,
                },
                // A wide box: the penalty is in units of the width, so it is no stronger here.
                ContVar {
                    lower: -100.0,
                    upper: 100.0,
                    start: 0.0,
                    step: 40.0,
                },
            ],
            int: vec![IntVar {
                values: vec![1.0, 2.0, 4.0, 8.0],
                start: 0,
                step: 2.0,
            }],
            cat: vec![CatVar::uniform(2)],
        };
        let mut es = Mixed::new(space, 10, 9).unwrap();
        let mut best = (None, f64::INFINITY);
        for _ in 0..200 {
            let points = es.ask();
            let mut fit = Vec::new();
            for p in &points {
                assert!((0.0..=1.0).contains(&p.cont[0]) && (-100.0..=100.0).contains(&p.cont[1]));
                assert!(p.int[0] < 4 && p.cat[0] < 2);
                // The optimum (2, 300, 8, item 1) is outside both boxes.
                let z = es.int_value(0, p.int[0]);
                let v = (p.cont[0] - 2.0) * (p.cont[0] - 2.0)
                    + ((p.cont[1] - 300.0) / 100.0) * ((p.cont[1] - 300.0) / 100.0)
                    + (z - 8.0) * (z - 8.0)
                    + if p.cat[0] == 1 { 0.0 } else { 1.0 };
                if v < best.1 {
                    best = (Some(p.clone()), v);
                }
                fit.push(v);
            }
            es.tell(&fit).unwrap();
        }
        let p = best.0.unwrap();
        assert!(p.cont[0] > 0.999 && p.cont[1] > 99.9, "{p:?}");
        assert_eq!((p.int[0], p.cat[0]), (3, 1));
        let mode = es.mode();
        assert!(mode.cont[0] <= 1.0 && mode.cont[1] <= 100.0);
    }

    #[test]
    fn a_tight_step_keeps_the_first_generations_near_the_start() {
        let space = |step: f64| Space {
            cont: vec![
                ContVar {
                    lower: 0.0,
                    upper: 1.0,
                    start: 0.5,
                    step,
                },
                ContVar {
                    lower: 0.0,
                    upper: 1.0,
                    start: 0.5,
                    step: 0.3,
                },
            ],
            ..Space::default()
        };
        let spread = |step: f64| {
            let mut es = Mixed::new(space(step), 64, 4).unwrap();
            let points = es.ask();
            let dev = |k: usize| {
                (points
                    .iter()
                    .map(|p| (p.cont[k] - 0.5) * (p.cont[k] - 0.5))
                    .sum::<f64>()
                    / 64.0)
                    .sqrt()
            };
            (dev(0), dev(1))
        };
        let (tight, wide) = spread(0.01);
        assert!(
            tight < 0.02 && wide > 0.15,
            "per-variable steps: {tight} and {wide}"
        );
    }

    #[test]
    fn a_run_asks_to_be_restarted_when_it_collapses_or_stalls() {
        let space = Space {
            cont: vec![
                ContVar {
                    lower: 0.0,
                    upper: 1.0,
                    start: 0.5,
                    step: 0.2
                };
                2
            ],
            int: vec![IntVar {
                values: vec![0.0, 1.0, 2.0],
                start: 1,
                step: 1.0,
            }],
            cat: vec![CatVar::uniform(3)],
        };
        let mut es = Mixed::new(space.clone(), 8, 1).unwrap();
        let mut stopped = None;
        for _ in 0..3000 {
            let points = es.ask();
            let fit: Vec<f64> = points
                .iter()
                .map(|p| {
                    1.0 + p.cont[0] * p.cont[0]
                        + p.cont[1] * p.cont[1]
                        + p.int[0] as f64
                        + p.cat[0] as f64
                })
                .collect();
            es.tell(&fit).unwrap();
            if let Some(r) = es.stop_reason() {
                stopped = Some(r);
                break;
            }
        }
        assert!(stopped.is_some(), "a converged run must signal a restart");
        let mut flat = Mixed::new(space, 8, 1).unwrap();
        let mut reason = None;
        for _ in 0..(STALL_GENERATIONS + 4) {
            let n = flat.ask().len();
            flat.tell(&vec![1.0; n]).unwrap();
            reason = flat.stop_reason().or(reason);
        }
        assert_eq!(reason, Some(StopReason::Stall));
    }

    #[test]
    fn bad_setups_and_mismatched_tells_are_errors_not_panics() {
        let cont = |lower: f64, upper: f64, start: f64, step: f64| Space {
            cont: vec![ContVar {
                lower,
                upper,
                start,
                step,
            }],
            ..Space::default()
        };
        let int = |values: Vec<f64>, start: usize, step: f64| Space {
            int: vec![IntVar {
                values,
                start,
                step,
            }],
            ..Space::default()
        };
        let cat = |probs: Vec<f64>| Space {
            cat: vec![CatVar { probs }],
            ..Space::default()
        };
        let err = |space: Space, lambda: usize| Mixed::new(space, lambda, 1).unwrap_err();
        assert_eq!(err(Space::default(), 8), MixedError::Empty);
        assert_eq!(err(cont(0.0, 1.0, 0.5, 0.3), 3), MixedError::Lambda);
        assert_eq!(err(cont(1.0, 0.0, 0.5, 0.3), 8), MixedError::Continuous(0));
        assert_eq!(err(cont(0.0, 1.0, 1.5, 0.3), 8), MixedError::Continuous(0));
        assert_eq!(err(cont(0.0, 1.0, 0.5, 0.0), 8), MixedError::Continuous(0));
        assert_eq!(
            err(cont(0.0, f64::INFINITY, 0.5, 0.3), 8),
            MixedError::Continuous(0)
        );
        assert_eq!(
            err(cont(0.0, 1.0, f64::NAN, 0.3), 8),
            MixedError::Continuous(0)
        );
        assert_eq!(err(int(vec![1.0], 0, 1.0), 8), MixedError::Integer(0));
        assert_eq!(err(int(vec![1.0, 1.0], 0, 1.0), 8), MixedError::Integer(0));
        assert_eq!(err(int(vec![2.0, 1.0], 0, 1.0), 8), MixedError::Integer(0));
        assert_eq!(err(int(vec![1.0, 2.0], 2, 1.0), 8), MixedError::Integer(0));
        assert_eq!(err(int(vec![1.0, 2.0], 0, -1.0), 8), MixedError::Integer(0));
        assert_eq!(err(cat(vec![1.0]), 8), MixedError::Categorical(0));
        assert_eq!(err(cat(vec![0.5, 0.6]), 8), MixedError::Categorical(0));
        assert_eq!(err(cat(vec![1.5, -0.5]), 8), MixedError::Categorical(0));

        let mut es = Mixed::new(small_problem().space(), 8, 1).unwrap();
        assert_eq!(es.set_margin(0.0).unwrap_err(), MixedError::Margin);
        assert_eq!(es.set_margin(0.5).unwrap_err(), MixedError::Margin);
        assert_eq!(es.set_margin(f64::NAN).unwrap_err(), MixedError::Margin);
        es.set_margin(0.1).unwrap();
        assert!((es.margin() - 0.1).abs() < 1e-15);
        // Nothing asked: nothing can be told.
        assert_eq!(
            es.tell(&[1.0; 8]).unwrap_err(),
            MixedError::FitnessCount {
                expected: 0,
                got: 8
            }
        );
        assert_eq!(
            es.tell_some(&[1.0]).unwrap_err(),
            MixedError::FitnessCount {
                expected: 0,
                got: 1
            }
        );
        assert_eq!(es.ask_some(3).len(), 3);
        assert_eq!(es.remaining(), 5);
        // More values than asked candidates, and a whole-generation tell before the whole generation is out.
        assert_eq!(
            es.tell_some(&[1.0; 4]).unwrap_err(),
            MixedError::FitnessCount {
                expected: 3,
                got: 4
            }
        );
        assert!(es.tell(&[1.0; 8]).is_err());
        assert_eq!(es.ask().len(), 5);
        assert_eq!(
            es.tell(&[1.0; 3]).unwrap_err(),
            MixedError::FitnessCount {
                expected: 8,
                got: 3
            }
        );
        // Failed evaluations rank last and never poison the state.
        let mut fit = vec![1.0; 8];
        fit[2] = f64::NAN;
        fit[5] = f64::INFINITY;
        es.tell(&fit).unwrap();
        assert_eq!(es.generation(), 1);
        assert!(
            state_bits(&es)
                .iter()
                .all(|b| f64::from_bits(*b).is_finite())
        );
    }

    #[test]
    fn the_helpers_agree_with_their_definitions() {
        // The quantile inverts the tail.
        for p in [1e-8, 1e-4, 0.01, 0.135, 0.25, 0.4, 0.5 - 1e-8] {
            let x = tail_quantile(p);
            assert!(
                (upper_tail(x) - p).abs() < 1e-12 * p.max(1e-4),
                "p {p} x {x}"
            );
        }
        assert!((tail_quantile(0.025) - 1.959_963_984_540_054).abs() < 1e-9);
        assert!(tail_quantile(0.5).abs() < 1e-12);
        // A value on a threshold belongs to the lower value.
        let limits = [0.5, 1.5, 3.0];
        assert_eq!(encode(&limits, -9.0), 0);
        assert_eq!(encode(&limits, 0.5), 0);
        assert_eq!(encode(&limits, 0.500_001), 1);
        assert_eq!(encode(&limits, 3.0), 2);
        assert_eq!(encode(&limits, 9.0), 3);
        // The margin raises the small and takes from the large in proportion.
        let mut q = vec![0.9, 0.1, 0.0, 0.0];
        categorical_margin(&mut q, 0.05);
        assert!((q.iter().sum::<f64>() - 1.0).abs() < 1e-15);
        assert!((q[2] - 0.05).abs() < 1e-12 && (q[3] - 0.05).abs() < 1e-12);
        assert!(q[0] > q[1] && q[1] > 0.05);
        // Defaults are the paper's.
        assert_eq!(default_lambda(18), 12);
        assert!((default_margin(1) - 0.27).abs() < 1e-12);
        assert!((default_margin(4) - (1.0 - 0.73_f64.sqrt().sqrt())).abs() < 1e-12);
        assert!(default_margin(0).abs() < f64::EPSILON);
    }
}
