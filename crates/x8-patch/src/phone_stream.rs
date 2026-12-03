//! The waterfall as the patch sends it to a phone over Bluetooth (docs/BLUETOOTH.md, "The
//! waterfall"): the app's columns joined in blocks, so that it needs about 1.3 kB a second.

use bat_app::WATERFALL_ROWS;

/// Each column sent is the loudest of this many of the app's 10 ms columns, and each of its
/// rows the loudest of this many of the app's rows.
pub const JOINED: usize = 4;
/// Rows in a column sent.
pub const ROWS: usize = WATERFALL_ROWS.div_ceil(JOINED);
/// A row with no data in the app's columns.
const NO_DATA: u8 = u8::MAX;

/// Join `JOINED` of the app's columns into one column to send: each row is the loudest level of
/// its block, and 0 where the block has no data.
///
/// The count goes through `black_box` and the bytes are read and written as volatile so that
/// the compiler leaves this one small loop as it is. Unrolled it was 800 bytes, and the patch
/// region has little room.
pub fn join(columns: [&[u8; WATERFALL_ROWS]; JOINED], out: &mut [u8; ROWS]) {
    let cells = core::hint::black_box(WATERFALL_ROWS * JOINED);
    let out = out.as_mut_ptr();
    let mut cell = 0;
    while cell < cells {
        let row = cell % WATERFALL_ROWS;
        // SAFETY: `cell / WATERFALL_ROWS` is below JOINED, `row` below WATERFALL_ROWS and
        // `row / JOINED` below ROWS.
        unsafe {
            let level = columns.as_ptr().add(cell / WATERFALL_ROWS).read().as_ptr().add(row).read_volatile();
            let joined = out.add(row / JOINED);
            if cell < WATERFALL_ROWS && row % JOINED == 0 {
                joined.write_volatile(0);
            }
            if level != NO_DATA && level > joined.read_volatile() {
                joined.write_volatile(level);
            }
        }
        cell += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_cell_is_the_loudest_of_its_block() {
        let mut columns = [[0u8; WATERFALL_ROWS]; JOINED];
        columns[0][0] = 10;
        columns[3][3] = 90;
        columns[1][4] = 7;
        columns[2][WATERFALL_ROWS - 1] = 200;
        // No data counts as silence, not as the loudest level.
        columns[0][8] = 255;
        columns[1][9] = 3;
        let mut out = [0xaa; ROWS];
        join([&columns[0], &columns[1], &columns[2], &columns[3]], &mut out);
        assert_eq!(out[0], 90);
        assert_eq!(out[1], 7);
        assert_eq!(out[2], 3);
        assert_eq!(out[ROWS - 1], 200);
        assert!(out[3..ROWS - 1].iter().all(|&level| level == 0));
    }

    #[test]
    fn a_block_with_no_data_is_silent() {
        let columns = [[255u8; WATERFALL_ROWS]; JOINED];
        let mut out = [0xaa; ROWS];
        join([&columns[0], &columns[1], &columns[2], &columns[3]], &mut out);
        assert_eq!(out, [0; ROWS]);
    }
}
