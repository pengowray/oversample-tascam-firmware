//! The lock on the Bluetooth link (docs/BLUETOOTH.md, "The lock"): which of the phone's frames
//! get through while the Remote code switch is on.

use chime::format::{REMOTE_CODE_DIGITS, remote_check};

/// The packet class of settings messages, whose number is 16 bits.
pub const SETTINGS_CLASS: u8 = 0x30;
/// The high byte of the bat message numbers, 0x4240 to 0x424C. The low bytes:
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
/// locked only a status get and an unlock get through, each as a frame's first packet.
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
    } else if ours && frame[3] == GET && frame[5] == STATUS {
        Gate::First
    } else {
        Gate::Drop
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
