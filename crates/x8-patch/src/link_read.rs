//! What a phone may read of the X8's memory over Bluetooth (docs/BLUETOOTH.md, "0x424A, get:
//! memory"). A read outside these ranges could stop task 1, so every request is checked.

use core::ops::Range;

/// The most bytes in one reply.
pub const MOST_BYTES: usize = 200;

/// ITCM without its first word (a pointer to it would be null), DTCM and SDRAM, which the processor
/// can read at any time.
const MEMORY: [Range<usize>; 3] = [4..0x4_8000, 0x2000_0000..0x2003_8000, 0x8000_0000..0x8800_0000];

/// The bytes to send for a request: whole words, and 0 for a request that is refused. `log` is the
/// CPU test's text, which any connected phone may read. The rest of memory is for a phone that
/// has unlocked the link with the remote code (`unlocked`), since it includes that code.
pub fn allowed(address: usize, bytes: usize, log: Range<usize>, unlocked: bool) -> usize {
    let bytes = bytes.min(MOST_BYTES) & !3;
    let inside = |range: &Range<usize>| range.contains(&address) && bytes <= range.end - address;
    if address.is_multiple_of(4) && (inside(&log) || unlocked && MEMORY.iter().any(inside)) { bytes } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: Range<usize> = 0x87ef_b000..0x87ef_f000;

    #[test]
    fn the_log_is_open_and_the_rest_needs_the_code() {
        assert_eq!(allowed(LOG.start, 200, LOG, false), 200);
        assert_eq!(allowed(LOG.end - 200, 200, LOG, false), 200);
        for (address, bytes) in [(LOG.start - 4, 8), (LOG.end - 4, 8), (LOG.end, 4), (0x8183_0000, 4), (0x2000_0000, 4)]
        {
            assert_eq!(allowed(address, bytes, LOG, false), 0);
            assert_eq!(allowed(address, bytes, LOG, true), bytes);
        }
    }

    #[test]
    fn nothing_outside_memory_is_read() {
        for address in
            [0x4_8000, 0x1fff_fffc, 0x2003_8000, 0x4000_0000, 0x7fff_fffc, 0x8800_0000, 0xe000_e000, usize::MAX]
        {
            assert_eq!(allowed(address, 4, LOG, true), 0);
        }
        // The last words of each range, and one word more.
        for end in [0x4_8000, 0x2003_8000, 0x8800_0000] {
            assert_eq!(allowed(end - 8, 8, LOG, true), 8);
            assert_eq!(allowed(end - 8, 12, LOG, true), 0);
        }
    }

    #[test]
    fn a_read_is_whole_words_and_at_most_200_bytes() {
        assert_eq!(allowed(0x8000_0000, 1000, LOG, true), MOST_BYTES);
        assert_eq!(allowed(0x8000_0000, 7, LOG, true), 4);
        assert_eq!(allowed(0x8000_0002, 4, LOG, true), 0);
    }
}
