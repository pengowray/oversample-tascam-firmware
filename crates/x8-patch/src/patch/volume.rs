//! Headphone volume from the phone (docs/BLUETOOTH.md, "0x424D"): the output is turned down by a
//! number of dB, on top of the stock OUTPUT LEVEL, in every app. The X8's volume dial can then
//! stay high while the phone sets the level.
//!
//! The stock firmware keeps one output gain target (`stock::OUTPUT_GAIN_TARGET`), which
//! `FUN_000168ae` writes as 0 (muted), -1.0 (USB) or -10^(-v/20) for OUTPUT LEVEL v, and the audio
//! routine multiplies every output frame by a smoothed copy of it. The bat app's output is
//! multiplied by the same copy (`audio`). `follow`, in the audio interrupt, scales the target:
//! whenever the target is not the value the patch last wrote, the stock firmware has written a
//! new one, and the patch scales that. The stock settings are not changed.
//!
//! The dB are kept across power-off in byte 7 of the bat app's saved settings, so the X8 does not
//! start at full level with the dial left high.

use core::ptr;
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

use super::stock;

/// The most the phone can turn the output down.
pub(super) const MOST_DB: u32 = 40;
/// One more than that, from B316: the phone has muted the output.
pub(super) const MUTED: u32 = MOST_DB + 1;
/// One dB down: 10^(-1/20).
const ONE_DB: f32 = 0.891_250_9;

static DOWN_DB: AtomicU32 = AtomicU32::new(0);
/// The target as the stock firmware last wrote it, and as the patch last wrote it (bits of f32).
static STOCK_TARGET: AtomicU32 = AtomicU32::new(0);
static OUR_TARGET: AtomicU32 = AtomicU32::new(0);
/// The dB in the target the patch last wrote.
static APPLIED_DB: AtomicU32 = AtomicU32::new(0);

pub(super) fn down_db() -> u32 {
    DOWN_DB.load(Relaxed)
}

/// Task 1: a phone's message, or the saved value at start-up. `follow` applies it at the next
/// block.
pub(super) fn set_down_db(db: u32) {
    DOWN_DB.store(db.min(MUTED), Relaxed);
}

/// The audio interrupt, once a block, before the stock routine reads the target: so the output
/// never moves towards a target the stock firmware has just written, such as full level after a
/// mute. Nearly always two loads and two compares.
#[inline(always)]
pub(super) fn follow() {
    // SAFETY: a float in the ITCM audio state, read whole. Tasks write it, and none runs during
    // the interrupt.
    let target = unsafe { ptr::read_volatile(stock::OUTPUT_GAIN_TARGET) }.to_bits();
    let db = DOWN_DB.load(Relaxed);
    if target != OUR_TARGET.load(Relaxed) || db != APPLIED_DB.load(Relaxed) {
        apply(target, db);
    }
}

/// A target that the patch did not write is the stock firmware's new one.
#[cold]
#[inline(never)]
fn apply(target: u32, db: u32) {
    if target != OUR_TARGET.load(Relaxed) {
        STOCK_TARGET.store(target, Relaxed);
    }
    let mut wanted = f32::from_bits(STOCK_TARGET.load(Relaxed));
    for _ in 0..db {
        wanted *= ONE_DB;
    }
    if db > MOST_DB {
        // -0.0, which the stock firmware never writes: its own mute is 0.0, and a target with the
        // same bits as the patch's would not be seen as a new one.
        wanted = -0.0;
    }
    // SAFETY: as in `follow`.
    unsafe { ptr::write_volatile(stock::OUTPUT_GAIN_TARGET, wanted) };
    OUR_TARGET.store(wanted.to_bits(), Relaxed);
    APPLIED_DB.store(db, Relaxed);
}
