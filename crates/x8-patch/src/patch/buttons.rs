//! Button presses the patch gives task 1: the phone remote's REC and HOME, and the MARK at a
//! pause's end. They act with HOLD on.

use core::ptr;
use core::sync::atomic::{
    AtomicBool, AtomicU32,
    Ordering::{Acquire, Relaxed, Release},
};

use super::state::{BAT_ACTIVE, BLOCKS};
use super::{blocks_per_second, stock};

/// When the patch last gave task 1 a button press, from any task, once it has given one. Read by
/// `hold_hook` in task 1.
static POSTED: AtomicBool = AtomicBool::new(false);
static POSTED_AT: AtomicU32 = AtomicU32::new(0);

/// For this long after the patch posts a button press, task 1 is told that HOLD is off, so the press
/// acts instead of opening the HOLD pop-up. Task 1 reads the press within a few ms; a button pressed
/// by hand in this second also gets past HOLD.
const PAST_HOLD_S: u32 = 1;

/// When the phone's power-off was last posted, once it has been. For `POWERING_OFF_S` after it
/// the patch gives task 4 no clock command and posts no REC, so task 4 is idle when task 1 takes
/// the press and gives it the power-off command. Not for longer: with a pop-up on the screen
/// task 1 uses the press to close the pop-up, and the X8 stays on.
static POWER_OFF_POSTED: AtomicBool = AtomicBool::new(false);
static POWER_OFF_AT: AtomicU32 = AtomicU32::new(0);
const POWERING_OFF_S: u32 = 2;

/// Whether the phone's power-off was posted in the last `POWERING_OFF_S`. From any task.
pub(super) fn powering_off() -> bool {
    POWER_OFF_POSTED.load(Acquire)
        && BLOCKS.load(Relaxed).wrapping_sub(POWER_OFF_AT.load(Relaxed)) < POWERING_OFF_S * blocks_per_second()
}

/// Give task 1 a button press, as `FUN_80d6c058` does after its press and release translation.
/// That translation is left out on purpose: it keeps shared state that task 9 also uses, and for
/// HOME it polls the audio engine. For REC and HOME it passes the code on unchanged at the press.
/// The block allocator and the mailbox are safe from any task, as the Bluetooth remote's task
/// shows. The press gets past HOLD: see `hold_hook`.
pub(super) fn post_button(code: i32) {
    POSTED_AT.store(BLOCKS.load(Relaxed), Relaxed);
    POSTED.store(true, Release);
    post(code);
}

/// Turn the X8 off for a phone (message 0x4250): post the button code that a held power switch
/// gives, so task 1 powers off as it does for the switch. It acts with HOLD on, as the phone's
/// other presses do. Not while task 4 runs a command, or a phone command or a clock set is being
/// carried out: the power-off gives task 4 its command without checking that it is idle. The
/// patch's own two flags count only with a bat screen open, since nothing carries a phone command
/// or a clock set on without one, and a flag left set when the screen closed would refuse every
/// power-off. False when nothing was posted.
pub(super) fn power_off() -> bool {
    // SAFETY: the stock getter, with no arguments.
    let task_4_busy = unsafe {
        let busy: unsafe extern "C" fn() -> usize = core::mem::transmute(stock::TASK_4_BUSY);
        busy() & 0xff != 0
    };
    let patch_busy = BAT_ACTIVE.load(Relaxed) && (super::remote::busy() || super::clock::busy());
    if task_4_busy || patch_busy {
        return false;
    }
    POWER_OFF_AT.store(BLOCKS.load(Relaxed), Relaxed);
    POWER_OFF_POSTED.store(true, Release);
    post_button(stock::POWER_KEY);
    true
}

/// Show the stock HOLD pop-up, for a tap on a locked bat screen. With HOLD on, task 1 turns any
/// button press into the pop-up before a screen sees it, so this posts a press of
/// `stock::UNUSED_BUTTON`. If HOLD has just been switched off, that press does nothing.
///
/// No pop-up while a phone command is being carried out, or just after the patch posted a press:
/// the pop-up's own handler (`FUN_80dbdf24`) drops every button press but HOME while it shows,
/// about 1.5 s, and that would lose the phone remote's REC.
pub(super) fn show_hold_pop_up() {
    if !super::remote::busy() && !just_posted() {
        post(stock::UNUSED_BUTTON);
    }
}

fn just_posted() -> bool {
    POSTED.load(Acquire)
        && BLOCKS.load(Relaxed).wrapping_sub(POSTED_AT.load(Relaxed)) < PAST_HOLD_S * blocks_per_second()
}

fn post(code: i32) {
    // SAFETY: the stock functions named in `stock`, called from a task as the stock code does.
    unsafe {
        let new_block: unsafe extern "C" fn(*mut usize) -> i32 = core::mem::transmute(stock::NEW_MESSAGE);
        let send: unsafe extern "C" fn(i32, usize) -> i32 = core::mem::transmute(stock::SND_MBX);
        let mut block = 0usize;
        if new_block(&mut block) != 0 {
            return;
        }
        ptr::write_volatile((block + 4) as *mut u32, 1);
        // Category 0 and kind 0 mean a button press.
        let message = (block + 8) as *mut u8;
        ptr::write_bytes(message, 0, stock::MESSAGE_BYTES);
        ptr::write_volatile(message.add(stock::MESSAGE_CODE_OFFSET).cast::<i32>(), code);
        send(stock::TASK_1_MAILBOX, block);
    }
}

/// Replaces task 1's call to the HOLD getter, the check that turns a button press into the HOLD
/// pop-up while HOLD is on. Says HOLD is off just after the patch posted a press, so the phone
/// remote can start and stop takes, and a pause's end can add its mark, with HOLD on.
pub(super) unsafe extern "C" fn hold_hook(_: usize, _: usize, _: usize, _: usize) -> usize {
    if just_posted() {
        return 0;
    }
    hold_on() as usize
}

/// Whether the HOLD switch is on, from the stock getter. Unlike `hold_hook`, the answer does not
/// change after the patch posts a press. Safe from any task: the getter reads one byte.
pub(super) fn hold_on() -> bool {
    // SAFETY: the stock getter, with no arguments.
    let hold: unsafe extern "C" fn() -> usize = unsafe { core::mem::transmute(stock::HOLD_ON) };
    unsafe { hold() & 0xff != 0 }
}
