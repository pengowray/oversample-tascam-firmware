//! The lock on the Bluetooth link (docs/BLUETOOTH.md, "The lock"): which of the phone's frames
//! get through while the Remote code switch is on.

use chime::format::{REMOTE_CODE_DIGITS, remote_check};

/// The packet class of settings messages, whose number is 16 bits.
pub const SETTINGS_CLASS: u8 = 0x30;
/// The high byte of the bat message numbers, 0x4240 to 0x4250. The low bytes:
pub const NUMBER_HIGH: u8 = 0x42;
pub const STATUS: u8 = 0x40;
pub const COMMAND: u8 = 0x41;
pub const LOCATION: u8 = 0x42;
pub const UNLOCK: u8 = 0x43;
pub const STREAM: u8 = 0x44;
pub const DETECTION: u8 = 0x45;
pub const SCREEN: u8 = 0x46;
pub const SETTINGS: u8 = 0x47;
pub const OFFERED: u8 = 0x48;
pub const CPU_TEST: u8 = 0x49;
pub const READ: u8 = 0x4a;
pub const TOUCH: u8 = 0x4b;
pub const PICTURE: u8 = 0x4c;
pub const VOLUME: u8 = 0x4d;
pub const LIGHT: u8 = 0x4e;
/// A phone asks for the Remote code, which the X8 gives after a press on its Phone page.
pub const ASK: u8 = 0x4f;
/// The answers to it, at offset 6. The number the phone sent is at offset 7.
pub const ASK_NO_CODE: u8 = 0;
pub const ASK_NO_BAT_SCREEN: u8 = 1;
pub const ASK_OTHER_SCREEN: u8 = 2;
pub const ASK_SHOWN: u8 = 3;
/// The code's 6 digits follow, at offsets 8 to 13.
pub const ASK_GIVEN: u8 = 4;
/// A phone turns the X8 off, as a hold of its power switch does. The request has 1 at offset 6.
pub const POWER_OFF: u8 = 0x50;
/// The class of button presses, whose button number is 16 bits, and the PLAY button's number.
pub const BUTTON_CLASS: u8 = 0x10;
pub const BUTTON_PLAY: u8 = 0x09;
pub const SET: u8 = b'A';
pub const GET: u8 = b'B';
/// The version and command bytes that an unlock's check is made with. No chime has this command
/// byte, so a recorded chime's check does not unlock the link.
pub const UNLOCK_VERSION: u8 = 2;
pub const UNLOCK_COMMAND: u8 = 0xb7;
/// An unlock's result, at offset 6 of its reply.
pub const WRONG_CODE: u8 = 0;
pub const UNLOCKED_NOW: u8 = 1;
pub const OLD_TIME: u8 = 2;
pub const NO_CODE_NEEDED: u8 = 3;
/// A plain packet's bytes.
pub const PACKET_BYTES: usize = 14;

/// What to do with a frame from the phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    /// Read the whole frame.
    All,
    /// Read the frame's first packet only.
    First,
    /// Read nothing.
    Drop,
}

/// Decide for one frame, while `code` is needed. `unlocked` and `last_unlock` (the time in the
/// last unlock accepted) are the link's state, which an unlock with the right check and a later
/// time changes. An unlock's result is written at its offset 6 for the reply. While the link is
/// locked only a status get, an unlock and a request for the code (which a press on the X8
/// answers) get through, each as a frame's first packet.
pub fn gate(code: &[u8; REMOTE_CODE_DIGITS], frame: &mut [u8], unlocked: &mut bool, last_unlock: &mut u32) -> Gate {
    let ours = frame.len() >= PACKET_BYTES && frame[..3] == [b'D', b'R', SETTINGS_CLASS] && frame[4] == NUMBER_HIGH;
    if is_unlock(frame) {
        let unix_time = u32::from_be_bytes([frame[6], frame[7], frame[8], frame[9]]);
        let zone = i16::from_be_bytes([frame[10], frame[11]]);
        let right = remote_check(code, UNLOCK_VERSION, UNLOCK_COMMAND, unix_time, zone) == [frame[12], frame[13]];
        frame[6] = if !right {
            WRONG_CODE
        } else if unix_time <= *last_unlock {
            OLD_TIME
        } else {
            *last_unlock = unix_time;
            *unlocked = true;
            UNLOCKED_NOW
        };
        return Gate::First;
    }
    if *unlocked {
        Gate::All
    } else if ours && matches!((frame[3], frame[5]), (GET, STATUS) | (SET, ASK)) {
        Gate::First
    } else {
        Gate::Drop
    }
}

/// TASCAM's file packets, and the command in them that deletes a file.
pub const FILE_CLASS: u8 = 0x40;
pub const FILE_DELETE: u8 = 0x40;
/// Payload packets, whose bytes follow the 14: the length is at offsets 12 and 13. Commands 0x50
/// and 0x51 have no such bytes (the stock reader `FUN_80d90d58` steps over them as 14).
pub const PAYLOAD_CLASS: u8 = 0xf0;
const PAYLOAD_PLAIN: [u8; 2] = [0x50, 0x51];

/// Take the file delete packets out of a frame, and say how many there were. The frame is walked
/// as the stock reader walks it, so bytes inside a payload are never taken for a packet. A packet
/// taken out loses its `DR`, which the reader then steps over a byte at a time.
pub fn strip_deletes(frame: &mut [u8]) -> usize {
    let (mut at, mut deletes) = (0, 0);
    while at + PACKET_BYTES <= frame.len() {
        if frame[at..at + 2] != [b'D', b'R'] {
            at += 1;
            continue;
        }
        let (class, command) = (frame[at + 2], frame[at + 4]);
        let mut step = PACKET_BYTES;
        if class == PAYLOAD_CLASS && !PAYLOAD_PLAIN.contains(&command) {
            step += u16::from_be_bytes([frame[at + 12], frame[at + 13]]) as usize;
        } else if class == FILE_CLASS && command == FILE_DELETE {
            frame[at] = 0;
            frame[at + 1] = 0;
            deletes += 1;
        }
        at += step;
    }
    deletes
}

/// Whether a frame is a file delete in the reader's text form, or may be one. A frame that starts
/// with `CC` has its first packet as text: the 12 bytes after `DR` as 24 hex digits, which the
/// stock reader turns into bytes before it reads the frame. The class is digits 2 and 3 and the
/// command digits 6 and 7. A character there that is not a hex digit counts as a delete, because
/// the stock reader then keeps part of an earlier value.
pub fn is_text_delete(frame: &[u8]) -> bool {
    if frame.len() < 8 || frame[..2] != [b'C', b'C'] {
        return false;
    }
    let digit = |character: u8| (character as char).to_digit(16);
    let byte = |at: usize| Some((digit(frame[at])? << 4 | digit(frame[at + 1])?) as u8);
    match (byte(2), byte(6)) {
        (Some(class), Some(command)) => class == FILE_CLASS && command == FILE_DELETE,
        _ => true,
    }
}

/// Whether a frame starts with an unlock. An unlock's check is 16 bits, so a guess is right 1 time
/// in 65,536 whatever the code: the caller drops unlocks for a second after a wrong one, which
/// makes guessing take hours.
pub fn is_unlock(frame: &[u8]) -> bool {
    frame.len() >= PACKET_BYTES && frame[..6] == [b'D', b'R', SETTINGS_CLASS, SET, NUMBER_HIGH, UNLOCK]
}

/// Whether an unlock is dropped because a wrong one came less than a second before. `wrong_at` is
/// the count of audio blocks at the last wrong unlock, or 0 for none; `now` is the count at this
/// unlock, and `per_second` is how many blocks there are in a second. A count that has not moved
/// since the wrong unlock means the audio interrupt is not running, and then nothing is dropped.
pub fn in_wait(wrong_at: u32, now: u32, per_second: u32) -> bool {
    let since = now.wrapping_sub(wrong_at);
    wrong_at != 0 && since != 0 && since < per_second
}

/// Whether a frame starts with a press of PLAY.
pub fn presses_play(frame: &[u8]) -> bool {
    frame.starts_with(&[b'D', b'R', BUTTON_CLASS, SET, 0, BUTTON_PLAY])
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: [u8; 6] = *b"493817";
    const TIME: u32 = 1_793_000_000;

    #[test]
    fn unlocks_wait_a_second_after_a_wrong_one() {
        assert!(!in_wait(0, 500, 48_000));
        assert!(in_wait(1_000, 1_001, 48_000));
        assert!(in_wait(1_000, 48_999, 48_000));
        assert!(!in_wait(1_000, 49_000, 48_000));
        // The count wrapped between the two unlocks.
        assert!(in_wait(u32::MAX - 10, 100, 48_000));
        // The audio interrupt is not running, so the count has not moved.
        assert!(!in_wait(1_000, 1_000, 48_000));
    }

    #[test]
    fn a_delete_as_text_is_found() {
        assert!(is_text_delete(b"CC4041400000070100000000"));
        assert!(is_text_delete(b"CC4042400000070100000000"));
        assert!(!is_text_delete(b"CC4041100000000000000000"));
        assert!(!is_text_delete(b"CC1041400000000000000000"));
        // Not hex digits where the class or the command is.
        assert!(is_text_delete(b"CCg041400000000000000000"));
        assert!(is_text_delete(b"CC40414x0000000000000000"));
        // Not the text form, and too short to hold a command.
        assert!(!is_text_delete(b"DR4041400000070100000000"));
        assert!(!is_text_delete(b"CC40414"));
    }

    #[test]
    fn file_deletes_are_taken_out_and_nothing_else() {
        let packet = |class: u8, command: u8, length: u16| {
            let [high, low] = length.to_be_bytes();
            [b'D', b'R', class, SET, command, 0, 0, 7, 1, 0, 0, 0, high, low]
        };
        let delete = packet(FILE_CLASS, FILE_DELETE, 0);
        let list = packet(FILE_CLASS, 0x10, 0);
        // A delete between two other packets: only it loses its DR.
        let mut frame = [list, delete, list].concat();
        assert_eq!(strip_deletes(&mut frame), 1);
        assert_eq!(frame, [list.to_vec(), [&[0, 0][..], &delete[2..]].concat(), list.to_vec()].concat());
        // Bytes that look like a delete inside a payload stay as they are, and a delete after
        // the payload is found.
        let mut frame = [&packet(PAYLOAD_CLASS, 0x39, 14)[..], &delete, &delete].concat();
        assert_eq!(strip_deletes(&mut frame), 1);
        assert_eq!(frame[14..28], delete);
        assert_eq!(frame[28..30], [0, 0]);
        // After junk, and cut short.
        let mut frame = [&[1, b'D', 9][..], &delete].concat();
        assert_eq!(strip_deletes(&mut frame), 1);
        let mut frame = delete[..13].to_vec();
        assert_eq!(strip_deletes(&mut frame), 0);
        // A payload length that runs past the frame's end.
        let mut frame = [&packet(PAYLOAD_CLASS, 0x39, 0xfff2)[..], &delete].concat();
        assert_eq!(strip_deletes(&mut frame), 0);
        // Payload commands 0x50 and 0x51 carry no bytes after the 14.
        let mut frame = [&packet(PAYLOAD_CLASS, 0x50, 14)[..], &delete].concat();
        assert_eq!(strip_deletes(&mut frame), 1);
    }

    #[test]
    fn only_an_unlock_is_an_unlock() {
        assert!(is_unlock(&unlock(&CODE, TIME, 660)));
        let mut get = unlock(&CODE, TIME, 660);
        get[3] = GET;
        assert!(!is_unlock(&get));
        assert!(!is_unlock(&unlock(&CODE, TIME, 660)[..13]));
        assert!(!is_unlock(&[]));
    }

    fn unlock(code: &[u8; 6], unix_time: u32, zone: i16) -> Vec<u8> {
        let mut packet = vec![b'D', b'R', SETTINGS_CLASS, SET, NUMBER_HIGH, UNLOCK];
        packet.extend(unix_time.to_be_bytes());
        packet.extend(zone.to_be_bytes());
        packet.extend(remote_check(code, UNLOCK_VERSION, UNLOCK_COMMAND, unix_time, zone));
        packet
    }

    fn button() -> Vec<u8> {
        vec![b'D', b'R', 0x10, SET, 0, 0x0b, 0, 0, 0, 0, 0, 0, 0, 0]
    }

    #[test]
    fn only_a_play_press_is_one() {
        let mut press = button();
        assert!(!presses_play(&press));
        press[5] = BUTTON_PLAY;
        assert!(presses_play(&press));
        assert!(!presses_play(&press[..5]));
    }

    /// The same packet as in the phone page's test (batchi-chime, tools/test_x8_bt.mjs).
    #[test]
    fn an_unlock_packet_has_these_bytes() {
        let hex: Vec<String> = unlock(&CODE, TIME, 660).iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex.join(" "), "44 52 30 41 42 43 6a df 02 40 02 94 9d 3f");
    }

    #[test]
    fn a_locked_link_drops_everything_but_a_status_get_and_an_unlock() {
        let (mut unlocked, mut last) = (false, 0);
        assert_eq!(gate(&CODE, &mut button(), &mut unlocked, &mut last), Gate::Drop);
        let mut command = vec![b'D', b'R', SETTINGS_CLASS, SET, NUMBER_HIGH, COMMAND, 0, 0, 0, 0, 0, 0, 1, 0];
        assert_eq!(gate(&CODE, &mut command, &mut unlocked, &mut last), Gate::Drop);
        assert_eq!(gate(&CODE, &mut b"AT+CPWROFF\r\n".to_vec(), &mut unlocked, &mut last), Gate::Drop);
        assert_eq!(gate(&CODE, &mut [], &mut unlocked, &mut last), Gate::Drop);
        // A status get is let through alone: a button packet after it in the same frame is not read.
        let mut status = vec![b'D', b'R', SETTINGS_CLASS, GET, NUMBER_HIGH, STATUS, 0, 0, 0, 0, 0, 0, 0, 0];
        status.extend(button());
        assert_eq!(gate(&CODE, &mut status, &mut unlocked, &mut last), Gate::First);
        // A status set is not a status get.
        status[3] = SET;
        assert_eq!(gate(&CODE, &mut status, &mut unlocked, &mut last), Gate::Drop);
        assert!(!unlocked);
    }

    #[test]
    fn a_request_for_the_code_gets_through_a_locked_link_alone() {
        let (mut unlocked, mut last) = (false, 0);
        let ask = vec![b'D', b'R', SETTINGS_CLASS, SET, NUMBER_HIGH, ASK, 47, 0, 0, 0, 0, 0, 0, 0];
        // As a frame's first packet: read, without the button packet after it.
        let mut frame = ask.clone();
        frame.extend(button());
        assert_eq!(gate(&CODE, &mut frame, &mut unlocked, &mut last), Gate::First);
        // After another packet: the frame is dropped whole.
        let mut frame = button();
        frame.extend(ask.clone());
        assert_eq!(gate(&CODE, &mut frame, &mut unlocked, &mut last), Gate::Drop);
        // A get of the same number is not a request.
        let mut get = ask.clone();
        get[3] = GET;
        assert_eq!(gate(&CODE, &mut get, &mut unlocked, &mut last), Gate::Drop);
        // It does not unlock the link, and on an unlocked link it is read like any packet.
        assert!(!unlocked);
        unlocked = true;
        assert_eq!(gate(&CODE, &mut ask.clone(), &mut unlocked, &mut last), Gate::All);
    }

    #[test]
    fn the_right_check_unlocks_and_a_wrong_one_does_not() {
        let (mut unlocked, mut last) = (false, 0);
        let mut wrong = unlock(b"493818", TIME, 660);
        assert_eq!(gate(&CODE, &mut wrong, &mut unlocked, &mut last), Gate::First);
        assert_eq!((wrong[6], unlocked), (WRONG_CODE, false));
        // The check covers the time and the zone.
        let mut moved = unlock(&CODE, TIME, 660);
        moved[9] ^= 1;
        gate(&CODE, &mut moved, &mut unlocked, &mut last);
        assert_eq!((moved[6], unlocked), (WRONG_CODE, false));

        let mut right = unlock(&CODE, TIME, 660);
        right.extend(button());
        assert_eq!(gate(&CODE, &mut right, &mut unlocked, &mut last), Gate::First);
        assert_eq!((right[6], unlocked, last), (UNLOCKED_NOW, true, TIME));
        assert_eq!(gate(&CODE, &mut button(), &mut unlocked, &mut last), Gate::All);
    }

    #[test]
    fn an_unlock_recorded_earlier_does_not_work_on_the_next_connection() {
        let (mut unlocked, mut last) = (false, 0);
        gate(&CODE, &mut unlock(&CODE, TIME, 660), &mut unlocked, &mut last);
        assert!(unlocked);
        // A new connection starts locked.
        unlocked = false;
        let mut again = unlock(&CODE, TIME, 660);
        assert_eq!(gate(&CODE, &mut again, &mut unlocked, &mut last), Gate::First);
        assert_eq!((again[6], unlocked), (OLD_TIME, false));
        let mut later = unlock(&CODE, TIME + 1, 660);
        gate(&CODE, &mut later, &mut unlocked, &mut last);
        assert_eq!((later[6], unlocked), (UNLOCKED_NOW, true));
    }

    #[test]
    fn a_chimes_check_does_not_unlock() {
        // A start command's check, as a chime carries it (version 2, command byte 0x10).
        let (mut unlocked, mut last) = (false, 0);
        let mut packet = unlock(&CODE, TIME, 660);
        packet[12..].copy_from_slice(&remote_check(&CODE, 2, 0x10, TIME, 660));
        gate(&CODE, &mut packet, &mut unlocked, &mut last);
        assert_eq!((packet[6], unlocked), (WRONG_CODE, false));
    }
}
