//! Heterodyne comb that hears each call on one side of a carrier only (single sideband).
//!
//! [`HetComb`](crate::heterodyne::HetComb) hears both sides of each local oscillator, so a call at
//! an oscillator's frequency comes out at 0 Hz, and a call halfway between two comes out at 15 kHz,
//! which many people cannot hear. This comb divides the range from its lowest frequency up into
//! bands 8 kHz wide, and every band comes out at 1.5 to 9.5 kHz:
//!
//! ```text
//! output = 1.5 kHz + ((call - lowest) mod 8 kHz)
//! ```
//!
//! Where two bands meet, each is 6 dB down, so the call is heard as two notes 8 kHz apart.
//!
//! # How it is computed
//!
//! Weaver's method. The input is multiplied by complex carriers at the middle of each band, which
//! moves every band to -4 to +4 kHz. The real and the imaginary part are low-passed at 4 kHz and
//! then moved up by 5.5 kHz, and the output is twice the real part.
//!
//! - All bands use one filter, because a filter is linear (as in `HetComb`).
//! - The carriers are `sample rate / P` apart, so their sum is one carrier times a pattern that
//!   repeats every `P` samples. The pattern is in a table, so the number of bands costs nothing.
//! - The low-pass is a 6th-order Chebyshev filter with 0.1 dB of ripple. 4.5 kHz from the middle of
//!   a band it is 16 dB down and at 5 kHz 24 dB, against 13 and 20 dB for an 8th-order Butterworth,
//!   which has one more section, and 8 and 11 dB for a 96-tap FIR with a Kaiser window, which also
//!   needs about 4 times as many operations.
//! - The oscillators are worked out for a block of samples at a time, and then each channel is
//!   filtered for that block in one loop, with its filter state in the processor's registers.

use core::f32::consts::{PI, TAU};

use crate::biquad::Biquad;
use crate::osc::{Nco, do_not_unroll};

/// The lowest frequency of a band comes out at this frequency.
pub const LOWEST_OUTPUT_HZ: f32 = 1_500.0;
/// The distance between the carriers that `P` is chosen for, in Hz.
pub const BAND_HZ: f32 = 8_000.0;

/// Samples worked on at a time.
const BLOCK: usize = 32;

/// Frequency and Q of each section of the low-pass: a 6th-order Chebyshev filter with 0.1 dB of
/// ripple that is 6 dB down at frequency 1.
const SECTIONS: [(f32, f32); 3] = [(0.450_50, 0.599_46), (0.732_56, 1.331_57), (0.932_92, 4.632_90)];

/// One filter section's coefficients. The gain of all the sections is in the carriers, so their
/// numerators are 1, 2, 1.
#[derive(Clone, Copy, Debug)]
struct Section {
    a1: f32,
    a2: f32,
}

/// The filter state of one channel: z1 and z2 of the real and the imaginary part, per section.
type ChannelState = [[f32; 4]; SECTIONS.len()];

/// The comb for one or two channels. `P` is the number of samples in which the carriers' pattern
/// repeats, and the bands are `sample rate / P` wide: choose the whole number nearest to
/// `sample rate /` [`BAND_HZ`], which is 24 at 192 kHz.
#[derive(Clone, Debug)]
pub struct SidebandComb<const P: usize> {
    sample_rate: f32,
    lowest_hz: f32,
    bands: usize,
    /// The carrier at the middle of the lowest band.
    carrier: Nco,
    /// The sum of the carriers relative to that one, (cos, sin) × `gain`, and the next entry to use.
    pattern: [(f32, f32); P],
    next: usize,
    /// Moves the filtered bands up to the output frequencies.
    shift: Nco,
    sections: [Section; SECTIONS.len()],
    /// The gain in `pattern`: the sections' gain, for a response of 1 at 0 Hz, times 2, as half of
    /// a real tone is in its negative frequency.
    gain: f32,
    /// The state of each channel's filter. The mono path uses only the first.
    state: [ChannelState; 2],
}

impl<const P: usize> SidebandComb<P> {
    /// Bands from `lowest_hz` up to half the sample rate, as many as fit whole.
    pub fn new(sample_rate: f32, lowest_hz: f32) -> Self {
        let band_hz = sample_rate / P as f32;
        let mut gain = 2.0;
        let sections = SECTIONS.map(|(f, q)| {
            let filter = Biquad::lowpass(sample_rate, f * band_hz / 2.0, q);
            gain *= filter.b0;
            Section { a1: filter.a1, a2: filter.a2 }
        });
        let mut comb = Self {
            sample_rate,
            lowest_hz,
            bands: 0,
            carrier: Nco::new(sample_rate, 0.0),
            pattern: [(0.0, 0.0); P],
            next: 0,
            shift: Nco::new(sample_rate, LOWEST_OUTPUT_HZ + band_hz / 2.0),
            sections,
            gain,
            state: Default::default(),
        };
        comb.set_lowest(lowest_hz);
        comb
    }

    /// Move the bands so that the lowest starts at `lowest_hz`.
    pub fn set_lowest(&mut self, lowest_hz: f32) {
        self.lowest_hz = lowest_hz;
        self.carrier.set_freq(lowest_hz + self.band_hz() / 2.0);
        self.bands = ((self.sample_rate / 2.0 - lowest_hz) / self.band_hz()) as usize;
        for (n, entry) in self.pattern.iter_mut().enumerate() {
            *entry = (0.0, 0.0);
            for k in 0..self.bands {
                // With equal start phases, all the carriers would add up once every P samples, and
                // clicks would be louder. These start phases keep the sum near sqrt(bands).
                let turns = ((k * n) % P) as f32 / P as f32;
                let phase = TAU * turns + PI * (k * k) as f32 / self.bands as f32;
                entry.0 += self.gain * libm::cosf(phase);
                entry.1 += self.gain * libm::sinf(phase);
            }
        }
    }

    /// The lowest frequency heard.
    pub fn lowest(&self) -> f32 {
        self.lowest_hz
    }

    /// The width of a band, which is also the distance between the carriers.
    pub fn band_hz(&self) -> f32 {
        self.sample_rate / P as f32
    }

    /// The number of bands.
    pub fn bands(&self) -> usize {
        self.bands
    }

    /// The highest frequency heard: the top of the last band.
    pub fn highest(&self) -> f32 {
        self.lowest_hz + self.bands as f32 * self.band_hz()
    }

    pub fn reset(&mut self) {
        self.carrier.reset_phase();
        self.shift.reset_phase();
        self.next = 0;
        self.state = Default::default();
    }

    /// See [`Heterodyne::copy_filter_to_second_channel`](crate::heterodyne::Heterodyne::copy_filter_to_second_channel).
    pub fn copy_filter_to_second_channel(&mut self) {
        self.state[1] = self.state[0];
    }

    pub fn process(&mut self, input: &[f32], output: &mut [f32]) {
        debug_assert_eq!(input.len(), output.len());
        self.run(&[input], &mut [output]);
    }

    /// Both channels, with one set of carriers. All four slices must have the same length.
    pub fn process_stereo(&mut self, left: &[f32], right: &[f32], out_left: &mut [f32], out_right: &mut [f32]) {
        debug_assert_eq!(left.len(), right.len());
        debug_assert_eq!(left.len(), out_left.len());
        debug_assert_eq!(right.len(), out_right.len());
        self.run(&[left, right], &mut [out_left, out_right]);
    }

    /// One function for one channel and for two, as each copy of it takes room in the X8's
    /// firmware.
    #[inline(never)]
    fn run(&mut self, inputs: &[&[f32]], outputs: &mut [&mut [f32]]) {
        let frames = inputs.first().map_or(0, |x| x.len());
        let mut start = 0;
        while start < frames {
            let end = frames.min(start + BLOCK);
            let (mut down, mut up) = ([(0.0, 0.0); BLOCK], [(0.0, 0.0); BLOCK]);
            let (down, up) = (&mut down[..end - start], &mut up[..end - start]);
            self.carrier.fill(down);
            for (cos, sin) in down.iter_mut() {
                let (pc, ps) = self.pattern[self.next];
                (*cos, *sin) = (*cos * pc - *sin * ps, *cos * ps + *sin * pc);
                self.next = if self.next + 1 == P { 0 } else { self.next + 1 };
                do_not_unroll();
            }
            self.shift.fill(up);
            for ((input, output), state) in inputs.iter().zip(outputs.iter_mut()).zip(&mut self.state) {
                run_channel(&self.sections, state, down, up, &input[start..end], &mut output[start..end]);
            }
            start = end;
        }
    }
}

/// Mix down, filter and mix up one channel. The state is in registers for the whole loop.
#[inline(never)]
fn run_channel(
    sections: &[Section; SECTIONS.len()],
    state: &mut ChannelState,
    down: &[(f32, f32)],
    up: &[(f32, f32)],
    input: &[f32],
    output: &mut [f32],
) {
    let mut z = *state;
    for (((y, &x), down), up) in output.iter_mut().zip(input).zip(down).zip(up) {
        let (mut re, mut im) = (x * down.0, x * down.1);
        for (section, [r1, r2, i1, i2]) in sections.iter().zip(&mut z) {
            // Transposed direct form II.
            let (yr, yi) = (re + *r1, im + *i1);
            *r1 = (re + re) - section.a1 * yr + *r2;
            *i1 = (im + im) - section.a1 * yi + *i2;
            *r2 = re - section.a2 * yr;
            *i2 = im - section.a2 * yi;
            (re, im) = (yr, yi);
        }
        // The carriers are cos - j sin, so `im` is minus the imaginary part.
        *y = re * up.0 + im * up.1;
    }
    *state = z;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heterodyne::{DEFAULT_COMB_SPACING_HZ, HetComb, Heterodyne};
    use crate::test_util::{noise, rms, run_blocks, sine, tone_power, zero_crossing_freq};
    use std::vec::Vec;

    const FS: f32 = 192_000.0;
    type Comb = SidebandComb<24>;

    /// The steady output for a tone at `hz` with amplitude 1, as (frequency, amplitude) of every
    /// multiple of 250 Hz up to 20 kHz. The tones, the carriers and the shift in these tests are
    /// all at multiples of 250 Hz, so the output has nothing in between.
    fn notes(hz: f32, mut process: impl FnMut(&[f32], &mut [f32])) -> Vec<(f32, f32)> {
        let y = run_blocks(&sine(FS, hz, 1.0, 19_200), 256, &mut process);
        let tail = &y[y.len() - 7_680..];
        let mean = tail.iter().sum::<f32>() / tail.len() as f32;
        let mut notes = std::vec![(0.0, mean.abs())];
        for k in 1..=80 {
            let f = k as f32 * 250.0;
            notes.push((f, (2.0 * tone_power(tail, FS, f)).sqrt()));
        }
        notes
    }

    fn db(amplitude: f32) -> f32 {
        20.0 * amplitude.max(1e-9).log10()
    }

    /// The level of the notes from `low` to `high` Hz together, in dB against the input.
    fn level(notes: &[(f32, f32)], low: f32, high: f32) -> f32 {
        let in_range = notes.iter().filter(|(f, _)| (low..=high).contains(f));
        db(in_range.map(|(_, a)| a * a).sum::<f32>().sqrt())
    }

    fn comb_notes(lowest: f32, hz: f32) -> Vec<(f32, f32)> {
        let mut comb = Comb::new(FS, lowest);
        notes(hz, |x, y| comb.process(x, y))
    }

    /// Where a call at `hz` comes out.
    fn heard_at(lowest: f32, hz: f32) -> f32 {
        LOWEST_OUTPUT_HZ + (hz - lowest).rem_euclid(BAND_HZ)
    }

    /// Every 0.25 kHz from 17 to 79 kHz.
    fn test_tones() -> impl Iterator<Item = f32> {
        (0..=248).map(|step| 17_000.0 + step as f32 * 250.0)
    }

    /// With the first carrier at 15 kHz, the lowest band starts at 16.5 kHz. The other two are
    /// choices of the X8's Lowest bat call.
    #[test]
    fn there_are_no_dead_spots_from_17_to_79_khz() {
        for lowest in [16_500.0, 14_000.0, 16_000.0] {
            let middle = level(&comb_notes(lowest, lowest + 12_000.0), 1_000.0, 12_000.0);
            assert!(middle.abs() < 0.15, "{middle} dB in the middle of a band");
            let (mut quietest, mut loudest, mut below_1khz) = (f32::MAX, f32::MIN, f32::MIN);
            for hz in test_tones() {
                let notes = comb_notes(lowest, hz);
                let heard = level(&notes, 1_000.0, 12_000.0) - middle;
                quietest = quietest.min(heard);
                loudest = loudest.max(heard);
                below_1khz = below_1khz.max(level(&notes, 0.0, 999.0));
            }
            std::println!(
                "bands from {lowest} Hz: output from 1 to 12 kHz is {quietest:.1} to {loudest:+.1} dB, \
                 output below 1 kHz at most {below_1khz:.1} dB"
            );
            assert!(quietest > -3.2 && loudest < 0.2, "{quietest} to {loudest} dB");
            assert!(below_1khz < -20.0, "{below_1khz} dB below 1 kHz");
        }
    }

    /// The same measurement on the comb of `heterodyne`, to check that it finds dead spots.
    #[test]
    fn the_two_sided_comb_has_dead_spots() {
        let (mut dead, mut tones, mut below_1khz) = (0, 0, f32::MIN);
        for hz in test_tones() {
            let mut comb: HetComb<3> = HetComb::new(FS, 25_000.0, DEFAULT_COMB_SPACING_HZ, 3);
            comb.set_gain(3.0);
            let notes = notes(hz, |x, y| comb.process(x, y));
            dead += (level(&notes, 1_000.0, 12_000.0) < -6.0) as u32;
            tones += 1;
            below_1khz = below_1khz.max(level(&notes, 0.0, 999.0));
        }
        std::println!("{dead} of {tones} tones are over 6 dB down, output below 1 kHz is up to {below_1khz:.1} dB");
        assert!(dead > 40 && below_1khz > -1.0);
    }

    /// The second note of a tone, from the band next to its own, against the first.
    #[test]
    fn the_second_note_is_faint_away_from_the_band_edges() {
        let lowest = 16_000.0;
        let second = |hz: f32| {
            let notes = comb_notes(lowest, hz);
            let first_hz = heard_at(lowest, hz);
            let of = |wanted: &dyn Fn(f32) -> bool| {
                notes.iter().filter(|(f, _)| wanted(*f)).map(|(_, a)| *a).fold(0.0, f32::max)
            };
            db(of(&|f| f != first_hz)) - db(of(&|f| f == first_hz))
        };
        let edge = 48_000.0;
        for (from_edge, at_most) in [(0.0, 0.1), (250.0, -9.0), (500.0, -15.0), (1_000.0, -23.0), (2_000.0, -35.0)] {
            let (below, above) = (second(edge - from_edge), second(edge + from_edge));
            std::println!(
                "{from_edge} Hz from a band edge: second note {below:.1} dB below it, {above:.1} dB above it"
            );
            assert!(below < at_most && above < at_most, "{from_edge} Hz: {below} and {above} dB");
        }
        // Over the whole range, how much of it has a second note that is less than 20 dB down.
        let close = test_tones().filter(|&hz| second(hz) > -20.0).count();
        std::println!("{close} of {} tones have a second note less than 20 dB below the first", test_tones().count());
        assert!(close * 5 < test_tones().count());
    }

    /// With white noise at the input and all gains set so that a call comes out at its input level.
    #[test]
    fn noise_against_the_tuned_heterodyne_and_the_two_sided_comb() {
        let x = noise(0.3, 384_000, 11);
        let mut comb = Comb::new(FS, 16_000.0);
        let mut het = Heterodyne::new(FS, 45_000.0);
        let mut old: HetComb<3> = HetComb::new(FS, 25_000.0, DEFAULT_COMB_SPACING_HZ, 3);
        old.set_gain(3.0);
        let comb = run_blocks(&x, 256, |i, o| comb.process(i, o));
        let het = run_blocks(&x, 256, |i, o| het.process(i, o));
        let old = run_blocks(&x, 256, |i, o| old.process(i, o));
        let against_het = db(rms(&comb) / rms(&het));
        let against_old = db(rms(&comb) / rms(&old));
        std::println!("noise: {against_het:+.1} dB against HET, {against_old:+.1} dB against the two-sided comb");
        // 10 bands of 8 kHz against 2 sides of 15 kHz: 4.3 dB.
        assert!((against_het - 4.3).abs() < 0.5, "{against_het} dB");
        assert!(against_old.abs() < 1.0, "{against_old} dB");
    }

    #[test]
    fn a_call_is_moved_down_and_a_rising_call_rises() {
        for (hz, heard) in [(20_000.0, 5_500.0), (21_000.0, 6_500.0), (45_000.0, 6_500.0), (90_000.0, 3_500.0)] {
            let mut comb = Comb::new(FS, 16_000.0);
            let y = run_blocks(&sine(FS, hz, 0.5, 38_400), 256, |i, o| comb.process(i, o));
            let f = zero_crossing_freq(&y[9_600..], FS);
            assert!((f - heard).abs() < 20.0, "{hz} Hz comes out at {f} Hz");
            let amplitude = rms(&y[9_600..]) * core::f32::consts::SQRT_2;
            assert!((amplitude - 0.5).abs() < 0.02, "{hz} Hz comes out at amplitude {amplitude}");
        }
    }

    /// On the X8 the lowest band starts at 14 to 25 kHz. Audible sound below it, the comb's own
    /// output on a speaker included, stays out.
    #[test]
    fn audible_sound_is_kept_out() {
        let loudest =
            (1..=40).map(|k| k as f32 * 250.0).map(|hz| (hz, level(&comb_notes(14_000.0, hz), 0.0, 20_000.0)));
        let (hz, loudest) = loudest.max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        std::println!("input from 0.25 to 10 kHz comes out at most at {loudest:.1} dB, for {hz} Hz");
        assert!(loudest < -50.0, "{loudest} dB for {hz} Hz");
    }

    #[test]
    fn bands_cover_the_range_from_the_lowest_frequency() {
        let mut comb = Comb::new(FS, 16_000.0);
        assert_eq!((comb.bands(), comb.highest(), comb.band_hz()), (10, 96_000.0, 8_000.0));
        comb.set_lowest(25_000.0);
        assert_eq!((comb.bands(), comb.lowest(), comb.highest()), (8, 25_000.0, 89_000.0));
        // Moved, it is the same as a new one.
        let x = sine(FS, 50_000.0, 0.5, 19_200);
        let moved = run_blocks(&x, 256, |i, o| comb.process(i, o));
        let mut new = Comb::new(FS, 25_000.0);
        assert_eq!(moved, run_blocks(&x, 256, |i, o| new.process(i, o)));
    }

    /// 250 kHz recordings: the bands are 8,065 Hz wide, so that the pattern repeats in 31 samples.
    #[test]
    fn it_works_at_another_sample_rate() {
        let fs = 250_000.0;
        let mut comb: SidebandComb<31> = SidebandComb::new(fs, 16_000.0);
        assert_eq!(comb.bands(), 13);
        let band = comb.band_hz();
        let y = run_blocks(&sine(fs, 16_000.0 + 12.25 * band, 0.5, 50_000), 256, |i, o| comb.process(i, o));
        let f = zero_crossing_freq(&y[12_500..], fs);
        assert!((f - (LOWEST_OUTPUT_HZ + 0.25 * band)).abs() < 20.0, "output at {f} Hz");
        assert!((rms(&y[12_500..]) * core::f32::consts::SQRT_2 - 0.5).abs() < 0.02);
    }

    #[test]
    fn the_start_phases_keep_the_sum_of_the_carriers_low() {
        for lowest in [14_000.0, 18_000.0, 25_000.0] {
            let comb = Comb::new(FS, lowest);
            let peak = comb.pattern.iter().map(|(c, s)| c.hypot(*s) / comb.gain).fold(0.0, f32::max);
            let wanted = (comb.bands() as f32).sqrt();
            std::println!("{} bands: the carriers add up to at most {peak:.2}", comb.bands());
            assert!(peak < 1.5 * wanted, "{peak} for {} bands", comb.bands());
        }
    }

    /// The filters and mixers in f64, with the f32 oscillators. The oscillators' own rounding is
    /// left out, because all it does here is to change a frequency by about a thousandth of 1 Hz.
    #[test]
    fn f32_rounding_is_far_below_the_sound() {
        use core::f64::consts::{PI, TAU};
        let x = noise(0.3, 96_000, 5);
        let mut comb = Comb::new(FS, 16_000.0);
        let (mut carrier, mut shift) = (comb.carrier.clone(), comb.shift.clone());
        let got = run_blocks(&x, 256, |i, o| comb.process(i, o));

        let sections = SECTIONS.map(|(f, q)| {
            let w = TAU * f as f64 * 4_000.0 / FS as f64;
            let alpha = w.sin() / (2.0 * q as f64);
            let a0 = 1.0 + alpha;
            ((1.0 - w.cos()) / 2.0 / a0, -2.0 * w.cos() / a0, (1.0 - alpha) / a0)
        });
        let mut state = [[[0.0f64; 2]; 2]; 3];
        let (mut error, mut sound) = (0.0f64, 0.0f64);
        for (n, &x) in x.iter().enumerate() {
            let (c, s) = carrier.tick();
            let (c, s) = (c as f64, s as f64);
            // The design's sum over the bands, written out.
            let mut z = [0.0f64; 2];
            for k in 0..10 {
                let phase = TAU * (k * n) as f64 / 24.0 + PI * (k * k) as f64 / 10.0;
                z[0] += x as f64 * (c * phase.cos() - s * phase.sin());
                z[1] -= x as f64 * (c * phase.sin() + s * phase.cos());
            }
            for ((b0, a1, a2), state) in sections.iter().zip(&mut state) {
                for (v, s) in z.iter_mut().zip(state) {
                    let y = b0 * *v + s[0];
                    s[0] = 2.0 * b0 * *v - a1 * y + s[1];
                    s[1] = b0 * *v - a2 * y;
                    *v = y;
                }
            }
            let (c, s) = shift.tick();
            let want = 2.0 * (z[0] * c as f64 - z[1] * s as f64);
            error += (got[n] as f64 - want).powi(2);
            sound += want * want;
        }
        let error_db = 10.0 * (error / sound).log10();
        std::println!("f32 against f64: {error_db:.1} dB");
        assert!(error_db < -90.0, "{error_db} dB");
    }

    #[test]
    fn block_size_does_not_change_the_output() {
        let x = noise(0.3, 10_000, 3);
        let (mut a, mut b) = (Comb::new(FS, 16_000.0), Comb::new(FS, 16_000.0));
        assert_eq!(run_blocks(&x, 10_000, |i, o| a.process(i, o)), run_blocks(&x, 37, |i, o| b.process(i, o)));
    }

    fn stereo(comb: &mut Comb, x: &[f32], y: &[f32]) -> (Vec<f32>, Vec<f32>) {
        let (mut l, mut r) = (std::vec![0.0; x.len()], std::vec![0.0; x.len()]);
        for (((a, b), ol), or) in x.chunks(256).zip(y.chunks(256)).zip(l.chunks_mut(256)).zip(r.chunks_mut(256)) {
            comb.process_stereo(a, b, ol, or);
        }
        (l, r)
    }

    #[test]
    fn each_channel_is_the_same_as_the_mono_path_on_its_own() {
        let (x, y) = (noise(0.3, 10_000, 3), noise(0.3, 10_000, 4));
        let (l, r) = stereo(&mut Comb::new(FS, 16_000.0), &x, &y);
        let mut mono = Comb::new(FS, 16_000.0);
        assert_eq!(l, run_blocks(&x, 256, |i, o| mono.process(i, o)));
        let mut mono = Comb::new(FS, 16_000.0);
        assert_eq!(r, run_blocks(&y, 256, |i, o| mono.process(i, o)));
        // A silent channel stays exactly silent.
        let (_, r) = stereo(&mut Comb::new(FS, 16_000.0), &x, &std::vec![0.0; x.len()]);
        assert!(r.iter().all(|&v| v == 0.0));
    }

    #[test]
    fn reset_clears_both_channels_and_copying_the_filter_carries_on_from_mono() {
        let x = noise(0.3, 4_001, 3);
        let mut comb = Comb::new(FS, 16_000.0);
        let first = stereo(&mut comb, &x, &x);
        comb.reset();
        assert_eq!(stereo(&mut comb, &x, &x), first);

        let mut y = std::vec![0.0; x.len()];
        let mut comb = Comb::new(FS, 16_000.0);
        comb.process(&x, &mut y);
        let mut mono = comb.clone();
        comb.copy_filter_to_second_channel();
        let (l, r) = stereo(&mut comb, &x, &x);
        assert_eq!(l, r);
        assert_eq!(l, run_blocks(&x, 256, |i, o| mono.process(i, o)));
    }
}
