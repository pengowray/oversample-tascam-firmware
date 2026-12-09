//! How long the stock PRE REC ring can be for a bat take (docs/HOMEBREW.md, "A longer PRE REC").
//!
//! At 176.4 and 192 kHz the stock ring is 396,288 frames a track (2.064 s at 192 kHz). The rings
//! of all tracks share one area of 19,021,824 bytes, and track N's ring is slot N of it: slot
//! bytes times N from the area's start. So the ring can be longer when the highest track being
//! recorded is low: the slots up to that track must fit in the area.

/// Bytes of the stock pre-record area, 0x822F3AD8 to 0x83517AD8.
pub const AREA_BYTES: u32 = 19_021_824;
/// Frames in the stock ring at 176.4 and 192 kHz.
pub const NORMAL_FRAMES: u32 = 396_288;
/// The longest ring the patch sets, as a multiple of the stock one: 8.256 s at 192 kHz, which is
/// also the length of the stock main ring that holds the live sound while this one is written
/// to the card.
pub const MOST: u32 = 4;
/// The bits of the stock file mask for set A: mono tracks 1 to 8, then stereo pairs 1 to 4. The
/// other bits are set B, which DUAL REC uses.
const SET_A: u32 = 0x000f_00ff;

/// How many times the stock length the ring can be, for a file mask and the bytes in a sample
/// (3 for 24-bit, 4 for float). 1, the stock length, for a mask the patch does not lengthen.
pub fn multiple(mask: u32, bytes_per_sample: u32) -> u32 {
    if mask & SET_A == 0 || mask & !SET_A != 0 || !(2..=4).contains(&bytes_per_sample) {
        return 1;
    }
    (AREA_BYTES / (slots(mask) * NORMAL_FRAMES * bytes_per_sample)).clamp(1, MOST)
}

/// The slots up to the highest one a set A mask uses. Stereo pair p covers mono slots 2p and
/// 2p + 1.
fn slots(mask: u32) -> u32 {
    let top = |bits: u32| 32 - bits.leading_zeros();
    top(mask & 0xff).max(2 * top(mask >> 16 & 0xf))
}

/// Whether a ring of `frames` fits for this mask: for a ring the patch made longer earlier, which
/// is armed again when a take pauses.
pub fn fits(mask: u32, bytes_per_sample: u32, frames: u32) -> bool {
    mask & !SET_A == 0 && slots(mask) as u64 * frames as u64 * bytes_per_sample as u64 <= AREA_BYTES as u64
}

/// How many files a take with this mask has: one for each bit.
pub fn files(mask: u32) -> u32 {
    (mask & SET_A).count_ones()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slots_up_to_the_highest_track_fit_in_the_area() {
        // Inputs 3 and 4, float: 3 times, which fills the area exactly.
        assert_eq!(multiple(0b1100, 4), 3);
        assert_eq!(4 * 3 * NORMAL_FRAMES * 4, AREA_BYTES);
        // Inputs 3 and 4, 24-bit, and inputs 1 and 2 in either: the most.
        assert_eq!(multiple(0b1100, 3), 4);
        assert_eq!(multiple(0b0011, 4), 4);
        assert_eq!(multiple(0b0011, 3), 4);
        // Input 3 alone in float.
        assert_eq!(multiple(0b0100, 4), 4);
        // Inputs 5 and 6.
        assert_eq!(multiple(0b11_0000, 4), 2);
        // Stereo pair 2 is inputs 3 and 4.
        assert_eq!(multiple(1 << 17, 4), 3);
        assert_eq!(multiple(1 << 16, 4), 4);
        for (mask, bytes) in [(0b1100u32, 4u32), (0b0011, 4), (0b1100, 3), (1 << 17, 4), (0b11_0000, 3), (0xff, 4)] {
            let m = multiple(mask, bytes);
            let slots = (32 - (mask & 0xff).leading_zeros()).max(2 * (32 - (mask >> 16 & 0xf).leading_zeros()));
            assert!(slots * m * NORMAL_FRAMES * bytes <= AREA_BYTES, "{mask:#x} {bytes}");
        }
    }

    #[test]
    fn the_mix_file_set_b_and_odd_sample_sizes_keep_the_stock_length() {
        // The MIX is track 7 or stereo pair 4.
        assert_eq!(multiple(0b0100_1100, 4), 1);
        assert_eq!(multiple(1 << 19 | 0b1100, 4), 1);
        // Set B.
        assert_eq!(multiple(0b1100 | 1 << 8, 4), 1);
        assert_eq!(multiple(0b1100 | 1 << 20, 4), 1);
        assert_eq!(multiple(0, 4), 1);
        assert_eq!(multiple(0b1100, 0), 1);
        assert_eq!(multiple(0b1100, 8), 1);
    }

    #[test]
    fn a_long_ring_fits_only_the_masks_it_was_made_for() {
        assert!(fits(0b1100, 4, 3 * NORMAL_FRAMES));
        assert!(!fits(0b1100, 4, 4 * NORMAL_FRAMES));
        assert!(!fits(0b0100_1100, 4, 3 * NORMAL_FRAMES));
        assert!(!fits(0b1100 | 1 << 8, 4, 3 * NORMAL_FRAMES));
        assert!(fits(0xff, 4, NORMAL_FRAMES));
    }

    #[test]
    fn a_file_for_each_track_or_pair() {
        assert_eq!(files(0b1100), 2);
        assert_eq!(files(1 << 17), 1);
        assert_eq!(files(0), 0);
    }
}
