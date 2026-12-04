//! The numbers behind the two options that change when the stock firmware moves an input between
//! its high-gain path (A) and its low-gain path (B) (docs/HARDWARE.md, "32-bit float and the two
//! gain paths"; docs/HOMEBREW.md, "Switching between the gain paths"). This part has no firmware
//! addresses, so the host tests can run it.
//!
//! The stock merge keeps an envelope of abs(B) for each input. It takes any louder sample at once
//! and falls by `env = r * abs(B) + (1 - r) * env` otherwise. The input fades to B when the
//! envelope rises through thr0 (-3 dBFS on A's scale) and back to A when it falls through thr1
//! (-9 dBFS). `FUN_000173c8` sets r = 2 / (1 + 2 fs T / ln 10) with T = 0.3 s: a fall of 20 dB in
//! 0.3 s if the envelope were updated every sample. It is updated once per input block (4 frames
//! at 176.4 and 192 kHz, 2 at the lower rates), so the stock fall is 20 dB in 1.2 s at 192 kHz and
//! in 0.6 s at 96 kHz and below.

use core::f32::consts::LN_10;

/// The stock release's time constant: 20 dB in this many seconds of updates, if there were one
/// update per sample (the float at ITCM 0x17780).
pub const STOCK_SECONDS_PER_20_DB: f32 = 0.3;

/// With the faster return to high gain: 20 dB in this many seconds of real time, at every rate.
/// 4 times the stock speed at 176.4 and 192 kHz, twice at the lower rates. With 6 dB between the
/// two switching levels the envelope needs 90 ms to fall from one to the other, so a steady 20 Hz
/// tone (peaks 25 ms apart) still keeps the input on the low-gain path.
pub const FAST_SECONDS_PER_20_DB: f32 = 0.3;

/// With the later switch to low gain: both switching levels move up by this much, to -1 dBFS and
/// -7 dBFS. The 6 dB between them stays.
pub const LATER_DB: f32 = 2.0;
/// 10^(LATER_DB / 20): the patch multiplies the stock levels by it, since the hook runs before
/// ITCM holds libm.
pub const LATER_FACTOR: f32 = 1.258_925_4;

/// Frames in each input block, so envelope updates per frame, for the stock rate class (0 for
/// 44.1 and 48 kHz, 1 for 88.2 and 96, 2 for 176.4 and 192).
pub fn frames_per_block(rate_class: u8) -> u32 {
    if rate_class == 2 { 4 } else { 2 }
}

/// The release coefficient r for `updates_per_s` envelope updates a second and a fall of 20 dB
/// in `seconds`, by the stock formula.
pub fn release(updates_per_s: f32, seconds: f32) -> f32 {
    2.0 / (1.0 + 2.0 * updates_per_s * seconds / LN_10)
}

/// What `FUN_000173c8` writes at sample rate `rate` (Hz).
pub fn stock_release(rate: u32) -> f32 {
    release(rate as f32, STOCK_SECONDS_PER_20_DB)
}

/// The faster return's coefficient: 20 dB in [`FAST_SECONDS_PER_20_DB`] of real time, allowing for
/// the one update per block.
pub fn fast_release(rate: u32, rate_class: u8) -> f32 {
    release(rate as f32 / frames_per_block(rate_class) as f32, FAST_SECONDS_PER_20_DB)
}

/// How fast the level that the return to high gain is decided on falls, in dB per second of real
/// time, as a take's GUANO metadata gives it: with the faster return, 20 dB in
/// [`FAST_SECONDS_PER_20_DB`] at every rate; stock, 20 dB in [`STOCK_SECONDS_PER_20_DB`] for each
/// frame of an input block. Text, so the patch formats no numbers for it.
pub fn release_text(faster: bool, sample_rate: u32) -> &'static str {
    if faster {
        "66.7 dB/s"
    } else if sample_rate >= 176_400 {
        "16.7 dB/s"
    } else {
        "33.3 dB/s"
    }
}

/// Switching levels as the stock code writes them: B's envelope level to fade to B at, and to
/// fade back to A at. Anything else (never written, or written by code not yet read) is left
/// alone.
pub fn stock_levels_valid(to_b: f32, to_a: f32) -> bool {
    0.0 < to_a && to_a < to_b && to_b < 1.0
}

/// The later switch's levels, from the stock ones, or None if they would reach A's full scale.
pub fn later_levels(to_b: f32, to_a: f32) -> Option<(f32, f32)> {
    let (b, a) = (to_b * LATER_FACTOR, to_a * LATER_FACTOR);
    (stock_levels_valid(to_b, to_a) && b < 1.0).then_some((b, a))
}

/// Where an input moves to its low-gain path, in dBFS of the file, from the merge's own level
/// (`to_b`, on the low-gain path's scale) and its make-up gain: -3 on a stock X8, -1 with the
/// later switch. `None` when the values are not ones the stock code writes.
pub fn low_gain_from_db(to_b: f32, makeup: f32) -> Option<f32> {
    let level = to_b * makeup;
    (to_b > 0.0 && makeup >= 1.0 && level < 1.0).then(|| db(level))
}

/// For each of the two meters, whether an input it shows is on its low-gain path: `fades` are
/// the stock crossfade positions k of channels 0 to 5, and `watched` has a bit for each channel
/// a meter shows (the first meter in the low byte). k is above 0 from the start of the 10 ms fade
/// to the low-gain path to the end of the fade back, so both fades count as low gain: the
/// low-gain path's noise is in the sound for all of that time.
#[inline(always)]
pub fn meters_on_low_gain(fades: &[f32; 6], watched: u16) -> [bool; 2] {
    let mut low = 0u16;
    for (channel, &k) in fades.iter().enumerate() {
        if k > 0.0 {
            low |= 0x101 << channel;
        }
    }
    let low = low & watched;
    [low & 0xff != 0, low >> 8 != 0]
}

/// 20 log10(x) for a normal x above 0, within 0.001 dB. libm's log10f is inlined wherever it is
/// called, about 300 bytes each time, and the patch region has little room.
#[inline(never)]
pub fn db(x: f32) -> f32 {
    let bits = x.to_bits();
    let exponent = ((bits >> 23) & 0xff) as i32 - 127;
    // x = m * 2^exponent with m from 1 to 2, and ln m = 2 atanh(z) with z = (m - 1) / (m + 1),
    // at most 1/3: four terms of the series leave an error under 2e-5.
    let m = f32::from_bits(bits & 0x007f_ffff | 0x3f80_0000);
    let z = (m - 1.0) / (m + 1.0);
    let z2 = z * z;
    let ln_m = 2.0 * z * (1.0 + z2 * (1.0 / 3.0 + z2 * (1.0 / 5.0 + z2 / 7.0)));
    (exponent as f32 * core::f32::consts::LN_2 + ln_m) * (20.0 / LN_10)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (rate, rate class) for the six stock rates.
    const RATES: [(u32, u8); 6] = [(44_100, 0), (48_000, 0), (88_200, 1), (96_000, 1), (176_400, 2), (192_000, 2)];

    fn db(x: f64) -> f64 {
        20.0 * x.log10()
    }

    /// Seconds for an envelope at 1.0 to fall by `fall_db` with no input, updated once per block
    /// as the stock audio routines do.
    fn fall_time(r: f32, rate: u32, rate_class: u8, fall_db: f64) -> f64 {
        let block_s = frames_per_block(rate_class) as f64 / rate as f64;
        let (mut env, mut t) = (1.0f64, 0.0);
        let keep = 1.0 - r as f64;
        while db(env) > -fall_db {
            env *= keep;
            t += block_s;
        }
        t
    }

    #[test]
    fn stock_release_matches_the_measured_fall() {
        for (rate, class) in RATES {
            let t = fall_time(stock_release(rate), rate, class, 20.0);
            let expected = if class == 2 { 1.2 } else { 0.6 };
            assert!((t - expected).abs() < 0.005, "{rate} Hz: {t} s");
        }
    }

    #[test]
    fn fast_release_falls_20_db_in_0_3_s_at_every_rate() {
        for (rate, class) in RATES {
            let t = fall_time(fast_release(rate, class), rate, class, 20.0);
            assert!((t - 0.3).abs() < 0.002, "{rate} Hz: {t} s");
            assert!(fast_release(rate, class) > stock_release(rate));
        }
    }

    /// A 20 Hz tone at the switching level: between its peaks (25 ms apart in abs) the envelope
    /// must stay above the level that fades back to A, 6 dB lower, so the input does not move
    /// between the paths on every cycle.
    #[test]
    fn fast_release_does_not_follow_20_hz() {
        for (rate, class) in RATES {
            let r = fast_release(rate, class) as f64;
            let frames = frames_per_block(class) as usize;
            let (to_b, to_a) = (10f64.powf(-3.0 / 20.0), 10f64.powf(-9.0 / 20.0));
            let (mut env, mut lowest_after_first_peak) = (0.0f64, f64::MAX);
            let mut n = 0usize;
            while n < rate as usize {
                let t = n as f64 / rate as f64;
                let x = (to_b * 1.01 * (2.0 * core::f64::consts::PI * 20.0 * t).sin()).abs();
                env = if x > env { x } else { r * x + (1.0 - r) * env };
                if t > 0.05 {
                    lowest_after_first_peak = lowest_after_first_peak.min(env);
                }
                n += frames;
            }
            assert!(lowest_after_first_peak > to_a, "{rate} Hz: {}", db(lowest_after_first_peak));
        }
    }

    #[test]
    fn later_levels_are_2_db_up_with_6_db_between() {
        assert!((db(LATER_FACTOR as f64) - LATER_DB as f64).abs() < 1e-5);
        assert!(LATER_DB < 3.0, "the stock margin to A's full scale is 3 dB");
        // The stock levels at LEVEL 20 (D = 10 dB), on B's own scale.
        let d = 10.0f32;
        let to_b = 10f32.powf((-3.0 - d) / 20.0);
        let to_a = 10f32.powf((-9.0 - d) / 20.0);
        let (b, a) = later_levels(to_b, to_a).unwrap();
        assert!((db((b / to_b) as f64) - 2.0).abs() < 1e-4);
        assert!((db((b / a) as f64) - 6.0).abs() < 1e-4);
        assert!((db(b as f64) + d as f64 - -1.0).abs() < 1e-4);
    }

    /// The GUANO text matches the maths it stands for.
    #[test]
    fn release_text_matches_the_fall() {
        for (rate, class) in RATES {
            for faster in [false, true] {
                let seconds = if faster {
                    FAST_SECONDS_PER_20_DB
                } else {
                    STOCK_SECONDS_PER_20_DB * frames_per_block(class) as f32
                };
                let text = std::format!("{:.1} dB/s", 20.0 / seconds);
                assert_eq!(release_text(faster, rate), text, "{rate} Hz");
            }
        }
    }

    #[test]
    fn unexpected_levels_are_left_alone() {
        assert!(later_levels(0.0, 0.0).is_none());
        assert!(later_levels(0.5, 0.6).is_none());
        assert!(later_levels(0.9, 0.3).is_none(), "0.9 x 1.26 reaches full scale");
        assert!(!stock_levels_valid(f32::NAN, 0.1));
    }

    /// The meters' red starts where the merge's level says, which is where the GUANO fields say.
    #[test]
    fn low_gain_starts_where_the_levels_say() {
        for d in [0.0f32, 10.0, 20.0, 35.0] {
            let makeup = 10f32.powf(d / 20.0);
            let (to_b, to_a) = (10f32.powf((-3.0 - d) / 20.0), 10f32.powf((-9.0 - d) / 20.0));
            let stock = low_gain_from_db(to_b, makeup).unwrap();
            assert!((stock + 3.0).abs() < 0.01, "{d}: {stock}");
            let (later, _) = later_levels(to_b, to_a).unwrap();
            let raised = low_gain_from_db(later, makeup).unwrap();
            assert!((raised + 1.0).abs() < 0.01, "{d}: {raised}");
        }
        assert_eq!(low_gain_from_db(0.0, 3.0), None);
        assert_eq!(low_gain_from_db(0.5, 0.0), None);
        assert_eq!(low_gain_from_db(0.5, 4.0), None);
    }

    #[test]
    fn db_matches_log10() {
        let mut x = 1e-6f32;
        while x < 4.0 {
            let want = 20.0 * (x as f64).log10();
            assert!((super::db(x) as f64 - want).abs() < 0.001, "{x}: {} against {want}", super::db(x));
            x *= 1.013;
        }
    }

    #[test]
    fn a_meter_shows_low_gain_from_the_first_step_of_the_fade() {
        let on_3 = 1 << 2;
        let both_mix = 0b11_1100 | 0b11_1100 << 8;
        let mut fades = [0.0f32; 6];
        assert_eq!(meters_on_low_gain(&fades, on_3), [false, false]);
        // The first step of the fade to the low-gain path, and the last before the fade back ends.
        for k in [1e-3, 0.5, 1.0, 1e-3] {
            fades[2] = k;
            assert_eq!(meters_on_low_gain(&fades, on_3 | 1 << 3 << 8), [true, false], "{k}");
            assert_eq!(meters_on_low_gain(&fades, both_mix), [true, true], "{k}");
        }
        fades[2] = 0.0;
        assert_eq!(meters_on_low_gain(&fades, both_mix), [false, false]);
        // A channel no meter shows, such as INPUT 1 or EXT IN on INPUT 5, is never shown.
        fades = [1.0, 1.0, 0.0, 0.0, 1.0, 0.0];
        assert_eq!(meters_on_low_gain(&fades, on_3 | 1 << 3 << 8), [false, false]);
    }
}
