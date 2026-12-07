//! Packs the screen's pixels for a phone (docs/BLUETOOTH.md, "0x424C, get: a picture of the
//! screen"). Most of a screen is runs of a few colours, so each run takes 1 byte, or 3 bytes for a
//! long one, and 2 more when its colour is new.
//!
//! A run's first byte has its length in the low 5 bits, or 0 for a length in 2 bytes, and its
//! colour in the high 3 bits: 0 to 6 is a place in the table of the latest colours, with the
//! latest first, and 7 is a new colour. Then come the new colour and the long length, each with
//! its low byte first. The table is empty at the start of each packet, so a packet that is lost
//! does not spoil the next one.

/// The screen's pixels, in rows from the top.
pub const PIXELS: usize = 320 * 480;
/// The most pixels read for one request. The screen's memory is uncached, and task 1 waits for it.
pub const MOST_PIXELS: usize = 32_768;
/// The most packets in the answer to one request.
pub const MOST_PACKETS: u32 = 8;
const COLOURS: usize = 7;
/// The longest run in the first byte.
const SHORT: usize = 31;
/// The most bytes a run takes.
const LONGEST: usize = 5;

/// Pack the pixels from `first` up to `end`, as many as fit in `out`. Returns the bytes written and
/// the pixels they stand for.
pub fn pack(pixel: impl Fn(usize) -> u16, first: usize, end: usize, out: &mut [u8]) -> (usize, usize) {
    let mut table = [0u16; COLOURS];
    let mut known = 0;
    let (mut at, mut used) = (first, 0);
    while at < end {
        let Some(room) = out[used..].first_chunk_mut::<LONGEST>() else { break };
        let colour = pixel(at);
        let mut run = 1;
        while at + run < end && pixel(at + run) == colour {
            run += 1;
        }
        let place = table[..known].iter().position(|&c| c == colour);
        let short = if run > SHORT { 0 } else { run as u8 };
        room[0] = (place.unwrap_or(COLOURS) as u8) << 5 | short;
        let mut bytes = 1;
        if place.is_none() {
            [room[1], room[2]] = colour.to_le_bytes();
            bytes = 3;
            known = (known + 1).min(COLOURS);
        }
        if short == 0 {
            [room[bytes], room[bytes + 1]] = (run as u16).to_le_bytes();
            bytes += 2;
        }
        let from = place.unwrap_or(known - 1);
        table.copy_within(..from, 1);
        table[0] = colour;
        at += run;
        used += bytes;
    }
    (used, at.saturating_sub(first))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the phone page does with a packet's payload.
    fn unpack(packed: &[u8]) -> Vec<u16> {
        let (mut pixels, mut table, mut at) = (Vec::new(), Vec::new(), 0);
        let mut next = || {
            at += 1;
            packed[at - 1]
        };
        let mut left = packed.len();
        while left > 0 {
            let head = next();
            left -= 1;
            let place = (head >> 5) as usize;
            let colour = if place == COLOURS {
                left -= 2;
                u16::from_le_bytes([next(), next()])
            } else {
                table.remove(place)
            };
            table.insert(0, colour);
            table.truncate(COLOURS);
            let mut run = (head & 31) as usize;
            if run == 0 {
                left -= 2;
                run = u16::from_le_bytes([next(), next()]) as usize;
            }
            pixels.resize(pixels.len() + run, colour);
        }
        pixels
    }

    /// Pack a picture as the X8 does for a phone that asks for `packets` at a time.
    fn round_trip(picture: &[u16]) -> usize {
        let (mut got, mut packets) = (Vec::new(), 0);
        while got.len() < picture.len() {
            let mut out = [0; 200];
            let end = (got.len() + MOST_PIXELS).min(picture.len());
            let (bytes, pixels) = pack(|i| picture[i], got.len(), end, &mut out);
            assert!(pixels > 0);
            let unpacked = unpack(&out[..bytes]);
            assert_eq!(unpacked.len(), pixels);
            got.extend(unpacked);
            packets += 1;
        }
        assert!(got == picture);
        packets
    }

    #[test]
    fn a_blank_screen_is_five_packets() {
        assert_eq!(round_trip(&[0x1234; PIXELS]), PIXELS.div_ceil(MOST_PIXELS));
    }

    #[test]
    fn pictures_come_back_the_same() {
        // Noise with 2 to 400 colours and runs of 1 to 60 pixels.
        let mut seed = 1u32;
        let mut random = |below: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) % below
        };
        for (colours, longest) in [(2, 60), (7, 3), (8, 40), (400, 1), (400, 60)] {
            let mut picture = Vec::new();
            while picture.len() < PIXELS {
                let run = 1 + random(longest) as usize;
                picture.resize((picture.len() + run).min(PIXELS), random(colours) as u16 * 151);
            }
            round_trip(&picture);
        }
    }

    /// The same bytes as in the phone page's test (batchi-chime, tools/test_x8_bt.mjs).
    #[test]
    fn a_packet_has_these_bytes() {
        let picture = [vec![0xf800; 3], vec![0x001f; 40], vec![0xf800; 31], vec![0xf800; 1], vec![0x07e0; 1]].concat();
        let mut out = [0; 200];
        let (bytes, pixels) = pack(|i| picture[i], 0, picture.len(), &mut out);
        assert_eq!(pixels, 76);
        assert_eq!(out[..bytes], [0xe3, 0x00, 0xf8, 0xe0, 0x1f, 0x00, 40, 0, 0x20, 32, 0, 0xe1, 0xe0, 0x07]);
    }

    #[test]
    fn past_the_end_there_is_nothing() {
        assert_eq!(pack(|_| 0, PIXELS, PIXELS, &mut [0; 200]), (0, 0));
        assert_eq!(pack(|_| 0, usize::MAX, PIXELS, &mut [0; 200]), (0, 0));
    }
}
