//! Bat commands over Bluetooth, for a phone connected through the AK-BT1 adapter
//! (docs/BLUETOOTH.md). The stock firmware reads the phone's packets in task 1 and refuses a
//! settings message whose number it does not know. `bluetooth_hook` replaces that refusal's call
//! and answers three numbers of its own. Not run on a unit: no AK-BT1 has been tried.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use bat_app::{BatApp, REMOTE_ACCURATE, RemoteMessage, RemoteResult, TimeMessage};

use super::state::{BAT_ACTIVE, PLAYBACK};
use super::{patch_build, stock};

/// The packet class of settings messages, whose number is 16 bits.
const SETTINGS_CLASS: u8 = 0x30;
/// The high byte of the three bat message numbers, 0x4240 to 0x4242. The low bytes:
const NUMBER_HIGH: u8 = 0x42;
const STATUS: u8 = 0x40;
const COMMAND: u8 = 0x41;
const LOCATION: u8 = 0x42;
const SET: u8 = b'A';
const GET: u8 = b'B';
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
                let open = detector_open() as u32;
                Some([patch_build() << 16 | open << 8 | MODE.load(Relaxed), REPORT.load(Relaxed)])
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
    let (result, count) = app.remote_report();
    let (code, mode) = result.map_or((0, 0), RemoteResult::code);
    REPORT.store(u32::from_be_bytes([code, count, mode, 0]), Relaxed);
    MODE.store(app.mode().code() as u32, Relaxed);
}
