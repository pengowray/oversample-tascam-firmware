//! Settings kept across power-off: what one app packs, a new app loads.

use super::*;

#[test]
fn a_new_app_loads_what_another_saved() {
    let mut storage = vec![0.0f32; 1024];
    let mut app = BatApp::new(FS, &mut storage, buffers());
    app.set_remote_available(true);
    app.set_mode(Mode::Comb);
    app.set_het_lo(52_300.0);
    app.set_comb_first(31_000.0);
    app.change_setting(Setting::LowestBatCall, 2);
    app.set_auto_volume(AutoVolume::BatsOnly);
    app.set_marked(CallKind::Tone, true);
    app.set_mute_while_recording(true);
    app.set_speaker_switch(false);
    app.set_guano(false);
    app.set_phone_code_required(true);
    let saved = app.saved_settings();

    let mut storage = vec![0.0f32; 1024];
    let mut new = BatApp::new(FS, &mut storage, buffers());
    assert!(new.load_settings(&saved));
    assert_eq!(new.mode(), Mode::Comb);
    assert_eq!(new.het_lo_hz(), app.het_lo_hz());
    assert_eq!(new.lowest_bat_call_hz(), app.lowest_bat_call_hz());
    assert_eq!(new.auto_volume(), AutoVolume::BatsOnly);
    assert!(new.is_marked(CallKind::Tone) && new.is_marked(CallKind::Bat));
    assert!(new.mute_while_recording() && !new.speaker_switch() && !new.guano());
    assert!(new.phone_code_required());
    assert_eq!(new.phone_code(), app.phone_code());
    assert_eq!(new.saved_settings(), saved);
}

#[test]
fn zeros_and_damaged_bytes_change_nothing() {
    let mut storage = vec![0.0f32; 1024];
    let mut app = BatApp::new(FS, &mut storage, buffers());
    let defaults = app.saved_settings();
    assert!(!app.load_settings(&[0; SAVED_BYTES]));
    let mut damaged = defaults;
    damaged[1] ^= 0x10;
    assert!(!app.load_settings(&damaged));
    let mut other_version = defaults;
    other_version[0] = 9;
    assert!(!app.load_settings(&other_version));
    assert_eq!(app.saved_settings(), defaults);
}

#[test]
fn a_mode_the_host_does_not_offer_is_not_loaded() {
    let mut storage = vec![0.0f32; 1024];
    let mut app = BatApp::new(FS, &mut storage, buffers());
    app.set_mode(Mode::Pitch);
    let saved = app.saved_settings();
    let mut storage = vec![0.0f32; 1024];
    let mut new = BatApp::new(FS, &mut storage, buffers());
    new.set_modes(&Mode::WITHOUT_PITCH);
    assert!(new.load_settings(&saved));
    assert_eq!(new.mode(), Mode::Het);
}

#[test]
fn the_saved_phone_code_is_given_only_while_the_switch_is_on() {
    let mut storage = vec![0.0f32; 1024];
    let mut app = BatApp::new(FS, &mut storage, buffers());
    assert_eq!(crate::saved_phone_code(&app.saved_settings()), None);
    assert_eq!(crate::saved_phone_code(&[0; 16]), None);
    app.set_phone_code(*b"493817");
    assert_eq!(crate::saved_phone_code(&app.saved_settings()), None);
    app.set_phone_code_required(true);
    let saved = app.saved_settings();
    assert_eq!(crate::saved_phone_code(&saved), Some(*b"493817"));
    let mut damaged = saved;
    damaged[9] ^= 1;
    assert_eq!(crate::saved_phone_code(&damaged), None);
}

/// The two gain path switches go in the top bits of byte 14, beside Auto volume, and bytes saved
/// by a build before them (version 1) still load, with both switches off.
#[test]
fn the_gain_path_switches_are_kept_and_version_1_still_loads() {
    let mut storage = vec![0.0f32; 1024];
    let mut app = BatApp::new(FS, &mut storage, buffers());
    app.set_gain_switch_available(true);
    app.set_auto_volume(AutoVolume::BatsOnly);
    app.change_setting(Setting::FasterReturn, 1);
    app.change_setting(Setting::LaterLowGain, 1);
    assert!(app.faster_return() && app.later_low_gain());
    let saved = app.saved_settings();
    let mut storage = vec![0.0f32; 1024];
    let mut new = BatApp::new(FS, &mut storage, buffers());
    assert!(!new.faster_return() && !new.later_low_gain());
    assert!(new.load_settings(&saved));
    assert!(new.faster_return() && new.later_low_gain());
    assert_eq!(new.auto_volume(), AutoVolume::BatsOnly);

    // Version 1's layout: the same bytes with nothing in byte 14's top bits.
    let mut old = saved;
    old[0] = 1;
    old[14] &= 3;
    old[15] = !old[..15].iter().fold(0u8, |sum, b| sum.wrapping_add(*b));
    let mut storage = vec![0.0f32; 1024];
    let mut new = BatApp::new(FS, &mut storage, buffers());
    assert!(new.load_settings(&old));
    assert!(!new.faster_return() && !new.later_low_gain());
    assert_eq!(new.auto_volume(), AutoVolume::BatsOnly);
}

/// The tuned COMB's switch is bit 2 of byte 14, which earlier builds always saved as 0 and ignore.
#[test]
fn the_tuned_comb_switch_is_kept_and_bytes_from_before_it_load_with_it_off() {
    let mut storage = vec![0.0f32; 1024];
    let mut app = BatApp::new(FS, &mut storage, buffers());
    app.set_auto_volume(AutoVolume::On);
    let before = app.saved_settings();
    app.change_setting(Setting::TunedComb, 1);
    app.set_comb_first(31_000.0);
    let saved = app.saved_settings();
    assert_eq!(saved[14], before[14] | 4);
    let mut storage = vec![0.0f32; 1024];
    let mut new = BatApp::new(FS, &mut storage, buffers());
    assert!(!new.tuned_comb());
    assert!(new.load_settings(&saved));
    assert!(new.tuned_comb());
    assert_eq!((new.auto_volume(), new.comb_first_hz), (AutoVolume::On, 31_000.0));
    assert!(new.load_settings(&before));
    assert!(!new.tuned_comb());
}
