//! Bat commands over Bluetooth, for a phone connected through the AK-BT1 adapter
//! (docs/BLUETOOTH.md). The stock firmware reads the phone's packets in task 1 and refuses a
//! settings message whose number it does not know. `bluetooth_hook` replaces that refusal's call
//! and answers numbers of its own. Not run on a unit: no AK-BT1 has been tried.
//!
//! The link has no pairing, so with the Phone code switch on the patch locks it:
//! `bluetooth_gate_hook` drops every packet from the phone until one unlocks the link with a
//! check made from the phone code, and `bluetooth_connect_hook` locks it again for each new
//! connection.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use bat_app::{BatApp, REMOTE_ACCURATE, RemoteMessage, RemoteResult, TimeMessage};
use x8_patch::link_lock::{
    COMMAND, GET, Gate, LOCATION, NO_CODE_NEEDED, NUMBER_HIGH, PACKET_BYTES, SET, SETTINGS_CLASS, STATUS, UNLOCK, gate,
};

use super::state::{BAT_ACTIVE, PLAYBACK};
use super::{patch_build, stock};

/// The kind of a packet from the X8.
const FROM_X8: u8 = 0x20;
/// What the stock senders pass as a plain packet's length: its 14 bytes and 4 more.
const REPLY_BYTES: usize = 0x12;

// Written by task 1 (the hook), read by the context running the app. A `*_WAITING` flag is set
// after its words.
static COMMAND_WORDS: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static LOCATION_WORDS: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static COMMAND_WAITING: AtomicBool = AtomicBool::new(false);
static LOCATION_WAITING: AtomicBool = AtomicBool::new(false);
// Written by the context running the app, read by task 1: the second word of a status reply,
// and the listening mode's code.
static REPORT: AtomicU32 = AtomicU32::new(0);
static MODE: AtomicU32 = AtomicU32::new(0);

// The phone code while the Phone code switch is on: 4 digits, then 2 digits and, in bit 16,
// whether there is a code. Written by task 1 at start-up and then by the context running the
// app; read by the Bluetooth task and task 1.
static CODE: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
/// The phone has unlocked this connection. Written by the Bluetooth task only.
static UNLOCKED: AtomicBool = AtomicBool::new(false);
/// The time in the last unlock accepted, so that a recorded unlock does not work again.
static LAST_UNLOCK: AtomicU32 = AtomicU32::new(0);

/// Keep the code that locks the link, or None while the Phone code switch is off.
pub(super) fn set_link_code(code: Option<[u8; 6]>) {
    let [a, b, c, d, e, f] = code.unwrap_or([0; 6]);
    CODE[0].store(u32::from_le_bytes([a, b, c, d]), Relaxed);
    CODE[1].store(u32::from_le_bytes([e, f, code.is_some() as u8, 0]), Relaxed);
}

fn link_code() -> Option<[u8; 6]> {
    let [a, b, c, d] = CODE[0].load(Relaxed).to_le_bytes();
    let [e, f, on, _] = CODE[1].load(Relaxed).to_le_bytes();
    (on != 0).then_some([a, b, c, d, e, f])
}

/// Replaces the Bluetooth task's call to the packet reader (`FUN_80d90d58(buffer, length, 1)`).
/// While the link is locked, only a status get and an unlock are let through, each as the first
/// packet of a write and without what follows it. An unlock's result goes into its offset 6,
/// for task 1 to send back.
pub(super) unsafe extern "C" fn bluetooth_gate_hook(buffer: usize, length: usize, source: usize, d: usize) -> usize {
    let mut length = length;
    if let Some(code) = link_code() {
        // SAFETY: the Bluetooth task's buffer of decoded bytes, `length` long.
        let frame = unsafe { core::slice::from_raw_parts_mut(buffer as *mut u8, length) };
        let mut unlocked = UNLOCKED.load(Relaxed);
        let mut last_unlock = LAST_UNLOCK.load(Relaxed);
        let decision = gate(&code, frame, &mut unlocked, &mut last_unlock);
        UNLOCKED.store(unlocked, Relaxed);
        LAST_UNLOCK.store(last_unlock, Relaxed);
        match decision {
            Gate::All => {}
            Gate::First => length = PACKET_BYTES,
            Gate::Drop => return 0,
        }
    }
    // SAFETY: the stock function this call went to, with its arguments.
    let read: super::Handler = unsafe { core::mem::transmute(stock::REMOTE_READ) };
    unsafe { read(buffer, length, source, d) }
}

/// Replaces the Bluetooth task's call that tells task 1 a phone has connected (`FUN_80dcf490`):
/// each connection starts locked.
pub(super) unsafe extern "C" fn bluetooth_connect_hook(a: usize, b: usize, c: usize, d: usize) -> usize {
    UNLOCKED.store(false, Relaxed);
    // SAFETY: the stock function this call went to, with its arguments.
    let connected: super::Handler = unsafe { core::mem::transmute(stock::BLUETOOTH_CONNECTED) };
    unsafe { connected(a, b, c, d) }
}

/// Whether BAT DETECTOR is open, so a command can be carried out.
fn detector_open() -> bool {
    BAT_ACTIVE.load(Relaxed) && !PLAYBACK.load(Relaxed)
}

/// Replaces the settings handler's call that refuses a message (`FUN_80d941d0(message, kind)`,
/// which sends the message back with `kind` in place of its own). `message` is the packet from
/// its class byte on: class, kind, the number, then 8 bytes.
pub(super) unsafe extern "C" fn bluetooth_hook(message: usize, kind: usize, c: usize, d: usize) -> usize {
    // SAFETY: task 1's copy of the packet, which the stock function would read 16 bytes of.
    let bytes = unsafe { &*(message as *const [u8; 12]) };
    if bytes[0] == SETTINGS_CLASS && bytes[2] == NUMBER_HIGH {
        let words = [4, 8].map(|at| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]));
        let reply = match (bytes[3], bytes[1]) {
            (STATUS, GET) => {
                // Bit 0: BAT DETECTOR is open. Bit 1: the link is locked. Bit 2: a code is needed.
                let coded = link_code().is_some();
                let flags =
                    detector_open() as u32 | ((coded && !UNLOCKED.load(Relaxed)) as u32) << 1 | (coded as u32) << 2;
                Some([patch_build() << 16 | flags << 8 | MODE.load(Relaxed), REPORT.load(Relaxed)])
            }
            (COMMAND, SET) => {
                let open = detector_open();
                if open {
                    COMMAND_WORDS[0].store(words[0], Relaxed);
                    COMMAND_WORDS[1].store(words[1], Relaxed);
                    COMMAND_WAITING.store(true, Relaxed);
                } else {
                    // The location sent for this command must not go with a later one.
                    LOCATION_WAITING.store(false, Relaxed);
                }
                Some([(open as u32) << 24, 0])
            }
            // The gate has put the result at offset 6, unless no code is needed.
            (UNLOCK, SET) if link_code().is_some() => Some(words),
            (UNLOCK, SET) => Some([(NO_CODE_NEEDED as u32) << 24, 0]),
            (LOCATION, SET) => {
                LOCATION_WORDS[0].store(words[0], Relaxed);
                LOCATION_WORDS[1].store(words[1], Relaxed);
                LOCATION_WAITING.store(true, Relaxed);
                Some(words)
            }
            _ => None,
        };
        if let Some([first, second]) = reply {
            let mut packet = [0u8; REPLY_BYTES];
            packet[..6].copy_from_slice(&[b'D', b'R', SETTINGS_CLASS, FROM_X8, NUMBER_HIGH, bytes[3]]);
            packet[6..10].copy_from_slice(&first.to_be_bytes());
            packet[10..14].copy_from_slice(&second.to_be_bytes());
            // SAFETY: the stock Bluetooth sender (packet, length, retry), called from task 1 as
            // the stock replies are. It sends nothing when no phone is connected.
            let send: super::Handler = unsafe { core::mem::transmute(stock::BLUETOOTH_SEND) };
            unsafe { send(packet.as_ptr() as usize, REPLY_BYTES, 1, 0) };
            return 0;
        }
    }
    // SAFETY: the stock function this call went to, with its arguments.
    let refuse: super::Handler = unsafe { core::mem::transmute(stock::REMOTE_REFUSE) };
    unsafe { refuse(message, kind, c, d) }
}

/// Pass a waiting command to the app, and keep the figures for a status reply (the context
/// running the app). Not inlined: both of the app's loops call it.
#[inline(never)]
pub(super) fn run_bluetooth(app: &mut BatApp<'static>) {
    if COMMAND_WAITING.swap(false, Relaxed) {
        let [unix_time, rest] = [COMMAND_WORDS[0].load(Relaxed), COMMAND_WORDS[1].load(Relaxed)];
        // A location is used by the next command only.
        let mut location = None;
        let mut step = 0;
        if LOCATION_WAITING.swap(false, Relaxed) {
            let [first, second] = [LOCATION_WORDS[0].load(Relaxed), LOCATION_WORDS[1].load(Relaxed)];
            let [a, b, c, d] = first.to_be_bytes();
            let [e, f, g, accuracy] = second.to_be_bytes();
            location = Some([a, b, c, d, e, f, g]);
            step = accuracy & 0x0f;
        }
        let [_, _, command, argument] = rest.to_be_bytes();
        // The chime layout with an accuracy and no check: the command and its argument share
        // a byte.
        let remote =
            RemoteMessage { version: REMOTE_ACCURATE | step, command: command << 4 | argument & 0x0f, argument: 0 };
        app.phone_message(&TimeMessage {
            unix_time,
            timezone_minutes: (rest >> 16) as i16,
            location,
            deployment_id: Some(remote.deployment_id()),
        });
    }
    set_link_code(app.phone_code().filter(|_| app.phone_code_required()));
    let (result, count) = app.remote_report();
    let (code, mode) = result.map_or((0, 0), RemoteResult::code);
    REPORT.store(u32::from_be_bytes([code, count, mode, 0]), Relaxed);
    MODE.store(app.mode().code() as u32, Relaxed);
}
