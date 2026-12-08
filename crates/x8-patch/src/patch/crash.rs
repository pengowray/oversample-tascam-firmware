//! The crash screen. The stock fault handlers are endless loops, and a stock assertion (`bkpt 0xab`
//! without a debugger) ends in one of them, so a crash used to look like a frozen screen with nothing
//! to say what had happened. The hook shows what stopped, where, and the likely return addresses on
//! the stack. `watch` shows what runs in the bat app's place, without stopping anything, when its task has not run
//! for `STUCK_S` seconds.

use core::fmt::Write as _;
use core::ptr;
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

use bat_app::fb::Rgb565Buffer;
use embedded_graphics::pixelcolor::Rgb565;

use super::screen::{Line, STRIP_ROWS, draw_strip};
use super::state::{BAT_ACTIVE, ITCM_OK, LOAD_SECOND};
use super::task::task_running;
use super::{patch_build, spare, stock, system_state};
use x8_patch::link_read::allowed;

/// Configurable and hard fault status, then the addresses of a memory and a bus fault.
const STATUS: [*const u32; 4] =
    [0xe000_ed28 as *const u32, 0xe000_ed2c as *const u32, 0xe000_ed34 as *const u32, 0xe000_ed38 as *const u32];
/// Seconds without a pass of the bat app's task before `watch` starts to look at what runs in its
/// place, and seconds of looking before it shows the screen.
const STUCK_S: u32 = 8;
const LOOK_S: u32 = 2;
/// Audio interrupts that `sample` looks at: under a second's worth at 96 and 192 kHz.
const SAMPLES: u32 = 16_384;
/// Interrupt control and state. Bit 11 is 0 in a handler that interrupted another handler.
const ICSR: *const u32 = 0xe000_ed04 as *const u32;
const RETURNS_TO_TASK: u32 = 1 << 11;
/// The interrupts being handled, a bit each (IABR0 to IABR4).
const ACTIVE: *const [u32; 5] = 0xe000_e300 as *const [u32; 5];
/// The stock Bluetooth driver's state, and its UART (LPUART4), whose address the driver holds in
/// its first word once it has set the UART up.
const BLUETOOTH_DRIVER: usize = 0x8191_7c34;
const BLUETOOTH_UART: usize = 0x4019_0000;
/// The clock gates that include LPUART4's (CCM CCGR1).
const CLOCK_GATES_1: *const u32 = 0x400f_c06c as *const u32;
/// The stock Bluetooth task's stack, 3 KB from here (the RTOS task table at 0x8131DBCC).
const BLUETOOTH_STACK: usize = 0x81d7_76f4;
const BLUETOOTH_STACK_BYTES: usize = 0xc00;

/// Takes the place of the stock fault handlers: each is `b .`. Passes on the stack that was in use.
#[unsafe(naked)]
unsafe extern "C" fn fault_hook() {
    core::arch::naked_asm!("tst lr, #4", "ite eq", "mrseq r0, msp", "mrsne r0, psp", "b {}", sym stopped)
}

extern "C" fn stopped(frame: usize) -> ! {
    show(frame, false);
    loop {}
}

/// The vector table's hard, memory, bus and usage fault handlers, at its start in SDRAM.
const FAULT_VECTORS: *mut [u32; 4] = 0x8000_000c as *mut [u32; 4];
const STOCK_HANDLERS: [u32; 4] = [0x80e1_744b, 0x80e1_783f, 0x80e1_79db, 0x80e1_84db];
/// Write a data cache line back to memory, and drop an instruction cache line, by address.
const DCCMVAC: *mut usize = 0xe000_ef68 as *mut usize;
const ICIMVAU: *mut usize = 0xe000_ef58 as *mut usize;

/// Point the fault vectors at `fault_hook`, from the audio interrupt, which may use the cache
/// registers. Not in the update file: the vector table is start-up and update-mode code, which the
/// packer keeps as TASCAM's so that update mode can always replace a bad build.
fn install() {
    // SAFETY: the running vector table (VTOR is 0x80000000), in SDRAM that can be written. All four
    // words are in one 32-byte cache line.
    unsafe {
        if FAULT_VECTORS.read_volatile() == STOCK_HANDLERS {
            FAULT_VECTORS.write_volatile([fault_hook as *const () as usize as u32; 4]);
            core::arch::asm!("dsb", options(nostack, preserves_flags));
            DCCMVAC.write_volatile(FAULT_VECTORS as usize);
            core::arch::asm!("dsb", options(nostack, preserves_flags));
            ICIMVAU.write_volatile(FAULT_VECTORS as usize);
            core::arch::asm!("dsb", "isb", options(nostack, preserves_flags));
        }
    }
}

/// A Rust panic in the patch: goes to `fault_hook`. The file and line are not shown: using them would
/// keep every panic's text in the patch, 33 KB that it has no room for. The return addresses on the
/// stack give the place.
#[inline(always)]
pub(super) fn panic() -> ! {
    // SAFETY: an undefined instruction, so a fault, which does not return.
    unsafe { core::arch::asm!("udf #0x42", options(noreturn)) }
}

// The audio interrupt only: the DSP task's last load figure seen, and for how many seconds.
static SEEN: AtomicU32 = AtomicU32::new(0);
static SECONDS: AtomicU32 = AtomicU32::new(0);

/// Once a second, from the audio interrupt. The DSP task writes `LOAD_SECOND` about once a second
/// while a bat screen is open and no pop-up is.
#[cold]
#[inline(never)]
pub(super) fn watch() {
    install();
    let seen = LOAD_SECOND.load(Relaxed);
    let expected = BAT_ACTIVE.load(Relaxed) && task_running() && system_state() != stock::STATE_POPUP;
    if SEEN.swap(seen, Relaxed) != seen || !expected {
        SECONDS.store(0, Relaxed);
        return;
    }
    let seconds = SECONDS.load(Relaxed) + 1;
    SECONDS.store(seconds, Relaxed);
    if seconds == STUCK_S {
        NESTED.store(0, Relaxed);
        BLUETOOTH_RUNNING.store(0, Relaxed);
        PC_LOW.store(u32::MAX, Relaxed);
        PC_HIGH.store(0, Relaxed);
        for seen in &ACTIVE_SEEN {
            seen.store(0, Relaxed);
        }
        SAMPLES_LEFT.store(SAMPLES, Relaxed);
    }
    if seconds == STUCK_S + LOOK_S {
        let frame: usize;
        // SAFETY: reads the stack pointer of the task that the interrupt stopped.
        unsafe { core::arch::asm!("mrs {}, psp", out(reg) frame, options(nomem, nostack, preserves_flags)) };
        show(frame, true);
    }
}

// What `sample` saw (the audio interrupt only): how many interrupts are still to look at, how many
// had interrupted another handler, every interrupt that was being handled in any of them, in how
// many the task underneath was the stock Bluetooth task, and the lowest and highest address at
// which that task had stopped.
static SAMPLES_LEFT: AtomicU32 = AtomicU32::new(0);
// The rest are in DTCM, which has more room than the patch region; `watch` sets them before
// `sample` first runs.
#[unsafe(link_section = ".dtcm")]
static NESTED: AtomicU32 = AtomicU32::new(0);
#[unsafe(link_section = ".dtcm")]
static ACTIVE_SEEN: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];
#[unsafe(link_section = ".dtcm")]
static BLUETOOTH_RUNNING: AtomicU32 = AtomicU32::new(0);
#[unsafe(link_section = ".dtcm")]
static PC_LOW: AtomicU32 = AtomicU32::new(0);
#[unsafe(link_section = ".dtcm")]
static PC_HIGH: AtomicU32 = AtomicU32::new(0);

/// Whether `watch` wants `sample` called from this audio interrupt.
#[inline(always)]
pub(super) fn sampling() -> bool {
    SAMPLES_LEFT.load(Relaxed) != 0
}

/// Note what this audio interrupt stopped: a task or another handler, and whether the task
/// underneath was the stock Bluetooth task. With `SAMPLES` of these, a Bluetooth task that never
/// sleeps shows as a count near `SAMPLES` and the addresses of its loop, and an interrupt that comes
/// without end shows as a high count of handlers and its bit in `ACTIVE_SEEN`.
#[cold]
#[inline(never)]
pub(super) fn sample() {
    SAMPLES_LEFT.store(SAMPLES_LEFT.load(Relaxed) - 1, Relaxed);
    // SAFETY: system control registers, read from a handler.
    let (state, active) = unsafe { (ICSR.read_volatile(), ACTIVE.read_volatile()) };
    if state & RETURNS_TO_TASK == 0 {
        NESTED.store(NESTED.load(Relaxed) + 1, Relaxed);
    }
    for (seen, now) in ACTIVE_SEEN.iter().zip(active) {
        seen.store(seen.load(Relaxed) | now, Relaxed);
    }
    let frame: usize;
    // SAFETY: reads the stack pointer of the task underneath.
    unsafe { core::arch::asm!("mrs {}, psp", out(reg) frame, options(nomem, nostack, preserves_flags)) };
    if frame.wrapping_sub(BLUETOOTH_STACK) < BLUETOOTH_STACK_BYTES {
        BLUETOOTH_RUNNING.store(BLUETOOTH_RUNNING.load(Relaxed) + 1, Relaxed);
        let pc = word(frame + 24);
        PC_LOW.store(PC_LOW.load(Relaxed).min(pc), Relaxed);
        PC_HIGH.store(PC_HIGH.load(Relaxed).max(pc), Relaxed);
    }
}

/// A word of memory, or 0 where there is none.
#[inline(never)]
fn word(at: usize) -> u32 {
    // SAFETY: `allowed` gives only addresses of memory that can be read.
    if allowed(at, 4, 0..0, true) == 4 { unsafe { ptr::read_volatile(at as *const u32) } } else { 0 }
}

/// The rows drawn so far, from the top of the screen.
struct Rows {
    target: Rgb565Buffer<'static>,
    row: i32,
}

impl Rows {
    #[inline(never)]
    fn add(&mut self, text: &str) {
        let mut line = Line::new();
        let _ = line.write_str(text);
        draw_strip(&mut self.target, self.row * STRIP_ROWS as i32, &line, Rgb565::new(12, 0, 0));
        self.row += 1;
    }

    /// Four words in hex, without the formatter, which is larger.
    #[inline(never)]
    fn hex(&mut self, name: u8, words: &[u32; 4]) {
        let mut text = [b' '; 37];
        text[0] = name;
        for (i, out) in text[1..].iter_mut().enumerate() {
            if i % 9 != 0 {
                let digit = (words[i / 9] >> (32 - 4 * (i % 9))) as u8 & 15;
                *out = digit + if digit < 10 { b'0' } else { b'a' - 10 };
            }
        }
        self.add(core::str::from_utf8(&text).unwrap_or(""));
    }
}

/// Draw over whatever the display shows. `frame`: what the processor pushed, r0 to r3, r12, lr, pc
/// and xPSR. The rows are hex, to be read with the ELF file and Ghidra (the patch has little room):
///
/// - p: pc, lr, xPSR and `frame`. The halfword at pc says what stopped: `beab` is a stock assertion,
///   `de42` a Rust panic in the patch.
/// - r: r0 to r3.
/// - f: the fault status registers (`STATUS`).
/// - b: the build number, with 0 in the low half; then the 3 words at r2, which for a stock
///   assertion are the addresses of the file name, the line number and the expression's address.
/// - s: likely return addresses on the stack, up to 64, with the latest call first.
///
/// From `watch` the first row says that the bat screen is stuck, p and r are of the task that the
/// audio interrupt stopped (not always the DSP task), and in place of f and b there are:
///
/// - n: of `SAMPLES` (0x4000) audio interrupts, how many had interrupted another handler; in how
///   many the task underneath was the stock Bluetooth task; the lowest and the highest address at
///   which that task had stopped (ffffffff and 0 when it was never underneath).
/// - a: the interrupts that were being handled in any of them, IABR0 to IABR3. The audio
///   interrupt's own bit is always there. SysTick, PendSV and SVC have no bit.
/// - b: the build number, with 1 in the low half, or 3 when the ITCM check has failed; IABR4; the
///   Bluetooth UART's STAT and CTRL.
/// - u: the word at `driver + 0x63C` of the Bluetooth driver (its state is the high half);
///   `driver + 0x648`; the UART ring's two positions (`handle + 0x20`); the word at `handle + 0x2C`
///   (the receive state is its second byte).
#[cold]
#[inline(never)]
fn show(frame: usize, stuck: bool) {
    // SAFETY: a register of the display controller, which runs whenever the X8 is on.
    let shown = unsafe { stock::LCDIF_CUR_BUF.read_volatile() };
    let buffer = if stock::FRAMEBUFFERS.contains(&shown) { shown } else { spare::DISPLAY };
    // SAFETY: a display buffer of 320 x 480 pixels. Whatever else draws in it has stopped.
    let pixels = unsafe { core::slice::from_raw_parts_mut(buffer as *mut u16, stock::WIDTH * stock::HEIGHT) };
    let mut rows = Rows { target: Rgb565Buffer::new(pixels, stock::WIDTH, stock::HEIGHT), row: 0 };

    let pushed: [u32; 8] = core::array::from_fn(|i| word(frame + 4 * i));
    let [r0, r1, r2, r3, _, lr, pc, xpsr] = pushed;
    rows.add(if stuck {
        "Bat screen stuck. Photograph this."
    } else {
        "X8 STOPPED. Photograph this, then take the batteries out."
    });
    rows.hex(b'p', &[pc, lr, xpsr, frame as u32]);
    rows.hex(b'r', &[r0, r1, r2, r3]);
    if stuck {
        let seen = |i: usize| ACTIVE_SEEN[i].load(Relaxed);
        let driver = |offset: usize| word(BLUETOOTH_DRIVER + offset);
        // The UART's registers only once the driver has set it up and while its clock is on (CCGR1
        // bits 24 and 25): a read without the clock would be a fault.
        // SAFETY: a register of the clock controller, which runs whenever the X8 is on.
        let clock_on = unsafe { CLOCK_GATES_1.read_volatile() } >> 24 & 3 != 0;
        let uart_on = clock_on && driver(0) as usize == BLUETOOTH_UART;
        // SAFETY: a register of LPUART4, which the driver has set up.
        let uart = |offset: usize| {
            if uart_on { unsafe { ((BLUETOOTH_UART + offset) as *const u32).read_volatile() } } else { 0 }
        };
        let handle = driver(0x24) as usize;
        let flags = 1 | (!ITCM_OK.load(Relaxed) as u32) << 1;
        rows.hex(
            b'n',
            &[NESTED.load(Relaxed), BLUETOOTH_RUNNING.load(Relaxed), PC_LOW.load(Relaxed), PC_HIGH.load(Relaxed)],
        );
        rows.hex(b'a', &[seen(0), seen(1), seen(2), seen(3)]);
        rows.hex(b'b', &[patch_build() << 16 | flags, seen(4), uart(0x14), uart(0x18)]);
        rows.hex(b'u', &[driver(0x63c), driver(0x648), word(handle + 0x20), word(handle + 0x2c)]);
    } else {
        // SAFETY: fault status registers, read from an exception handler.
        rows.hex(b'f', &STATUS.map(|r| unsafe { r.read_volatile() }));
        rows.hex(b'b', &[patch_build() << 16, word(r2 as usize), word(r2 as usize + 4), word(r2 as usize + 8)]);
    }
    // Return addresses: odd, in the stock code, the patch or ITCM.
    let mut found = [0; 4];
    let mut count = 0;
    for at in (frame + 32..frame + 2048).step_by(4) {
        let value = word(at);
        if value & 1 == 1 && matches!(value, 0x400..0x4_8000 | 0x80d0_0000..0x8190_0000) {
            found[count & 3] = value;
            count += 1;
            if count & 3 == 0 {
                rows.hex(b's', &found);
                if count == 64 {
                    return;
                }
            }
        }
    }
    found[count & 3..].fill(0);
    rows.hex(b's', &found);
}
