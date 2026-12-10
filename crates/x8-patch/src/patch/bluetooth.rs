//! Bat commands over Bluetooth, for a phone connected through the AK-BT1 adapter
//! (docs/BLUETOOTH.md). The stock firmware reads the phone's packets in task 1 and refuses a
//! settings message whose number it does not know. `bluetooth_hook` replaces that refusal's call
//! and answers numbers of its own. B298 has been used with an AK-BT1: the lock, the status and the
//! stock messages.
//!
//! The link has no pairing, so with the Remote code switch on the patch locks it:
//! `bluetooth_gate_hook` drops every packet from the phone until one unlocks the link with a
//! check made from the remote code, and `bluetooth_connect_hook` locks it again for each new
//! connection.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};

use bat_app::{BatApp, REMOTE_ACCURATE, RemoteMessage, RemoteResult, TimeMessage, VIEW_HI_HZ};
use x8_patch::link_lock::{
    ASK, ASK_GIVEN, ASK_NO_BAT_SCREEN, ASK_NO_CODE, ASK_OTHER_SCREEN, ASK_SHOWN, COMMAND, CPU_TEST, DETECTION, GET, Gate, LOCATION, NO_CODE_NEEDED, NUMBER_HIGH, OFFERED, PACKET_BYTES, PICTURE,
    POWER_OFF, READ, SCREEN, SET, LIGHT, VOLUME, SETTINGS, SETTINGS_CLASS, STATUS, STREAM, TOUCH, UNLOCK, WRONG_CODE, gate, in_wait,
    is_text_delete, is_unlock, presses_play, strip_deletes,
};
use x8_patch::link_picture::{MOST_PACKETS, MOST_PIXELS, PIXELS, pack};
use x8_patch::link_read::{MOST_BYTES, allowed};
use x8_patch::phone_stream::{JOINED, ROWS, join};

use super::state::{BAT_ACTIVE, BLOCKS, LAUNCHING, PLAYBACK};
use super::{Slot, blocks_per_second, patch_build, spare, stock};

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

// The remote code while the Remote code switch is on: 4 digits, then 2 digits and, in bit 16,
// whether there is a code. Written by task 1 at start-up and then by the context running the
// app; read by the Bluetooth task and task 1.
static CODE: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
/// The phone has unlocked this connection. Written by the Bluetooth task only.
static UNLOCKED: AtomicBool = AtomicBool::new(false);
/// The time in the last unlock accepted, so that a recorded unlock does not work again.
static LAST_UNLOCK: AtomicU32 = AtomicU32::new(0);
/// `BLOCKS` at the last unlock with a wrong check, or 0 for none. Unlocks in the second after it
/// are dropped without an answer, which limits a phone that tries every check value to one try a
/// second. `BLOCKS` counts only while the audio interrupt runs. Used by the Bluetooth task only.
static WRONG_AT: AtomicU32 = AtomicU32::new(0);
/// `BLOCKS` at the last unlock dropped by the wait. If the audio interrupt stops during the wait,
/// the count stays inside it for good; the second unlock to arrive at the same count is let through.
static DROPPED_AT: AtomicU32 = AtomicU32::new(0);

// A phone's request for the Remote code (message 0x424F). `ASKED` is the number the phone sent,
// which the X8's Phone page shows on its button, or 0; `GIVEN` is the number whose button was
// pressed, or 0. Each has `BLOCKS` at that moment: a request not repeated for 3 s is forgotten,
// and a press is good for 5 s, for the phone's next request. Both are cleared when a phone
// connects, so a press never serves another connection. Written by task 1 (the message) and by
// the context running the app (the press).
static ASKED: AtomicU32 = AtomicU32::new(0);
static ASKED_AT: AtomicU32 = AtomicU32::new(0);
static GIVEN: AtomicU32 = AtomicU32::new(0);
static GIVEN_AT: AtomicU32 = AtomicU32::new(0);
/// Whether the X8's Phone page shows the button for `ASKED`, and `BLOCKS` when it appeared. A
/// press in the first half second is not taken: the button appears without warning, where a
/// finger may already be on its way to something else.
static ASK_ON_SCREEN: AtomicBool = AtomicBool::new(false);
static ASK_SHOWN_AT: AtomicU32 = AtomicU32::new(0);

/// Tell the app which phone asks for the code, and take a press of its button (the context
/// running the app, on each pass while a bat screen is open).
pub(super) fn code_request(app: &mut BatApp<'static>) {
    let now = BLOCKS.load(Relaxed);
    let asked = ASKED.load(Relaxed);
    let fresh = asked != 0
        && link_code().is_some()
        && now.wrapping_sub(ASKED_AT.load(Relaxed)) < 3 * blocks_per_second();
    app.set_code_asked(if fresh { asked as u8 } else { 0 });
    let shown = app.code_prompt_shown();
    if shown && !ASK_ON_SCREEN.swap(shown, Relaxed) {
        ASK_SHOWN_AT.store(now, Relaxed);
    }
    ASK_ON_SCREEN.store(shown, Relaxed);
    let given = app.take_code_given();
    if given != 0 && now.wrapping_sub(ASK_SHOWN_AT.load(Relaxed)) >= blocks_per_second() / 2 {
        GIVEN_AT.store(now, Relaxed);
        GIVEN.store(given as u32, Relaxed);
    }
}

/// Keep the code that locks the link, or None while the Remote code switch is off.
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

// A press of PLAY came from the phone, and when. Written by the Bluetooth task before the stock
// code turns the press into a key message; taken by task 1 with the key message.
static PLAY_PRESSED: AtomicBool = AtomicBool::new(false);
static PLAY_AT: AtomicU32 = AtomicU32::new(0);

/// Whether the PLAY key message being handled came from the phone (task 1). A press that the
/// stock code dropped is forgotten after a second, so it is not taken for a later press of the
/// X8's own button.
pub(super) fn play_from_phone() -> bool {
    PLAY_PRESSED.swap(false, Relaxed) && BLOCKS.load(Relaxed).wrapping_sub(PLAY_AT.load(Relaxed)) < blocks_per_second()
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
        let now = BLOCKS.load(Relaxed);
        let is_unlock = is_unlock(frame);
        let wrong_at = WRONG_AT.load(Relaxed);
        if is_unlock && wrong_at != 0 {
            // An unlock is dropped only if the count has moved since the last one dropped.
            if in_wait(wrong_at, now, blocks_per_second()) && DROPPED_AT.swap(now, Relaxed) != now {
                return 0;
            }
            WRONG_AT.store(0, Relaxed);
        }
        let mut unlocked = UNLOCKED.load(Relaxed);
        let mut last_unlock = LAST_UNLOCK.load(Relaxed);
        let decision = gate(&code, frame, &mut unlocked, &mut last_unlock);
        if is_unlock && frame[6] == WRONG_CODE {
            WRONG_AT.store(now.max(1), Relaxed);
        }
        UNLOCKED.store(unlocked, Relaxed);
        LAST_UNLOCK.store(last_unlock, Relaxed);
        match decision {
            Gate::All => {}
            Gate::First => length = PACKET_BYTES,
            Gate::Drop => return 0,
        }
    }
    // A phone deletes files only with the Remote code: with the switch off, a delete is taken out
    // of the frame. With it on, the frame got here only after the phone gave the code. During an
    // upload a frame is raw bytes, which are left alone.
    // SAFETY: a byte of the stock reader's state.
    let uploading = matches!(unsafe { (stock::REMOTE_UPLOAD_STATE as *const u8).read_volatile() }, 1 | 3);
    if link_code().is_none() && !uploading {
        // SAFETY: the Bluetooth task's buffer of decoded bytes, `length` long.
        let frame = unsafe { core::slice::from_raw_parts_mut(buffer as *mut u8, length) };
        if is_text_delete(frame) {
            return 0;
        }
        strip_deletes(frame);
    }
    // SAFETY: the Bluetooth task's buffer of decoded bytes, `length` long.
    if presses_play(unsafe { core::slice::from_raw_parts(buffer as *const u8, length) }) {
        PLAY_AT.store(BLOCKS.load(Relaxed), Relaxed);
        PLAY_PRESSED.store(true, Relaxed);
    }
    // SAFETY: the stock function this call went to, with its arguments.
    let read: super::Handler = unsafe { core::mem::transmute(stock::REMOTE_READ) };
    unsafe { read(buffer, length, source, d) }
}

/// Replaces the Bluetooth task's call that tells task 1 a phone has connected (`FUN_80dcf490`):
/// each connection starts locked.
pub(super) unsafe extern "C" fn bluetooth_connect_hook(a: usize, b: usize, c: usize, d: usize) -> usize {
    UNLOCKED.store(false, Relaxed);
    ASKED.store(0, Relaxed);
    GIVEN.store(0, Relaxed);
    STREAMS.store(0, Relaxed);
    // SAFETY: the stock function this call went to, with its arguments.
    let connected: super::Handler = unsafe { core::mem::transmute(stock::BLUETOOTH_CONNECTED) };
    unsafe { connected(a, b, c, d) }
}

// What the phone asked to be sent: bit 0 each detection, bit 1 the waterfall. Written by task
// 1 and, at a new connection, by the Bluetooth task.
static STREAMS: AtomicU32 = AtomicU32::new(0);
const STREAM_DETECTIONS: u32 = 1;
const STREAM_WATERFALL: u32 = 2;
// A detection for task 1 to send: written by the context running the app while the flag is
// clear, sent and cleared by task 1.
static DETECTION_WORDS: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static DETECTION_WAITING: AtomicBool = AtomicBool::new(false);
/// The start of the last detection queued, so each is sent once.
static LAST_CALL: AtomicU32 = AtomicU32::new(0);

// A settings message for the app: 1 for a get, or 2, the setting's number and its value in 8, 8
// and 16 bits. Written by task 1, taken by the context running the app.
static SETTING_REQUEST: AtomicU32 = AtomicU32::new(0);
const SETTING_GET: u32 = 1 << 24;
const SETTING_SET: u32 = 2 << 24;
// The settings and what is offered, for task 1 to send: written by the context running the app
// before it sets the flag.
static SETTING_WORDS: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
static SETTINGS_WAITING: AtomicBool = AtomicBool::new(false);

// A start or stop of the CPU test for the app, as the message's first 2 bytes and, in bit 16,
// whether there is one. Written by task 1, taken by the context running the app.
static CPU_TEST_REQUEST: AtomicU32 = AtomicU32::new(0);
const CPU_TEST_ASKED: u32 = 1 << 16;
// The CPU test's progress for a reply: 1, the rows that have finished and the rows in all, in 8
// bits each, or 0 while it does not run. Written by the context running the app.
static CPU_TEST_STATE: AtomicU32 = AtomicU32::new(0);

/// The class of packets with a payload, and the commands in it of the waterfall, of memory and of
/// a picture of the screen.
const PAYLOAD_CLASS: u8 = 0xf0;
const WATERFALL: u8 = 0xb0;
const MEMORY: u8 = 0xb1;
const SCREEN_PICTURE: u8 = 0xb2;
/// A waterfall packet has this many columns, each joined from the app's by `phone_stream`.
const COLUMNS: usize = 4;
const WATERFALL_BYTES: usize = PACKET_BYTES + COLUMNS * ROWS;
/// The waterfall's top row, in units of 100 Hz.
const TOP_100_HZ: u32 = (VIEW_HI_HZ / 100.0) as u32;
// The waterfall packet: filled by the context running the app while the flag is clear, sent
// and cleared by task 1. In DTCM, which has more room than the patch region; nothing reads it
// before it has been filled.
#[unsafe(link_section = ".dtcm")]
static WATERFALL_PACKET: Slot<[u8; WATERFALL_BYTES]> =
    Slot(core::cell::UnsafeCell::new(core::mem::MaybeUninit::zeroed()));
static WATERFALL_READY: AtomicBool = AtomicBool::new(false);
// The context running the app only: columns in the packet so far, and the app's column count
// when the last one went in.
static WATERFALL_FILLED: AtomicU32 = AtomicU32::new(0);
static LAST_COLUMN: AtomicU32 = AtomicU32::new(0);

/// Send a settings packet from the X8 with these 8 bytes (task 1).
#[inline(never)]
fn send_setting(number_low: u8, [first, second]: [u32; 2], retry: usize) {
    let mut packet = [0u8; REPLY_BYTES];
    packet[..6].copy_from_slice(&[b'D', b'R', SETTINGS_CLASS, FROM_X8, NUMBER_HIGH, number_low]);
    packet[6..10].copy_from_slice(&first.to_be_bytes());
    packet[10..14].copy_from_slice(&second.to_be_bytes());
    send(packet.as_ptr(), REPLY_BYTES, retry);
}

fn send(packet: *const u8, length: usize, retry: usize) {
    // SAFETY: the stock Bluetooth sender (packet, length, retry), called from task 1 as the
    // stock replies are. It sends nothing when no phone is connected.
    let send: super::Handler = unsafe { core::mem::transmute(stock::BLUETOOTH_SEND) };
    unsafe { send(packet as usize, length, retry, 0) };
}

/// Send what the app has left for the phone (task 1, at each of its messages). Nothing is
/// tried again: a detection or a stretch of waterfall that does not go out is lost.
pub(super) fn pump() {
    if SETTINGS_WAITING.swap(false, Acquire) {
        let words = [0, 1, 2, 3].map(|i: usize| SETTING_WORDS[i].load(Relaxed));
        send_setting(SETTINGS, [words[0], words[1]], 1);
        send_setting(OFFERED, [words[2], words[3]], 1);
    }
    if DETECTION_WAITING.load(Relaxed) {
        send_setting(DETECTION, [DETECTION_WORDS[0].load(Relaxed), DETECTION_WORDS[1].load(Relaxed)], 0);
        DETECTION_WAITING.store(false, Relaxed);
    }
    if WATERFALL_READY.load(Relaxed) {
        send(WATERFALL_PACKET.0.get().cast(), WATERFALL_BYTES, 0);
        WATERFALL_READY.store(false, Relaxed);
    }
}

/// Queue the latest detection and the newest waterfall columns, if the phone asked for them
/// (the context running the app). Not inlined, and written without checks that could panic:
/// the patch region has little room. Marked cold so that the compiler keeps its loops small
/// in place of fast.
#[cold]
#[inline(never)]
fn queue_streams(app: &BatApp<'static>) {
    let streams = STREAMS.load(Relaxed);
    if streams & STREAM_DETECTIONS != 0
        && !DETECTION_WAITING.load(Relaxed)
        && let Some(call) = app.last_call()
        && call.start_sample as u32 != LAST_CALL.load(Relaxed)
    {
        LAST_CALL.store(call.start_sample as u32, Relaxed);
        // Peak in units of 100 Hz, lowest and highest in kHz, dB above the floor, the kind,
        // and the length in samples divided by 16.
        let kind = app.last_call_kind().map_or(0, |kind| kind as u32);
        let length = (call.end_sample as u32).wrapping_sub(call.start_sample as u32) >> 4;
        DETECTION_WORDS[0].store(
            ((call.peak_freq_hz * 0.01) as u32) << 16
                | ((call.min_freq_hz * 0.001) as u32 & 0xff) << 8
                | ((call.max_freq_hz * 0.001) as u32 & 0xff),
            Relaxed,
        );
        DETECTION_WORDS[1]
            .store((call.peak_db_above_floor as u32 & 0xff) << 24 | kind << 16 | length & 0xffff, Relaxed);
        DETECTION_WAITING.store(true, Relaxed);
    }
    let count = app.waterfall_count() as u32;
    if streams & STREAM_WATERFALL == 0 || WATERFALL_READY.load(Relaxed) {
        // Start again from the newest column when the phone asks, or the packet has gone.
        WATERFALL_FILLED.store(0, Relaxed);
        LAST_COLUMN.store(count, Relaxed);
        return;
    }
    if count.wrapping_sub(LAST_COLUMN.load(Relaxed)) < JOINED as u32 {
        return;
    }
    LAST_COLUMN.store(count, Relaxed);
    let filled = WATERFALL_FILLED.load(Relaxed) as usize % COLUMNS;
    // SAFETY: task 1 reads the packet only while WATERFALL_READY is set. `filled` is below
    // COLUMNS, and `row / JOINED` below ROWS for the app's WATERFALL_ROWS rows, so every write
    // is inside the packet.
    unsafe {
        let packet = WATERFALL_PACKET.0.get().cast::<u8>();
        let column = &mut *packet.add(PACKET_BYTES + filled * ROWS).cast::<[u8; ROWS]>();
        join([0, 1, 2, 3].map(|back| app.waterfall_column(back)), column);
        if filled + 1 < COLUMNS {
            WATERFALL_FILLED.store(filled as u32 + 1, Relaxed);
            return;
        }
        // The header: columns, the number of the last column (in packet columns), rows, ms a
        // column, the top row's frequency in units of 100 Hz, and the payload's length.
        let number = count / JOINED as u32;
        let header: [u8; PACKET_BYTES] = [
            b'D',
            b'R',
            PAYLOAD_CLASS,
            FROM_X8,
            WATERFALL,
            COLUMNS as u8,
            (number >> 8) as u8,
            number as u8,
            ROWS as u8,
            (JOINED * 10) as u8,
            (TOP_100_HZ >> 8) as u8,
            TOP_100_HZ as u8,
            ((COLUMNS * ROWS) >> 8) as u8,
            (COLUMNS * ROWS) as u8,
        ];
        packet.copy_from_nonoverlapping(header.as_ptr(), PACKET_BYTES);
    }
    WATERFALL_FILLED.store(0, Relaxed);
    WATERFALL_READY.store(true, Relaxed);
}

/// The largest packet of memory, and the packet: in DTCM and not on task 1's stack of 6 KB, which the
/// stock handler has used part of when it calls the hook.
const MEMORY_BYTES: usize = PACKET_BYTES + MOST_BYTES;
#[unsafe(link_section = ".dtcm")]
static MEMORY_PACKET: Slot<[u8; MEMORY_BYTES]> = Slot(core::cell::UnsafeCell::new(core::mem::MaybeUninit::zeroed()));

fn memory_packet() -> &'static mut [u8; MEMORY_BYTES] {
    // SAFETY: only task 1 uses the packet, in one function at a time, and the stock sender has
    // copied it when it returns.
    unsafe { &mut *MEMORY_PACKET.0.get().cast() }
}

/// Send the packet's first `bytes` of payload (task 1). `first` is the address or the pixel they
/// start at, `pixels` the pixels they stand for, and `more` says that another packet follows.
#[inline(never)]
fn send_payload(command: u8, first: usize, pixels: usize, bytes: usize, more: bool) {
    let packet = memory_packet();
    let [a, b, c, d] = (first as u32).to_be_bytes();
    let [high, low] = (pixels as u16).to_be_bytes();
    packet[..PACKET_BYTES].copy_from_slice(&[
        b'D',
        b'R',
        PAYLOAD_CLASS,
        FROM_X8,
        command,
        more as u8,
        a,
        b,
        c,
        d,
        high,
        low,
        0,
        bytes as u8,
    ]);
    send(packet.as_ptr(), PACKET_BYTES + bytes, 1);
}

/// Whether the phone has unlocked the link with the remote code, which it needs for touches, pictures
/// of the screen and most of memory. False while the Remote code switch is off.
fn unlocked_with_code() -> bool {
    link_code().is_some() && UNLOCKED.load(Relaxed)
}

/// Send the screen's pixels from `first` on, in up to `packets` packets (task 1): from the buffer
/// that the display shows, which is the bat screen's or one of Qt's two.
#[cold]
#[inline(never)]
fn send_picture(first: usize, packets: u32) {
    // SAFETY: a register of the display controller, which runs whenever the X8 is on.
    let shown = unsafe { stock::LCDIF_CUR_BUF.read_volatile() };
    let end = if shown == spare::DISPLAY || stock::FRAMEBUFFERS.contains(&shown) {
        PIXELS.min(first.saturating_add(MOST_PIXELS))
    } else {
        0
    };
    // SAFETY: `pack` asks for pixels before `end` only, all inside the buffer.
    let pixel = |i: usize| unsafe { (shown as *const u16).add(i).read_volatile() };
    let mut at = first;
    for left in (0..packets.clamp(1, MOST_PACKETS)).rev() {
        let (bytes, pixels) = pack(pixel, at, end, &mut memory_packet()[PACKET_BYTES..]);
        let more = left > 0 && at + pixels < end;
        send_payload(SCREEN_PICTURE, at, pixels, bytes, more);
        if !more {
            return;
        }
        at += pixels;
    }
}

/// Send the words of memory a phone asked for, or a packet without any when it may not read them
/// (task 1).
#[cold]
#[inline(never)]
fn send_memory(address: u32, bytes: usize) {
    let log = spare::CPU_LOG..spare::CPU_LOG + spare::CPU_LOG_BYTES;
    let bytes = allowed(address as usize, bytes, log, unlocked_with_code());
    let packet = memory_packet();
    for (i, word) in packet[PACKET_BYTES..].chunks_exact_mut(4).take(bytes / 4).enumerate() {
        // SAFETY: `allowed` gave the bytes from `address` on, all in memory that can be read.
        let value = unsafe { (address as usize as *const u32).add(i).read_volatile() };
        word.copy_from_slice(&value.to_le_bytes());
    }
    send_payload(MEMORY, address as usize, 0, bytes, false);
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
                // Bit 3: BAT PLAYBACK is open. Bit 4: the backlight is fully off.
                let coded = link_code().is_some();
                let playback = BAT_ACTIVE.load(Relaxed) && PLAYBACK.load(Relaxed);
                let flags = detector_open() as u32
                    | ((coded && !UNLOCKED.load(Relaxed)) as u32) << 1
                    | (coded as u32) << 2
                    | (playback as u32) << 3
                    | (super::backlight::dark() as u32) << 4;
                // The report's last byte is 0: the gain paths of inputs 3 to 6 go there.
                let report = REPORT.load(Relaxed) | super::gain_switch::paths_for_phone() as u32;
                Some([patch_build() << 16 | flags << 8 | MODE.load(Relaxed), report])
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
            (STREAM, SET) => {
                STREAMS.store(words[0] >> 24, Relaxed);
                Some(words)
            }
            // 1: BAT DETECTOR, in MANUAL. 0: MANUAL's own screen. The phone opens MANUAL itself,
            // with the stock message, when another app is open.
            (SCREEN, SET) => {
                let detector = bytes[4] == 1;
                if BAT_ACTIVE.load(Relaxed) && detector_open() != detector {
                    super::screen::close_bat_screen();
                }
                if !detector {
                    LAUNCHING.store(false, Relaxed);
                } else if !BAT_ACTIVE.load(Relaxed) {
                    super::launcher::launch(false);
                }
                Some(words)
            }
            (LOCATION, SET) => {
                LOCATION_WORDS[0].store(words[0], Relaxed);
                LOCATION_WORDS[1].store(words[1], Relaxed);
                LOCATION_WAITING.store(true, Relaxed);
                Some(words)
            }
            // The app carries this out, and `pump` sends the reply. Without a bat screen open there
            // is no app to ask, and the message is refused.
            (SETTINGS, GET | SET) if BAT_ACTIVE.load(Relaxed) => {
                let request = if bytes[1] == GET {
                    SETTING_GET
                } else {
                    SETTING_SET | (bytes[4] as u32) << 16 | words[0] & 0xffff
                };
                SETTING_REQUEST.store(request, Relaxed);
                return 0;
            }
            // Bit 0 of the first byte: the test runs. Bit 1: BAT DETECTOR is open. A start or stop
            // is carried out after this reply.
            (CPU_TEST, GET | SET) => {
                let open = detector_open();
                if open && bytes[1] == SET {
                    CPU_TEST_REQUEST.store(CPU_TEST_ASKED | words[0] >> 16, Relaxed);
                }
                let [_, running, done, rows] = CPU_TEST_STATE.load(Relaxed).to_be_bytes();
                let (logs, latest) = super::cpu_log::latest();
                let flags = (running != 0 && open) as u8 | (open as u8) << 1;
                Some([u32::from_be_bytes([flags, done, rows, logs as u8]), latest])
            }
            (READ, GET) => {
                send_memory(words[0], (words[1] >> 16) as usize);
                return 0;
            }
            // Whether the finger is down, then x and y.
            (TOUCH, SET) if unlocked_with_code() => {
                let (x, y) = (words[0] & 0xffff, words[1] >> 16);
                if x < stock::WIDTH as u32 && y < stock::HEIGHT as u32 {
                    super::keys::touch_from_phone(x, y, words[0] >> 24 != 0);
                }
                Some(words)
            }
            // The dB the output is turned down by, in every app.
            (VOLUME, GET | SET) => {
                if bytes[1] == SET {
                    super::volume::set_down_db(bytes[4] as u32);
                }
                Some([super::volume::down_db() << 24, 0])
            }
            // 1: power off, as a hold of the power switch. The reply's first byte is 1 when the
            // switch's button code was posted.
            (POWER_OFF, SET) if unlocked_with_code() && bytes[4] == 1 => {
                Some([(super::buttons::power_off() as u32) << 24, 0])
            }
            // 0: the backlight fully off. 1: back on.
            (LIGHT, SET) => {
                super::backlight::set_from_phone(bytes[4] != 0);
                Some(words)
            }
            // A phone asks for the Remote code, with a number from 10 to 99 that the X8's button
            // shows. The code is sent once, to the request that follows a press of that button.
            (ASK, SET) if (10..100).contains(&bytes[4]) => {
                let number = bytes[4];
                let now = BLOCKS.load(Relaxed);
                Some(match link_code() {
                    None => [u32::from_be_bytes([ASK_NO_CODE, number, 0, 0]), 0],
                    Some([a, b, c, d, e, f])
                        if GIVEN.load(Relaxed) == number as u32
                            && now.wrapping_sub(GIVEN_AT.load(Relaxed)) < 5 * blocks_per_second() =>
                    {
                        GIVEN.store(0, Relaxed);
                        ASKED.store(0, Relaxed);
                        [u32::from_be_bytes([ASK_GIVEN, number, a, b]), u32::from_be_bytes([c, d, e, f])]
                    }
                    Some(_) => {
                        ASKED_AT.store(now, Relaxed);
                        ASKED.store(number as u32, Relaxed);
                        let state = if !BAT_ACTIVE.load(Relaxed) {
                            ASK_NO_BAT_SCREEN
                        } else if !ASK_ON_SCREEN.load(Relaxed) {
                            ASK_OTHER_SCREEN
                        } else {
                            ASK_SHOWN
                        };
                        [u32::from_be_bytes([state, number, 0, 0]), 0]
                    }
                })
            }
            (PICTURE, GET) if unlocked_with_code() => {
                send_picture(words[0] as usize, words[1] >> 16);
                return 0;
            }
            _ => None,
        };
        if let Some(reply) = reply {
            send_setting(bytes[3], reply, 1);
            return 0;
        }
    }
    // SAFETY: the stock function this call went to, with its arguments.
    let refuse: super::Handler = unsafe { core::mem::transmute(stock::REMOTE_REFUSE) };
    unsafe { refuse(message, kind, c, d) }
}

/// Carry out a settings message and a start or stop of the CPU test (the context running the app).
#[cold]
#[inline(never)]
fn run_requests(app: &mut BatApp<'static>) {
    let request = CPU_TEST_REQUEST.swap(0, Relaxed);
    if request != 0 && detector_open() {
        let [_, _, start, options] = request.to_be_bytes();
        app.cpu_test_from_link(start == 1, options & 1 == 0, options & 2 == 0);
    }
    // Before the state, so that a test is reported as ended only once its log can be read.
    super::cpu_log::take(app);
    let (done, rows) = app.cpu_test_progress().unwrap_or_default();
    CPU_TEST_STATE.store(u32::from_be_bytes([0, app.cpu_test_running() as u8, done, rows]), Relaxed);

    let request = SETTING_REQUEST.swap(0, Relaxed);
    if request == 0 {
        return;
    }
    if request & SETTING_SET != 0 {
        app.set_link_setting((request >> 16) as u8, request as u16);
    }
    for (i, half) in app.link_settings().iter().enumerate() {
        let [a, b, c, d, e, f, g, h] = *half;
        SETTING_WORDS[2 * i].store(u32::from_be_bytes([a, b, c, d]), Relaxed);
        SETTING_WORDS[2 * i + 1].store(u32::from_be_bytes([e, f, g, h]), Relaxed);
    }
    SETTINGS_WAITING.store(true, Release);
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
    run_requests(app);
    set_link_code(app.phone_code().filter(|_| app.phone_code_required()));
    let (result, count) = app.remote_report();
    let (code, mode) = result.map_or((0, 0), RemoteResult::code);
    REPORT.store(u32::from_be_bytes([code, count, mode, 0]), Relaxed);
    MODE.store(app.mode().code() as u32, Relaxed);
    queue_streams(app);
}
