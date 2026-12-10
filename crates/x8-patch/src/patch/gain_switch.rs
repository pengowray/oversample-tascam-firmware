//! The Record page's two switches about the high-gain and low-gain paths of inputs 3 to 6: a
//! faster return to high gain after a loud sound, and a later switch to low gain. Both act only
//! while BAT DETECTOR owns the open app; otherwise the stock values stand. See
//! `x8_patch::gain_paths` for the numbers and docs/HOMEBREW.md, "Switching between the gain paths".
//!
//! The stock code writes the values in one function, `FUN_000173c8`, on every input gain change.
//! `merge_gain_hook` runs it, keeps the switching levels it wrote, and writes the patch's values
//! over them. The DSP task (`follow`) writes them when a switch or the open app changes. Both write
//! with interrupts off, so neither can write levels kept before the other's latest stock call, and
//! the audio interrupt never sees half a change. The hook runs from start-up, before ITCM holds
//! the patch's libm, so it uses no libm: the levels are the stock ones times a constant.

use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU16, AtomicU32, Ordering::Relaxed};

use bat_app::{BatApp, Feed};
use x8_patch::gain_paths::{
    fast_release, later_levels, low_gain_from_db, meters_on_low_gain, stock_levels_valid, stock_release,
};

use super::inputs::{Input, on_channels};
use super::state::{PLAYBACK, SCREEN_APP};
use super::switches::{self, FASTER_RETURN, LATER_LOW_GAIN};
use super::{Handler, app_byte, rate_class, read_byte, stock, system_mode, without_interrupts};

/// Bits of [`wanted`] and of the take's settings: the faster return, the later switch.
pub(super) const FAST: u8 = 1;
pub(super) const LATER: u8 = 2;

/// Channels 2 to 5 are INPUT 3 to 6.
const FIRST: usize = 2;
const CHANNELS: usize = 6;

/// The switching levels the stock code last wrote for each channel, as f32 bits (0 before it ran).
static STOCK_LEVELS: [[AtomicU32; 2]; CHANNELS] = [const { [const { AtomicU32::new(0) }; 2] }; CHANNELS];
/// The stock code has run once, so its release is in place for every channel.
static READY: AtomicBool = AtomicBool::new(false);
/// The switches the values written now are for (with a fixed gap between the paths, the stock
/// values were written for them), and the sample rate the faster release was worked out for.
static APPLIED: AtomicU8 = AtomicU8::new(0);
static APPLIED_RATE: AtomicU32 = AtomicU32::new(0);
/// Of [`APPLIED`], what was really written into every input 3 to 6: the faster release needs a
/// sample rate, and the later levels need stock levels that the patch understands.
static WRITTEN: AtomicU8 = AtomicU8::new(0);
/// What was written when the last take from BAT DETECTOR started, for its GUANO metadata.
static TAKE: AtomicU8 = AtomicU8::new(0);

/// The switches that apply now: only while BAT DETECTOR owns the open app.
fn wanted() -> u8 {
    if system_mode() > 1 || PLAYBACK.load(Relaxed) || SCREEN_APP.load(Relaxed) != app_byte() as u32 {
        return 0;
    }
    u8::from(switches::on(FASTER_RETURN)) * FAST | u8::from(switches::on(LATER_LOW_GAIN)) * LATER
}

fn field(channel: usize, offset: usize) -> *mut f32 {
    (stock::MERGE + channel * stock::MERGE_STEP + offset) as *mut f32
}

/// Write the values for `want` into inputs 3 to 6, with interrupts off. With `want` 0, the stock
/// ones: the release the stock formula gives at this rate, and the levels the stock code wrote.
#[inline(never)]
fn apply(want: u8) {
    // SAFETY: the stock DSP state's rate and flag bytes.
    let (rate, fixed_gap) = unsafe { (ptr::read_volatile(stock::DSP_RATE), read_byte(stock::MERGE_FIXED_GAP)) };
    let linked = want != 0 && fixed_gap == 0;
    let fast = linked && want & FAST != 0;
    let release = if fast { fast_release(rate, rate_class()) } else { stock_release(rate) };
    let written = if fast && rate != 0 { FAST } else { 0 };
    let mut later = linked && want & LATER != 0;
    for channel in FIRST..CHANNELS {
        later &= write_channel(channel, (rate != 0).then_some(release), linked && want & LATER != 0);
    }
    WRITTEN.store(written | if later { LATER } else { 0 }, Relaxed);
    APPLIED.store(want, Relaxed);
    APPLIED_RATE.store(rate, Relaxed);
}

/// One channel's part of [`apply`]. Its own function, so the loop is not unrolled: the patch
/// region has little room. Whether it wrote the later levels.
#[inline(never)]
fn write_channel(channel: usize, release: Option<f32>, later: bool) -> bool {
    // SAFETY: words of the stock merge state, which the audio interrupt reads.
    unsafe {
        if let Some(release) = release {
            ptr::write_volatile(field(channel, stock::MERGE_RELEASE), release);
            ptr::write_volatile(field(channel, stock::MERGE_RELEASE + 4), 1.0 - release);
        }
        let levels = &STOCK_LEVELS[channel];
        let (to_low, to_high) = (f32::from_bits(levels[0].load(Relaxed)), f32::from_bits(levels[1].load(Relaxed)));
        if !stock_levels_valid(to_low, to_high) {
            return false;
        }
        let raised = if later { later_levels(to_low, to_high) } else { None };
        let (to_low, to_high) = raised.unwrap_or((to_low, to_high));
        ptr::write_volatile(field(channel, stock::MERGE_TO_LOW), to_low);
        ptr::write_volatile(field(channel, stock::MERGE_TO_HIGH), to_high);
        raised.is_some()
    }
}

/// Replaces the stock function the literal at 0x80dcf844 points at, `FUN_000173c8(channel, gain)`,
/// which the input gain change `FUN_80dcfb90` calls for each input.
pub(super) unsafe extern "C" fn merge_gain_hook(channel: usize, gain: usize, c: usize, d: usize) -> usize {
    // SAFETY: the stock function this literal pointed at, with its arguments.
    let set: Handler = unsafe { core::mem::transmute(stock::SET_MERGE_GAIN) };
    if system_mode() > 1 {
        return unsafe { set(channel, gain, c, d) };
    }
    let mut out = 0;
    // About 2,000 cycles of stock code with interrupts off: the audio interrupt waits up to a few
    // microseconds, well inside the three blocks its DMA has.
    without_interrupts(|| {
        out = unsafe { set(channel, gain, c, d) };
        if let Some(levels) = STOCK_LEVELS.get(channel) {
            // SAFETY: as in `apply`.
            unsafe {
                levels[0].store(ptr::read_volatile(field(channel, stock::MERGE_TO_LOW)).to_bits(), Relaxed);
                levels[1].store(ptr::read_volatile(field(channel, stock::MERGE_TO_HIGH)).to_bits(), Relaxed);
            }
        }
        READY.store(true, Relaxed);
        let want = wanted();
        if want != 0 || APPLIED.load(Relaxed) != 0 {
            apply(want);
        }
    });
    out
}

/// The DSP task, on every pass: write the values again when a switch, the open app or the rate
/// has changed.
#[inline(never)]
pub(super) fn follow() {
    if !READY.load(Relaxed) {
        return;
    }
    let want = wanted();
    let applied = APPLIED.load(Relaxed);
    // SAFETY: the stock DSP state's rate word.
    let rate = unsafe { ptr::read_volatile(stock::DSP_RATE) };
    if want == applied && (want == 0 || rate == APPLIED_RATE.load(Relaxed)) {
        return;
    }
    without_interrupts(|| apply(wanted()));
}

/// As a take's files open: keep what is in effect for its GUANO metadata.
pub(super) fn take_started(bat_take: bool) {
    let linked = read_byte(stock::MERGE_FIXED_GAP) == 0;
    TAKE.store(if bat_take && linked { WRITTEN.load(Relaxed) } else { 0 }, Relaxed);
}

/// What was in effect in every input 3 to 6 as the last bat take started: [`FAST`] and [`LATER`] bits.
pub(super) fn for_take() -> u8 {
    TAKE.load(Relaxed)
}

/// For each of the two meters, a bit for each channel whose low-gain path it shows: the first
/// meter in the low byte. Set as the screen's status is updated, read by [`sample`].
static WATCHED: AtomicU16 = AtomicU16::new(0);

/// The channels with two gain paths that the meters can show, a bit each: inputs 3 to 6 while
/// the gap between their paths follows their gain (as the switches need), and not INPUT 5 and 6
/// while they carry EXT IN. Inputs 1 and 2 also have two paths, with levels not worked out.
#[inline(never)]
fn two_paths() -> u8 {
    if read_byte(stock::MERGE_FIXED_GAP) != 0 {
        return 0;
    }
    let last = if read_byte(stock::MERGE_OFF_5_6) == 1 { 4 } else { CHANNELS };
    let mut bits = 0;
    for channel in FIRST..last {
        // SAFETY: a word of the stock merge state.
        if unsafe { ptr::read_volatile(field(channel, stock::MERGE_MAKEUP)) } >= 1.0 {
            bits |= 1 << channel;
        }
    }
    bits
}

/// As the screen's status is updated, in the DSP task: which channels each meter shows the
/// low-gain path of, and where each meter turns red. `inputs` are the two the app hears. On
/// MANUAL's mix both meters show every input the tracks turned on hear, and stay red from the
/// stock level, since the mix's level is not an input's level. BAT PLAYBACK shows none.
#[inline(never)]
pub(super) fn watch(app: &mut BatApp<'static>, inputs: [Option<Input>; 2]) {
    let mix = app.feed() == Feed::Mix;
    let shown = if PLAYBACK.load(Relaxed) || system_mode() > 1 { 0 } else { two_paths() };
    let rows = if mix {
        [on_channels() & shown; 2]
    } else {
        inputs.map(|input| input.and_then(|input| input.channel).map_or(0, |c| 1u8 << c) & shown)
    };
    WATCHED.store(u16::from(rows[0]) | u16::from(rows[1]) << 8, Relaxed);
    app.set_low_gain_from(rows.map(|bits| {
        if mix || bits == 0 {
            return None;
        }
        let channel = bits.trailing_zeros() as usize;
        // SAFETY: words of the stock merge state.
        let (to_low, makeup) = unsafe {
            (
                ptr::read_volatile(field(channel, stock::MERGE_TO_LOW)),
                ptr::read_volatile(field(channel, stock::MERGE_MAKEUP)),
            )
        };
        low_gain_from_db(to_low, makeup)
    }));
}

/// The channels seen on their low-gain path since a phone last read the status, a bit each.
static LOW_SEEN: AtomicU8 = AtomicU8::new(0);

/// On every pass of the DSP task, and before and after each run of input: note the channels on
/// their low-gain path now, for the phone.
#[inline(never)]
pub(super) fn note_low() {
    let two = two_paths();
    let mut low = 0;
    for channel in FIRST..CHANNELS {
        // SAFETY: a word of the stock merge state, which the audio interrupt writes.
        if two & 1 << channel != 0 && unsafe { ptr::read_volatile(field(channel, stock::MERGE_FADE)) } > 0.0 {
            low |= 1 << channel;
        }
    }
    if low != 0 {
        LOW_SEEN.fetch_or(low, Relaxed);
    }
}

/// For the phone's status reply (docs/BLUETOOTH.md, 0x4240, offset 13). Bits 0 to 3: input 3, 4,
/// 5, 6 has been on its low-gain path since the last reply. Bits 4 to 7: it has two paths now.
pub(super) fn paths_for_phone() -> u8 {
    let seen = LOW_SEEN.swap(0, Relaxed);
    (two_paths() >> FIRST) << 4 | (seen >> FIRST) & 0xf
}

/// In the DSP task, before and after each run of input: tell the app which meters' inputs are
/// on the low-gain path now. The stock crossfade position k is above 0 from the start of the
/// fade to the low-gain path to the end of the fade back, so both 10 ms fades count.
#[inline(never)]
pub(super) fn sample(app: &mut BatApp<'static>) {
    note_low();
    let watched = WATCHED.load(Relaxed);
    if watched == 0 {
        return;
    }
    // SAFETY: words of the stock merge state, which the audio interrupt writes.
    let fades = core::array::from_fn(|i| unsafe { ptr::read_volatile(field(i, stock::MERGE_FADE)) });
    app.note_low_gain(meters_on_low_gain(&fades, watched));
}
