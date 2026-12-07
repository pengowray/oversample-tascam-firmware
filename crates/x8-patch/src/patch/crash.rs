//! The crash screen. The stock fault handlers are endless loops, and a stock assertion (`bkpt 0xab`
//! without a debugger) ends in one of them, so a crash used to look like a frozen screen with nothing
//! to say what had happened. The hook shows what stopped, where, and the likely return addresses on
//! the stack. `watch` shows the same, without stopping anything, when the bat app's task has not run
//! for `STUCK_S` seconds.

use core::fmt::Write as _;
use core::ptr;
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

use bat_app::fb::Rgb565Buffer;
use embedded_graphics::pixelcolor::Rgb565;

use super::screen::{Line, STRIP_ROWS, draw_strip};
use super::state::{BAT_ACTIVE, LOAD_SECOND};
use super::task::task_running;
use super::{patch_build, spare, stock, system_state};
use x8_patch::link_read::allowed;

/// Configurable and hard fault status, then the addresses of a memory and a bus fault.
const STATUS: [*const u32; 4] =
    [0xe000_ed28 as *const u32, 0xe000_ed2c as *const u32, 0xe000_ed34 as *const u32, 0xe000_ed38 as *const u32];
/// Seconds without a pass of the bat app's task before `watch` shows the screen.
const STUCK_S: u32 = 8;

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
        let frame: usize;
        // SAFETY: reads the stack pointer of the task that the interrupt stopped.
        unsafe { core::arch::asm!("mrs {}, psp", out(reg) frame, options(nomem, nostack, preserves_flags)) };
        show(frame, true);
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
/// - b: the build number, with 1 in the low half from `watch`; then the 3 words at r2, which for a
///   stock assertion are the addresses of the file name, the line number and the expression's address.
/// - s: likely return addresses on the stack, up to 64, with the latest call first.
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
    rows.add("X8 STOPPED. Photograph this, then take the batteries out.");
    rows.hex(b'p', &[pc, lr, xpsr, frame as u32]);
    rows.hex(b'r', &[r0, r1, r2, r3]);
    // SAFETY: fault status registers, read from an exception handler.
    rows.hex(b'f', &STATUS.map(|r| unsafe { r.read_volatile() }));
    rows.hex(
        b'b',
        &[patch_build() << 16 | stuck as u32, word(r2 as usize), word(r2 as usize + 4), word(r2 as usize + 8)],
    );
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
