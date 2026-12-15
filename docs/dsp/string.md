# Extended Karplus-Strong string: a design, not built (lane RES, 2026-12-15)

- **Status: designed, not built.** Lane RES built the [`modal`](modal.md) resonator (part 1 of its brief) and stopped before part 2, an extended Karplus-Strong string: building it means a second kind with every touch point, a time-varying allpass with its own transient handling, and a second gate run, and `comb` plus `modal` already cover most of what it would add (below). This page is the design a later lane can build from, with the baseline it must beat.
- Sources (equations only; nothing read as code): D. Jaffe and J. O. Smith, "Extensions of the Karplus-Strong plucked-string algorithm", *Computer Music Journal* 7(2), 1983 (the loss filter, the pick-position comb, tuning by phase delay); J. O. Smith, *Physical Audio Signal Processing* ("Thiran Allpass Interpolators", "Feedback Comb Filters"); S. Van Duyne and J. O. Smith, "A simplified approach to modeling dispersion caused by stiffness in strings and plates", ICMC 1994 (a cascade of equal first-order allpasses); V. Välimäki, T. I. Laakso and J. Mackenzie, "Elimination of transients in time-varying allpass fractional delay filters with application to digital waveguide modeling", ICMC 1995 (the warm-up switch). Rings' `string.cc` (MIT, read for lane RES's part 1) is a further reference: it uses a dispersion allpass and a damping filter in the same loop.

## What exists, and what a string would add

- **`comb`** ([comb.md](comb.md)) is already Jaffe and Smith's loop: a delay, a one-pole loss filter (`damping`) and a gain (`feedback`), tuned by the loss filter's phase delay at the note, read through a 4-point Lagrange interpolator, its input scaled by `1 − |feedback|` (S2 rule 3). A noise burst into it at 99 % is a Karplus-Strong pluck (golden `comb-pluck`).
- **`modal`** rings any set of mode ratios, so a struck string's stretched partials (`structure`, Rings' stiffness) and a strike position (`position`) are there, with exact decays per mode.
- **A string would add:** a decay set as a time (T60 of the fundamental) instead of a feedback percentage, so a pluck rings as long at C7 as at C2 when asked; dispersion in the loop (every partial sharpened by the same physical law, moving with the pitch, without lists); a pick-position comb on the excitation; a pluck at full level (no `1 − |feedback|` scaling); and a magnitude-flat fractional delay.

**The baseline** (measured 2026-12-15 with a temporary probe on lane RES's branch: an 8 ms noise burst into `comb` at feedback 99 %, the frequency from the phase advance between two Blackman-Harris windows): the fundamental sits within 0.03 ct of the note from C1 to C6 (a constant +0.029 ct, which is `comb`'s middle C rounded to 261.63 Hz), −0.06 ct at C7; above that the 99 % ring has fallen past −140 dB before a window can read it. The upper harmonics drift sharp as `damping` closes (the loss filter's phase delay falls with frequency): the 5th harmonic +0.07 ct at C4 with `damping` 8 kHz, +3.7 ct with 2 kHz; the 2nd +0.3 ct at C6 with 8 kHz. A built string must hold its first partial within 0.1 ct over C1–C8 and say how far its upper partials sit from the stiff-string law.

## The design

A hidden voice effect `string` (the next free discriminant after `modal`'s 26, section `voice_fx`), a kind of its own rather than a mode of `modal`: its state is a delay line per voice (up to `fs/20` samples, as `comb`'s), its parameters are not lists, and a mode would leave `modal`'s 48 list parameters dead.

**Signal path, per voice** (the voice's signal $x$ through `modal`'s strike window, the same `strike` parameter):

$$u[n] = x[n] - x[n - \beta P], \qquad y[n] = u[n] + g\, L\big(S\big(A_\eta(v[n - N])\big)\big), \qquad v[n] = y[n]$$

- $P = f_s / f_0$ the period in samples; $\beta$ = `position` (0 … 50 %; 0 skips the comb): the pick-position comb puts notches at the harmonics $k$ with $k\beta$ an integer. Feed-forward, read with `comb`'s Lagrange interpolator (no stability or transient question on this side).
- $A_\eta(z) = (\eta + z^{-1})/(1 + \eta z^{-1})$, the first-order Thiran allpass for the delay's fraction: magnitude exactly 1, so the fractional delay neither damps nor brightens.
- $S(z) = \big((a + z^{-1})/(1 + a z^{-1})\big)^M$, $M = 4$ equal first-order allpasses, $a \in (-0.9, 0]$ from `stiffness` (0 at 0 %): low frequencies are delayed more than high ones, so the upper partials come out sharp, as in a stiff string. Its low-frequency delay $M(1-a)/(1+a)$ samples has to fit inside the period (below).
- $L(z) = (1 - p)/(1 - p z^{-1})$, the loss filter at unity DC gain, $p \in [0, 0.9]$ from `damping` (bright to dark).
- $g = 10^{-3 / (T_{60} f_0)}$ per period from `decay` (the fundamental's T60, ms), so the decay is a time at every pitch.

**Tuning.** The loop's phase delay at $\omega_0 = 2\pi f_0 / f_s$ must be exactly $P$:

$$N + \Delta = P - \tau_L(\omega_0) - M\,\tau_S(\omega_0), \qquad \tau_L(\omega) = \frac{1}{\omega}\arctan\frac{p\sin\omega}{1 - p\cos\omega}, \qquad \tau_S(\omega) = 1 - \frac{2}{\omega}\arctan\frac{a\sin\omega}{1 + a\cos\omega}$$

with $N = \lfloor D - 0.5 \rfloor$ so $\Delta \in [0.5, 1.5)$, and the allpass coefficient solved for a phase delay of exactly $\Delta$ at $\omega_0$ (not the low-frequency approximation $(1-\Delta)/(1+\Delta)$, whose phase delay at the note is off by up to 0.002 ct at C4, 0.11 ct at C6, 0.87 ct at C7 and 6.6 ct at C8, computed for $\Delta$ over $[0.5, 1.5]$):

$$\eta = \frac{\sin\big(\omega_0 (1 - \Delta)/2\big)}{\sin\big(\omega_0 (1 + \Delta)/2\big)}$$

($|\eta| \le 1/3$ at low frequencies.) **The stiffness limit:** $N \ge 2$ requires $M\tau_S(\omega_0) \le P - \tau_L - 3.5$, so `stiffness` is clamped per note (at C7, $P = 22.9$ samples, $a \ge -0.6$ or so with $M = 4$); the docs must give the table.

**Bends and glide.** The module computes $D$ for each segment's end, as `comb` does, and ramps $D$ (and $g$) linearly per sample. $\eta$ follows $\Delta$ per sample (one `sin` pair per segment end, linear in between: the error is a few hundredths of a cent during a glide). When $N$ changes, $\Delta$ jumps by one and the allpass's state no longer matches its coefficient: a click. The fix is Välimäki, Laakso and Mackenzie's warm-up: when $\Delta$ comes within 0.2 of an end of its range, a second allpass starts reading at the neighbouring integer ($\Delta \pm 1$, still stable, $|\eta| < 0.6$), and the output switches to it when $\Delta$ crosses; by then it has run at least 16 samples and its start-up transient is below $0.6^{16} \approx 3 \cdot 10^{-4}$ of the signal (below $10^{-7}$ from 32 samples). The loss filter and the dispersion allpasses keep their coefficients through a pitch change (only $g$ moves with the pitch), so they need nothing.

**Level** (S2 rule 3, the same exception as `modal`'s): no input scaling, so a click of height 1 starts a ring of height about 1; the gain at a harmonic is up to $1/(1 - g)$, so `gain` (dB), the strike window and `modal`'s soft ceiling (`enth_dsp::modal::ceiling`) bound it.

**Parameters** (10): `semi`, `keytrack`, `strike` (as `modal`'s), `decay` (10 ms – 60 s, the fundamental's T60), `damping`, `stiffness`, `position`, `mix`, `gain`, and `excite` if a listener asks for the pluck's own colour (a one-pole on the input). All modulatable but `keytrack` and `strike`; none structural.

**Determinism and real time:** the transcendentals ($\sin$, $\arctan$, $10^x$) at segment ends through the pinned `libm`; per sample $+ - \times$ and integer indexing; delay lines allocated in `new` for `MAX_VOICES` and the longest period; flush on write, as `comb`.

## Tests it needs

- The first partial within 0.1 ct of the note from C1 to C8 at `damping` 0, 50 and 90 % and `stiffness` 0 and 50 % (the tuning above is exact at $f_0$, so the bound is the measurement's), and each upper partial against the stiff-string law $f_k = k f_0 \sqrt{(1 + B k^2)/(1 + B)}$ fitted to $a$, reported.
- The fundamental's T60 against `decay` across the keyboard (within 1 %).
- Bends and glide: no sample-to-sample step above the steady note's (as `modal`'s test), including glides that cross many integers of $N$; an LFO at 20 Hz over ±12 st on `semi` stays bounded.
- The module contract: the same bits for any host block, `mix` 0 bit for bit, no allocation, true silence and no subnormals after the decay, every older golden unchanged; goldens for a pluck, a stiff string and a glide; a cost case.
