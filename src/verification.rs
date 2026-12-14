//! Kani proof harnesses. Run with `cargo kani -p espresso-coffee-scale-ble`.
//!
//! Unlike a test, which runs a function on some inputs, a harness asks Kani to prove its
//! assertions for *every* value `kani::any()` can take. Kani compiles the code to a logic
//! formula and hands it to a SAT solver (CBMC), which either proves the assertions or returns
//! a concrete counterexample. It also checks every harness for panics, arithmetic overflow
//! and out-of-bounds indexing without being asked.

use crate::checksum::xor_checksum;
use crate::{
    BatteryPercent, Command, DecodeError, FRAME_LEN, Notification, TIMESTAMPED_WEIGHT_FRAME_LEN,
    Timestamp, Weight,
};

impl kani::Arbitrary for Timestamp {
    fn any() -> Self {
        let timestamp = Self::new(kani::any(), kani::any(), kani::any());
        kani::assume(timestamp.is_some());
        timestamp.unwrap()
    }
}

impl kani::Arbitrary for BatteryPercent {
    fn any() -> Self {
        let percent = Self::new(kani::any());
        kani::assume(percent.is_some());
        percent.unwrap()
    }
}

/// A byte slice of any length up to `MAX` with any contents.
fn any_bytes<const MAX: usize>(storage: &mut [u8; MAX]) -> &[u8] {
    *storage = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= MAX);
    &storage[..len]
}

/// Longer than any frame, so length handling is covered.
const MAX_INPUT_LEN: usize = TIMESTAMPED_WEIGHT_FRAME_LEN + 2;

#[kani::proof]
#[kani::unwind(13)]
fn command_decode_given_any_bytes_is_total_and_canonical() {
    let mut storage = [0; MAX_INPUT_LEN];
    let bytes = any_bytes(&mut storage);
    if let Ok(command) = Command::decode(bytes) {
        assert_eq!(Command::decode(&command.encode()), Ok(command));
    }
}

#[kani::proof]
#[kani::unwind(13)]
fn notification_decode_given_any_bytes_is_total_and_canonical() {
    let mut storage = [0; MAX_INPUT_LEN];
    let bytes = any_bytes(&mut storage);
    if let Ok(notification) = Notification::decode(bytes) {
        assert_eq!(
            Notification::decode(&notification.encode()),
            Ok(notification)
        );
    }
}

#[kani::proof]
#[kani::unwind(8)]
fn encode_and_decode_given_any_command_round_trips() {
    let command: Command = kani::any();
    assert_eq!(Command::decode(&command.encode()), Ok(command));
}

#[kani::proof]
#[kani::unwind(11)]
fn encode_and_decode_given_any_notification_round_trips() {
    let notification: Notification = kani::any();
    let packet = notification.encode();
    let (body, checksum) = packet.split_at(packet.len() - 1);
    assert_eq!(xor_checksum(body), checksum[0]);
    assert_eq!(Notification::decode(&packet), Ok(notification));
}

/// The checksum catches every single-bit error in every command.
#[kani::proof]
#[kani::unwind(8)]
fn command_decode_given_a_single_bit_error_reports_a_checksum_mismatch() {
    let command: Command = kani::any();
    let byte_index: usize = kani::any();
    let bit: u32 = kani::any();
    kani::assume(byte_index < FRAME_LEN && bit < 8);
    let mut frame = command.encode();
    frame[byte_index] ^= 1 << bit;
    assert!(matches!(
        Command::decode(&frame),
        Err(DecodeError::ChecksumMismatch { .. })
    ));
}

/// The checksum catches every single-bit error in every 7-byte notification. 10-byte ones
/// have no verified checksum.
#[kani::proof]
#[kani::unwind(11)]
fn notification_decode_given_a_single_bit_error_reports_a_checksum_mismatch() {
    let notification: Notification = kani::any();
    let byte_index: usize = kani::any();
    let bit: u32 = kani::any();
    kani::assume(byte_index < FRAME_LEN && bit < 8);
    let packet = notification.encode();
    kani::assume(packet.len() == FRAME_LEN);
    let mut frame = [0; FRAME_LEN];
    frame.copy_from_slice(&packet);
    frame[byte_index] ^= 1 << bit;
    assert!(matches!(
        Notification::decode(&frame),
        Err(DecodeError::ChecksumMismatch { .. })
    ));
}

/// `from_grams` rounds to the nearest tenth, halves away from zero, saturating, with NaN as 0.
/// This states rounding as a property rather than calling `f32::round`, which `no_std` lacks.
#[kani::proof]
fn from_grams_given_any_grams_rounds_to_the_nearest_tenth() {
    let grams: f32 = kani::any();
    let decigrams = f32::from(Weight::from_grams(grams).decigrams());
    let scaled = grams * 10.0;
    if scaled.is_nan() {
        assert!(decigrams == 0.0);
    } else {
        let target = scaled.clamp(f32::from(i16::MIN), f32::from(i16::MAX));
        let error = decigrams - target;
        assert!(error.abs() <= 0.5);
        if error.abs() == 0.5 {
            assert!(
                decigrams.abs() > target.abs(),
                "a half rounds away from zero"
            );
        }
    }
}

#[kani::proof]
fn from_deciseconds_wrapping_given_any_input_wraps_every_256_minutes() {
    let total_deciseconds: u32 = kani::any();
    let timestamp = Timestamp::from_deciseconds_wrapping(total_deciseconds);
    assert_eq!(timestamp.as_deciseconds(), total_deciseconds % (256 * 600));
    assert!(timestamp.seconds() < 60 && timestamp.deciseconds() < 10);
}
