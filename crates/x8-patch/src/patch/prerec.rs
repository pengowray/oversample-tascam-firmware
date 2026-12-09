//! A longer PRE REC for takes from BAT DETECTOR (docs/HOMEBREW.md, "A longer PRE REC"): with the
//! stock PRE REC setting on, the ring that is written to the start of a take is up to 4 times the
//! stock 2.064 s, as long as the tracks being recorded leave room for (`x8_patch::prerec`).
//!
//! The stock recorder keeps the ring's layout in two descriptors (mono tracks and stereo pairs:
//! base, bytes in a slot, frames in a slot). Its arming function, `FUN_80db781c`, copies them into
//! the audio interrupt's writer and fixes which slots the writer fills, from the file mask. The
//! stock function that copies the ring into the take's files reads the same descriptors.
//! `prerec_arm_hook` runs in place of the arming function, sets the two lengths for the mask as
//! it is at that moment, and then calls it, with interrupts off so that the mask cannot change in
//! between. The bases are not changed, so every slot the writer fills is inside the stock area.
//!
//! The descriptors are changed only from the stock 176.4 and 192 kHz layout or from the patch's
//! own, and never during a take: a pause arms the ring again with the take's length.

use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use bat_app::PreRecLimit;
use x8_patch::file_mask::without_master;
use x8_patch::prerec::{NORMAL_FRAMES, files, fits, multiple};

use super::state::{BAT_ACTIVE, PLAYBACK, SCREEN_APP};
use super::{Handler, app_byte, read_byte, stock, without_interrupts};

/// The frames the patch last wrote to the descriptors, or 0 while they are the stock firmware's.
static LONG_FRAMES: AtomicU32 = AtomicU32::new(0);

/// How many times the stock length the ring was when it was last armed for a bat take, or 0 when
/// the last arming was not for one.
static ARMED_TIMES: AtomicU32 = AtomicU32::new(0);

/// For the Longer PRE REC switch's line (`BatApp::set_prerec_times`): how many times the stock
/// length the ring is, and whether that is the ring as armed. Without an arming to go by, it is
/// what `set_length` would choose now, leaving out the room on the card; 0 when the file mask or
/// the sample size is not set yet. `mix_off`: the app's MIX file switch is off, so a take's mask
/// will not have the MIX file.
pub(super) fn shown(mix_off: bool) -> (u8, bool, PreRecLimit) {
    let frames = [word(stock::PREREC_MONO + 8), word(stock::PREREC_STEREO + 8)];
    let armed = ARMED_TIMES.load(Relaxed);
    if armed != 0 && frames == [armed * NORMAL_FRAMES; 2] {
        return (armed as u8, true, PreRecLimit::Other);
    }
    let bytes = read_byte(stock::BYTES_PER_SAMPLE) as u32;
    let mask = word(stock::FILE_MASK as usize);
    if mask == 0 || !(3..=4).contains(&bytes) {
        return (0, false, PreRecLimit::Other);
    }
    let ours = LONG_FRAMES.load(Relaxed);
    let layout = frames == [NORMAL_FRAMES; 2] || (ours != 0 && frames == [ours; 2]);
    // The stock ring has another length under 176.4 kHz, which the patch leaves alone.
    if word(stock::RECORD_RATE as usize) < 176_400 {
        return (1, false, PreRecLimit::SampleRate);
    }
    if read_byte(stock::DUAL_REC) != stock::DUAL_REC_OFF {
        return (1, false, PreRecLimit::DualRec);
    }
    if !layout || read_byte(stock::EXPANDED_PRE_REC) != 0 {
        return (1, false, PreRecLimit::Other);
    }
    let mask = if mix_off { without_master(mask).map_or(mask, |(mask, _)| mask) } else { mask };
    (multiple(mask, bytes) as u8, false, PreRecLimit::Other)
}

fn word(at: usize) -> u32 {
    // SAFETY: words of the stock recorder's block, named in `stock`.
    unsafe { ptr::read_volatile(at as *const u32) }
}

/// Frames the take's files may still take once the ring has been written, as the arming function
/// works it out, or None where it would refuse to arm.
fn room() -> Option<u32> {
    let before = word(stock::PREROLL_FRAMES);
    let used = if read_byte(stock::RECORDER_ROOM_KEPT) == 0 {
        before.wrapping_add(word(stock::RECORDER_WRITTEN).wrapping_sub(word(stock::RECORDER_WRITTEN_BASE)))
    } else {
        word(stock::RECORDER_USED)
    };
    let total = word(stock::ROOM_FRAMES);
    (before.wrapping_add(used) <= total).then(|| before.wrapping_add(total.wrapping_sub(used)))
}

/// Set the descriptors' lengths for the take about to be armed. Interrupts are off. Returns false
/// if the ring must not be armed: it is one the patch made longer, a take is under way, and the
/// file mask now has a track whose slot would end after the area.
fn set_length() -> bool {
    let [mono, stereo] = [stock::PREREC_MONO, stock::PREREC_STEREO];
    let bytes = read_byte(stock::BYTES_PER_SAMPLE) as u32;
    let frames = [word(mono + 8), word(stereo + 8)];
    let ours = LONG_FRAMES.load(Relaxed);
    // The stock firmware has rewritten them since: they are its own again.
    let ours = if frames == [ours; 2] { ours } else { 0 };
    LONG_FRAMES.store(ours, Relaxed);
    let stock_layout = frames == [NORMAL_FRAMES; 2]
        && word(mono + 4) == NORMAL_FRAMES * bytes
        && word(stereo + 4) == 2 * NORMAL_FRAMES * bytes;
    let mask = word(stock::FILE_MASK as usize);
    if read_byte(stock::TRANSPORT) > 2 {
        return ours == 0 || fits(mask, bytes, ours);
    }
    if !(ours != 0 || stock_layout) {
        ARMED_TIMES.store(0, Relaxed);
        return true;
    }
    let wanted = BAT_ACTIVE.load(Relaxed)
        && super::switches::on(super::switches::LONG_PREREC)
        && !PLAYBACK.load(Relaxed)
        && SCREEN_APP.load(Relaxed) == app_byte() as u32
        && read_byte(stock::DUAL_REC) == stock::DUAL_REC_OFF
        && read_byte(stock::EXPANDED_PRE_REC) == 0;
    let mut times = if wanted { multiple(mask, bytes) } else { 1 };
    // The stock code takes the ring's frames off the room without a check.
    let room = room().unwrap_or(0);
    while times > 1 && room < times * NORMAL_FRAMES + 3 * word(stock::ROOM_RATE) {
        times -= 1;
    }
    ARMED_TIMES.store(if wanted { times } else { 0 }, Relaxed);
    if times == 1 && ours == 0 {
        return true;
    }
    let long = times * NORMAL_FRAMES;
    // SAFETY: the two descriptors' length words; the bases and channel counts stay. Nothing
    // reads them between here and the arming function, which copies them.
    unsafe {
        for (descriptor, channels) in [(mono, 1), (stereo, 2)] {
            ptr::write_volatile((descriptor + 4) as *mut u32, channels * long * bytes);
            ptr::write_volatile((descriptor + 8) as *mut u32, long);
        }
    }
    LONG_FRAMES.store(if times > 1 { long } else { 0 }, Relaxed);
    true
}

/// In place of the stock arming function in the recorder's command table.
pub(super) unsafe extern "C" fn prerec_arm_hook(a: usize, b: usize, c: usize, d: usize) -> usize {
    // What the stock function returns when it does not arm the ring.
    let mut result = 1;
    without_interrupts(|| {
        if set_length() {
            // SAFETY: the stock function this word pointed to, with its arguments. It calls nothing.
            let arm: Handler = unsafe { core::mem::transmute(stock::ARM_PREREC) };
            result = unsafe { arm(a, b, c, d) };
        }
    });
    result
}

// For GUANO: the frames the take's files got from the ring when the take started.
static WAITING: AtomicBool = AtomicBool::new(false);
static PREROLL: AtomicU32 = AtomicU32::new(0);
static FILES_LEFT: AtomicU32 = AtomicU32::new(0);

/// A take's files are opening.
pub(super) fn take_started(bat_take: bool) {
    FILES_LEFT.store(0, Relaxed);
    WAITING.store(bat_take, Relaxed);
}

/// Follow the recorder (the DSP task). The stock count goes up again when a take resumes after a
/// pause, and is cleared when a take splits, so it is copied once, before the first pause, with
/// the number of files it applies to.
pub(super) fn track() {
    if !WAITING.load(Relaxed) || read_byte(stock::FILES_OPEN) == 0 {
        return;
    }
    let frames = word(stock::PREROLL_FRAMES);
    if frames != 0 {
        PREROLL.store(frames, Relaxed);
        FILES_LEFT.store(files(word(stock::FILE_MASK as usize)), Relaxed);
    }
    if frames != 0 || matches!(read_byte(stock::TRANSPORT), 4 | 6) {
        WAITING.store(false, Relaxed);
    }
}

/// For the file being closed (the recorder's task): the frames at its start that were recorded
/// before REC was pressed. None for a file after a split, and for a take that got none.
pub(super) fn for_file() -> Option<u32> {
    let left = FILES_LEFT.load(Relaxed);
    (left != 0).then(|| {
        FILES_LEFT.store(left - 1, Relaxed);
        PREROLL.load(Relaxed)
    })
}
