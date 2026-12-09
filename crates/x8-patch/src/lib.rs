//! The parts of the X8 patch that have no firmware addresses, so `cargo test -p x8-patch` can run
//! their tests on the host. The patch itself is the `x8-patch` binary (src/main.rs).

#![cfg_attr(not(test), no_std)]

pub mod card;
pub mod clock_record;
pub mod entry_times;
pub mod file_mask;
pub mod gain_paths;
pub mod handoff;
pub mod link_lock;
pub mod link_picture;
pub mod link_read;
pub mod phone_stream;
pub mod power_source;
pub mod prerec;
pub mod redraw;
pub mod rings;
pub mod take_guano;
pub mod usb_audio;
pub mod wide;
