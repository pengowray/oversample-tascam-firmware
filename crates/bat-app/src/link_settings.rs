//! The app's settings over a link to a phone (docs/BLUETOOTH.md, "0x4247, get and set: the
//! settings"): all of them packed into two replies, and one at a time changed by its number.
//!
//! The numbers are part of the format, so they do not follow the order of [`Setting::ALL`], which
//! changes when a setting is added.

use crate::level::AutoVolume;
use crate::{BatApp, CallKind, FD_DIVISIONS, Feed, MIN_BAT_KHZ, MonitorSource, PITCH_FACTORS, Setting, TE_FACTORS};

/// The switches, by number: each is a bit of the replies' first 3 bytes. `None` for the two that
/// are not in [`Setting`], and for number 8, which is reserved: it was the Older COMB switch.
const SWITCHES: [Option<Setting>; 21] = [
    Some(Setting::MixFile),
    None, // GUANO
    Some(Setting::PauseWithRec),
    Some(Setting::MuteWhileRecording),
    Some(Setting::Speaker),
    Some(Setting::CellsOnWeakUsb),
    Some(Setting::ClockFromRemote),
    None, // PHONE_REMOTE
    None, // Reserved
    Some(Setting::FasterReturn),
    Some(Setting::LaterLowGain),
    Some(Setting::BacklightOff),
    Some(Setting::DebugInfo),
    Some(Setting::DrawOnInput),
    Some(Setting::Mark(CallKind::Bat)),
    Some(Setting::Mark(CallKind::Tone)),
    Some(Setting::Mark(CallKind::Audible)),
    Some(Setting::Mark(CallKind::Broadband)),
    Some(Setting::PhoneCode),
    Some(Setting::Mono),
    Some(Setting::LongPreRec),
];
const GUANO: usize = 1;
const PHONE_REMOTE: usize = 7;
/// Reported, and not changed over a link: a phone must not turn the link's own lock on or off.
const PHONE_CODE: usize = 18;

// The numbers of the settings that are not switches.
const LOWEST_BAT_CALL: usize = 32;
const AUTO_VOLUME: usize = 33;
const LISTEN_TO: usize = 34;
const HET_TUNING: usize = 35;
// 36 is reserved: it was the Older COMB's tuning.
const FD_DIVISION: usize = 37;
const TE_FACTOR: usize = 38;
/// From B316.
const PITCH_FACTOR: usize = 39;

/// What Listen to can be, by number. The second and third of each are the left and right of the
/// host's mix, or the first and second input.
const LISTEN: [(Feed, MonitorSource); 6] = [
    (Feed::Mix, MonitorSource::Both),
    (Feed::Mix, MonitorSource::First),
    (Feed::Mix, MonitorSource::Second),
    (Feed::Inputs, MonitorSource::Both),
    (Feed::Inputs, MonitorSource::First),
    (Feed::Inputs, MonitorSource::Second),
];

fn listen_number(choice: (Feed, MonitorSource)) -> u8 {
    LISTEN.iter().position(|&c| c == choice).unwrap_or(0) as u8
}

impl BatApp<'_> {
    /// Every setting's value, then which settings this host offers, each in the 8 bytes of a
    /// reply.
    #[inline(never)]
    pub fn link_settings(&self) -> [[u8; 8]; 2] {
        let (mut on, mut offered) = (0u32, 0u32);
        for (number, switch) in SWITCHES.iter().enumerate() {
            let (state, shown) = match *switch {
                Some(setting) => (self.switch_state(setting) == Some(true), self.shows(setting)),
                None if number == GUANO => (self.guano, self.guano_available),
                None if number == PHONE_REMOTE => (self.remote.on, self.remote.available),
                // Reserved: off, and not offered.
                None => (false, false),
            };
            on |= (state as u32) << number;
            offered |= (shown as u32) << number;
        }
        let [_, a, b, c] = on.to_be_bytes();
        let steps = self.min_bat_index as u8
            | (self.level.volume() as u8) << 3
            | listen_number((self.feed(), self.source())) << 5;
        let [h, l] = ((self.het_lo_hz() / 100.0) as u16).to_be_bytes();
        // Byte 6 was the Older COMB's tuning, and 0 from B312 to B315.
        let values = [a, b, c, steps, h, l, self.pitch_index as u8, self.fd_index as u8 | (self.te_index as u8) << 4];

        let [_, a, b, c] = offered.to_be_bytes();
        let (choices, count) = self.listen_choices();
        let mut listen = (self.cpu_test.running as u8) << 7;
        for &choice in choices.iter().take(count) {
            listen |= 1 << listen_number(choice);
        }
        let mut offers = [a, b, c, listen, 0, 0, 0, 0];
        for (i, name) in self.inputs.iter().enumerate() {
            for (j, &byte) in name.map_or("", |name| name.short).as_bytes().iter().take(2).enumerate() {
                offers[4 + 2 * i + j] = byte;
            }
        }
        [values, offers]
    }

    /// Change the setting with this number. A value past a setting's range gives the nearest one,
    /// and a setting this host does not offer, or any setting during the CPU test, stays as it is.
    #[inline(never)]
    pub fn set_link_setting(&mut self, number: u8, value: u16) {
        if self.cpu_test.running {
            return;
        }
        let (number, on) = (number as usize, value != 0);
        // The steps from the current choice of a list to this value.
        let steps = |now: usize, count: usize| (value as usize).min(count - 1) as i32 - now as i32;
        match number {
            GUANO if self.guano_available => self.guano = on,
            PHONE_REMOTE if self.remote.available => self.set_remote_on(on),
            PHONE_CODE => {}
            LOWEST_BAT_CALL => {
                self.change_setting(Setting::LowestBatCall, steps(self.min_bat_index, MIN_BAT_KHZ.len()));
            }
            AUTO_VOLUME => {
                self.change_setting(Setting::AutoLevel, steps(self.level.volume() as usize, AutoVolume::ALL.len()));
            }
            LISTEN_TO => self.listen_to(value),
            HET_TUNING => self.set_het_lo(value as f32 * 100.0),
            FD_DIVISION => {
                self.fd_index = (value as usize).min(FD_DIVISIONS.len() - 1);
                self.apply_settings();
            }
            TE_FACTOR => {
                self.te_index = (value as usize).min(TE_FACTORS.len() - 1);
                self.apply_settings();
            }
            PITCH_FACTOR => {
                self.pitch_index = (value as usize).min(PITCH_FACTORS.len() - 1);
                self.apply_settings();
            }
            _ => {
                if let Some(Some(setting)) = SWITCHES.get(number).copied()
                    && self.shows(setting)
                {
                    self.change_setting(setting, if on { 1 } else { -1 });
                }
            }
        }
    }

    /// Choose what is heard by its place in `LISTEN`, if it is offered now.
    fn listen_to(&mut self, number: u16) {
        let Some(wanted) = LISTEN.get(number as usize) else { return };
        let (choices, count) = self.listen_choices();
        let place = |choice| choices.iter().take(count).position(|&c| c == choice);
        if let Some(to) = place(*wanted) {
            let one_input = self.feed() == Feed::Inputs && self.inputs[1].is_none();
            let source = if one_input { MonitorSource::First } else { self.source() };
            let from = place((self.feed(), source)).unwrap_or(count);
            self.change_setting(Setting::ListenTo, to as i32 - from as i32);
        }
    }
}
