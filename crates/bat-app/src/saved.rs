//! The settings a host keeps across power-off, packed into a few bytes.
//!
//! Saved: the listening mode with HET's tuning, Lowest bat call, Auto volume, the
//! sounds to mark, the switches of the Record and Phone pages with the remote code, and Backlight off
//! when dimmed. Not saved: Listen to, which depends on the inputs turned on in the host, and the
//! Tests page's other switches.

use crate::{AutoVolume, BatApp, Mode, Setting};

/// Bytes of [`BatApp::saved_settings`].
pub const SAVED_BYTES: usize = 16;
/// Changes whenever the layout below does, so bytes from another build are ignored. Version 1 is
/// version 2 without the two gain path switches (bits 6 and 7 of byte 14), so it still loads.
///
/// Bit 3 of byte 14, Backlight off when dimmed, came later. It is 0 in the bytes of earlier
/// builds, which is off, and those builds ignore it, so the version is still 2.
///
/// Reserved: bit 2 of byte 14, which held the Older COMB switch. It is written as 0 and ignored
/// when read. Byte 7, which held the Older COMB's tuning in kHz, is the host's: see
/// [`saved_phone_volume`].
const VERSION: u8 = 2;
/// The host's byte: see [`saved_phone_volume`]. It held the Older COMB's tuning until B311.
const PHONE_VOLUME: usize = 7;
/// Set in that byte by builds that keep the volume there. A tuning from an earlier build is
/// under 128 kHz, so it does not have this bit and reads as 0 dB.
const PHONE_VOLUME_SET: u8 = 0x80;
const BACKLIGHT_OFF: u8 = 0x08;
/// Mono came with the phone's volume (byte 7). 0 in the bytes of earlier builds, which is off.
const MONO: u8 = 0x10;
/// Set while Longer PRE REC is off, so that bytes saved before the switch existed read as on.
const SHORT_PREREC: u8 = 0x20;
const FASTER_RETURN: u8 = 0x40;
const LATER_LOW_GAIN: u8 = 0x80;

/// Bytes of this version or version 1 that pass their check.
fn valid(saved: &[u8; SAVED_BYTES]) -> bool {
    matches!(saved[0], 1 | VERSION) && saved[SAVED_BYTES - 1] == check(saved)
}
const HAS_CODE: u8 = 0x80;
const CODE_REQUIRED: u8 = 0x40;

/// The last byte: the sum of the others, inverted, so that 16 zero bytes do not pass.
fn check(bytes: &[u8; SAVED_BYTES]) -> u8 {
    let mut sum = 0u8;
    for byte in &bytes[..SAVED_BYTES - 1] {
        sum = sum.wrapping_add(*byte);
    }
    !sum
}

/// The Run from batteries on weak USB switch in saved bytes that pass their check, for a host
/// that acts on it before the app is built.
pub fn saved_cells_on_weak_usb(saved: &[u8; SAVED_BYTES]) -> Option<bool> {
    valid(saved).then_some(saved[1] & 0x20 != 0)
}

/// The dB a phone has turned the host's output down by (byte 7), in saved bytes that pass their
/// check, or 0. The host keeps this itself: the app writes 0 there and does not read it.
pub fn saved_phone_volume(saved: &[u8; SAVED_BYTES]) -> u8 {
    if valid(saved) && saved[PHONE_VOLUME] & PHONE_VOLUME_SET != 0 { saved[PHONE_VOLUME] & !PHONE_VOLUME_SET } else { 0 }
}

/// Saved bytes with the phone's volume put in. Bytes that do not pass their check come back
/// unchanged.
pub fn with_phone_volume(mut saved: [u8; SAVED_BYTES], db: u8) -> [u8; SAVED_BYTES] {
    if valid(&saved) {
        saved[PHONE_VOLUME] = db | PHONE_VOLUME_SET;
        saved[SAVED_BYTES - 1] = check(&saved);
    }
    saved
}

/// The remote code in saved bytes that pass their check, if the Remote code switch was saved on:
/// for a host that asks for the code before the app is built.
pub fn saved_phone_code(saved: &[u8; SAVED_BYTES]) -> Option<[u8; 6]> {
    let valid = valid(saved);
    let wanted = saved[2] & (HAS_CODE | CODE_REQUIRED) == HAS_CODE | CODE_REQUIRED;
    if !(valid && wanted && saved[8..14].iter().all(u8::is_ascii_digit)) {
        return None;
    }
    let mut code = [0; 6];
    code.copy_from_slice(&saved[8..14]);
    Some(code)
}

impl BatApp<'_> {
    /// The settings to keep across power-off, for [`load_settings`](Self::load_settings).
    #[inline(never)]
    pub fn saved_settings(&self) -> [u8; SAVED_BYTES] {
        let mut out = [0; SAVED_BYTES];
        let switches = [
            self.mix_file,
            self.guano,
            self.pause_with_rec,
            self.mute_while_recording,
            self.speaker_switch,
            self.cells_on_weak_usb,
            self.clock_from_remote,
            self.remote.on,
        ];
        out[0] = VERSION;
        for (bit, on) in switches.into_iter().enumerate() {
            out[1] |= (on as u8) << bit;
        }
        out[2] = self.marked & 0x3f;
        out[14] = self.level.volume() as u8
            | if self.backlight_off { BACKLIGHT_OFF } else { 0 }
            | if self.mono_switch { MONO } else { 0 }
            | if self.long_prerec { 0 } else { SHORT_PREREC }
            | if self.faster_return { FASTER_RETURN } else { 0 }
            | if self.later_low_gain { LATER_LOW_GAIN } else { 0 };
        if self.remote.code_required {
            out[2] |= CODE_REQUIRED;
        }
        if let Some(code) = self.remote.code {
            out[2] |= HAS_CODE;
            out[8..14].copy_from_slice(&code);
        }
        out[3] = self.min_bat_index as u8;
        out[4] = self.mode as u8;
        let het = (self.het_lo_hz() / 100.0) as u16;
        out[5] = het as u8;
        out[6] = (het >> 8) as u8;
        out[SAVED_BYTES - 1] = check(&out);
        out
    }

    /// Put back what [`saved_settings`](Self::saved_settings) packed. Returns false, and changes
    /// nothing, for bytes that are not from this version or do not pass their check. Values out
    /// of range are clamped by the setters.
    #[inline(never)]
    pub fn load_settings(&mut self, saved: &[u8; SAVED_BYTES]) -> bool {
        if !valid(saved) {
            return false;
        }
        let on = |bit: u8| saved[1] >> bit & 1 != 0;
        self.mix_file = on(0);
        self.guano = on(1);
        self.pause_with_rec = on(2);
        self.mute_while_recording = on(3);
        self.speaker_switch = on(4);
        self.cells_on_weak_usb = on(5);
        self.clock_from_remote = on(6);
        self.remote.on = on(7);
        self.marked = saved[2] & 0x3f;
        self.level.set_volume(AutoVolume::ALL[(saved[14] & 3).min(2) as usize]);
        self.backlight_off = saved[14] & BACKLIGHT_OFF != 0;
        self.mono_switch = saved[14] & MONO != 0;
        self.long_prerec = saved[14] & SHORT_PREREC == 0;
        self.faster_return = saved[14] & FASTER_RETURN != 0;
        self.later_low_gain = saved[14] & LATER_LOW_GAIN != 0;
        if saved[2] & HAS_CODE != 0 && saved[8..14].iter().all(u8::is_ascii_digit) {
            let mut code = [0; 6];
            code.copy_from_slice(&saved[8..14]);
            self.remote.code = Some(code);
            self.remote.code_required = saved[2] & CODE_REQUIRED != 0;
        }
        self.min_bat_index = 0;
        self.change_setting(Setting::LowestBatCall, saved[3] as i32);
        self.set_het_lo((saved[5] as u16 | (saved[6] as u16) << 8) as f32 * 100.0);
        if let Some(&mode) = Mode::ALL.get(saved[4] as usize) {
            if self.modes.contains(&mode) {
                self.set_mode(mode);
            }
        }
        true
    }
}
