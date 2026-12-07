//! The sizes of the two rings between the audio interrupt and the bat app, when the app skips its
//! analysis, and how the output ring stores a frame. No firmware addresses, so the host tests can
//! run it. The rings themselves are `spare::IN_RING` and `state::OUT_RING`.
//!
//! The interrupt puts the inputs in the input ring and plays the output ring. The DSP task moves
//! sound from one to the other. While it is held up, the input ring fills and the output ring
//! empties, so each has to cover the longest hold-up. While the headphones play, the frames in the
//! two rings together stay constant, and that total is how far the headphones lag behind the mics.

/// Frames in the input ring: 80 ms at 192 kHz.
pub const IN_FRAMES: u32 = 15_360;
/// Frames in the output ring: 85 ms at 192 kHz.
pub const OUT_FRAMES: u32 = 16_384;
/// Output frames buffered before the headphones start playing the bat app's output (64 ms at
/// 192 kHz), so a hold-up of the DSP task does not run the output dry. It was 8,192 (43 ms) until
/// B308. Recording 6 tracks ran the output dry about once every 40 to 60 s.
pub const PRIME_FRAMES: u32 = 12_288;

/// The analysis is skipped when either ring is this close to failing (16 ms): the input ring to
/// being full, or the output ring to running dry.
const MARGIN_FRAMES: u32 = 3_072;
/// Once skipping, the waiting input has to fall this much further before the analysis runs again,
/// so one episode is not followed at once by another. Each restart of the analysis costs a window
/// of 512 samples with no column.
const RESUME_BELOW_BY: u32 = 3_072;
/// With this much input waiting or less (26.7 ms) the analysis is never skipped. Drawing a frame
/// while recording takes about 13 ms, in which about 2,500 frames arrive, so a task that is keeping
/// up sees about that many waiting.
pub const NEVER_SKIP_BELOW: u32 = 5_120;

/// Whether the app should skip its analysis, which is most of its work, to catch up. The headphones
/// then stay continuous, at the cost of grey columns on the waterfall.
///
/// `skipping` is the answer last time, and `waiting` the frames in the input ring. `queued` is the
/// frames in the output ring while it plays, or None while it is silent (muted, or not started
/// yet), when only the input ring matters.
pub fn skips_analysis(skipping: bool, waiting: u32, queued: Option<u32>) -> bool {
    // The most that can be waiting before one of the rings fails.
    let most = queued.map_or(IN_FRAMES, |queued| waiting.saturating_add(queued).min(IN_FRAMES));
    let off = most.saturating_sub(MARGIN_FRAMES).max(NEVER_SKIP_BELOW);
    if waiting > off {
        true
    } else if waiting < off - RESUME_BELOW_BY {
        false
    } else {
        skipping
    }
}

/// The output is limited to this before it is stored (-6 dBFS at the stock headphone gain).
pub const OUTPUT_CEILING: f32 = 0.5;
const STEPS: f32 = 32_767.0;

/// A frame of output as the ring stores it: two 16-bit samples, left in the low half, with
/// OUTPUT_CEILING at full scale. 16 bits put the rounding noise about 98 dB below the ceiling.
#[inline(always)]
pub fn pack(left: f32, right: f32) -> u32 {
    let sample = |x: f32| {
        // Rounds to the nearest step; `as` truncates, and makes NaN 0.
        let steps = x.clamp(-OUTPUT_CEILING, OUTPUT_CEILING) * (STEPS / OUTPUT_CEILING);
        (steps + if steps < 0.0 { -0.5 } else { 0.5 }) as i32 as u16 as u32
    };
    sample(left) | sample(right) << 16
}

/// The frame `pack` stored, left then right.
#[inline(always)]
pub fn unpack(frame: u32) -> (f32, f32) {
    let sample = |half: u32| half as u16 as i16 as f32 * (OUTPUT_CEILING / STEPS);
    (sample(frame), sample(frame >> 16))
}

/// The shortest hold-up each count of `HOLD_UPS` in state.rs is for, in ms.
pub const HOLD_UP_MS: [u32; 5] = [20, 30, 45, 60, 80];

/// How many of HOLD_UP_MS a gap between two looks at the input ring reaches. `blocks` is the gap in
/// audio blocks, of which there are `per_second`.
pub fn hold_up_steps(blocks: u32, per_second: u32) -> usize {
    HOLD_UP_MS.iter().filter(|&&ms| blocks as u64 * 1_000 >= ms as u64 * per_second as u64).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At the 64 ms the output is primed with: off when the headphones have 16 ms left.
    #[test]
    fn skips_when_the_headphones_are_about_to_run_dry() {
        let at = |skipping, waiting| skips_analysis(skipping, waiting, Some(PRIME_FRAMES - waiting));
        assert!(!at(false, 0));
        assert!(!at(false, 9_216));
        assert!(at(false, 9_217));
        assert!(at(true, 6_144));
        assert!(!at(true, 6_143));
    }

    #[test]
    fn only_the_input_ring_matters_while_silent() {
        assert!(!skips_analysis(false, 12_288, None));
        assert!(skips_analysis(false, 12_289, None));
        assert!(skips_analysis(true, 9_216, None));
        assert!(!skips_analysis(true, 9_215, None));
    }

    /// Input that did not fit lowers the total, and the analysis must still start again.
    #[test]
    fn a_small_total_never_stops_the_analysis_for_good() {
        for held in (0..=IN_FRAMES + OUT_FRAMES).step_by(64) {
            assert!(!skips_analysis(true, 0, Some(held)));
            assert!(!skips_analysis(false, NEVER_SKIP_BELOW.min(held), Some(held.saturating_sub(NEVER_SKIP_BELOW))));
        }
    }

    /// A full input ring skips, whatever the output ring has.
    #[test]
    fn a_full_input_ring_always_skips() {
        for queued in (0..=OUT_FRAMES).step_by(64) {
            assert!(skips_analysis(false, IN_FRAMES, Some(queued)));
        }
    }

    #[test]
    fn frames_come_back_within_half_a_step() {
        let half = 0.5 * OUTPUT_CEILING / STEPS;
        for i in -1_000..=1_000 {
            let x = i as f32 * OUTPUT_CEILING / 1_000.0;
            let (left, right) = unpack(pack(x, -x));
            assert!((left - x).abs() <= half * 1.02 && (right + x).abs() <= half * 1.02, "{x}");
        }
        assert_eq!(pack(0.0, 0.0), 0);
        assert_eq!(unpack(pack(3.0, -3.0)), (OUTPUT_CEILING, -OUTPUT_CEILING));
        assert_eq!(unpack(pack(f32::NAN, f32::NAN)), (0.0, 0.0));
    }

    #[test]
    fn counts_hold_ups_by_length() {
        assert_eq!(hold_up_steps(959, 48_000), 0);
        assert_eq!(hold_up_steps(960, 48_000), 1);
        assert_eq!(hold_up_steps(2_160, 48_000), 3);
        assert_eq!(hold_up_steps(48_000, 48_000), 5);
    }
}
