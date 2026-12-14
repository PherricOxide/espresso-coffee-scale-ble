#![no_std]
#![doc = include_str!("../README.md")]
#![warn(missing_docs)]

mod checksum;
mod command;
mod error;
mod frame;
pub mod gatt;
mod notification;
#[cfg(kani)]
mod verification;
mod weight;

pub use checksum::xor_checksum;
pub use command::{Command, DisplaySettings, HeartbeatRequirement, TimerAction};
pub use error::DecodeError;
pub use notification::{
    BatteryPercent, Button, ButtonPress, FirmwareVersion, Notification, Packet, PowerSource, Press,
    Status,
};
pub use weight::{Stability, Timestamp, Weight, WeightReading, WeightUnit};

use core::time::Duration;

/// First byte of every frame in both directions: the model identifier of the Decent Scale.
///
/// Encoders write it; decoders do not check it, because apps ignore it and find a scale by its
/// advertised name instead.
///
/// Source: <https://decentespresso.com/decentscale_api> ("Packet structure").
pub const MODEL_BYTE: u8 = 0x03;

/// Length in bytes of every command (app to scale) and of every notification except
/// timestamped weight readings.
pub const FRAME_LEN: usize = 7;

/// Length in bytes of a weight notification carrying a [`Timestamp`] (scale firmware v1.2+).
pub const TIMESTAMPED_WEIGHT_FRAME_LEN: usize = 10;

/// If an app opted into heartbeats (see [`HeartbeatRequirement::Required`]), a scale may drop
/// the connection when no [`Command::Heartbeat`] arrives within this interval.
pub const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(5);
