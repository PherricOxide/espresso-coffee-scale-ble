//! Property-based tests: proptest generates hundreds of inputs per property, and shrinks any
//! failure to a minimal counterexample, which it records in `proptest-regressions/`.

use espresso_coffee_scale_ble::{
    BatteryPercent, Button, ButtonPress, Command, DecodeError, DisplaySettings, FRAME_LEN,
    FirmwareVersion, HeartbeatRequirement, Notification, PowerSource, Press, Stability, Status,
    TimerAction, Timestamp, Weight, WeightReading, WeightUnit,
};
use proptest::prelude::*;

/// The first byte of every frame, from the protocol documentation. Written out here rather
/// than taken from the crate, so the tests check the crate against the documentation.
const MODEL_BYTE: u8 = 0x03;

/// The protocol's checksum: the XOR of every byte before it. Written out here rather than
/// taken from the crate, for the same reason.
fn xor_checksum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |checksum, byte| checksum ^ byte)
}

fn heartbeat() -> impl Strategy<Value = HeartbeatRequirement> {
    prop_oneof![
        Just(HeartbeatRequirement::NotRequired),
        Just(HeartbeatRequirement::Required)
    ]
}

fn weight_unit() -> impl Strategy<Value = WeightUnit> {
    prop_oneof![Just(WeightUnit::Grams), Just(WeightUnit::Ounces)]
}

fn command() -> impl Strategy<Value = Command> {
    prop_oneof![
        (any::<u8>(), heartbeat())
            .prop_map(|(counter, heartbeat)| Command::Tare { counter, heartbeat }),
        (any::<bool>(), any::<bool>(), weight_unit(), heartbeat()).prop_map(
            |(weight_shown, timer_shown, weight_unit, heartbeat)| {
                Command::SetDisplay(DisplaySettings {
                    weight_shown,
                    timer_shown,
                    weight_unit,
                    heartbeat,
                })
            }
        ),
        Just(Command::PowerOff),
        Just(Command::Heartbeat),
        prop_oneof![
            Just(TimerAction::Start),
            Just(TimerAction::Stop),
            Just(TimerAction::Reset)
        ]
        .prop_map(Command::Timer),
    ]
}

fn timestamp() -> impl Strategy<Value = Timestamp> {
    (any::<u8>(), 0..60_u8, 0..10_u8).prop_map(|(minutes, seconds, deciseconds)| {
        Timestamp::new(minutes, seconds, deciseconds).expect("fields generated in range")
    })
}

fn notification() -> impl Strategy<Value = Notification> {
    let stability = prop_oneof![Just(Stability::Stable), Just(Stability::Changing)];
    let power = prop_oneof![
        Just(PowerSource::Usb),
        (0..=100_u8)
            .prop_map(|percent| PowerSource::Battery(BatteryPercent::new(percent).unwrap())),
    ];
    prop_oneof![
        (any::<i16>(), stability, proptest::option::of(timestamp())).prop_map(
            |(decigrams, stability, timestamp)| {
                Notification::Weight(WeightReading {
                    weight: Weight::from_decigrams(decigrams),
                    stability,
                    timestamp,
                })
            }
        ),
        (
            prop_oneof![Just(Button::Circle), Just(Button::Square)],
            prop_oneof![Just(Press::Short), Just(Press::Long)]
        )
            .prop_map(|(button, press)| Notification::Button(ButtonPress { button, press })),
        any::<u8>().prop_map(|counter| Notification::TareAck { counter }),
        (weight_unit(), power, any::<u8>()).prop_map(|(weight_unit, power, firmware)| {
            Notification::Status(Status {
                weight_unit,
                power,
                firmware: FirmwareVersion(firmware),
            })
        }),
    ]
}

/// The notification encoded as 7 bytes: a weight reading loses its timestamp. Mapping, rather
/// than rejecting 10-byte frames, keeps large runs (`PROPTEST_CASES=2000000`) under proptest's
/// limit on rejected inputs.
fn without_timestamp(notification: Notification) -> Notification {
    match notification {
        Notification::Weight(reading) => Notification::Weight(WeightReading {
            timestamp: None,
            ..reading
        }),
        other => other,
    }
}

/// Mostly-valid frames: a valid frame with a few bytes overwritten, so the decoders' deeper
/// branches are reached far more often than with uniformly random bytes. Half of them get a
/// new checksum, so they get past checksum verification to the field checks.
fn mutated_frame() -> impl Strategy<Value = Vec<u8>> {
    let valid = prop_oneof![
        command().prop_map(|command| command.encode().to_vec()),
        notification().prop_map(|notification| notification.encode().to_vec()),
    ];
    (
        valid,
        proptest::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 0..3),
        any::<bool>(),
    )
        .prop_map(|(mut frame, overwrites, reseal)| {
            for (index, byte) in overwrites {
                let at = index.index(frame.len());
                frame[at] = byte;
            }
            if reseal {
                let (checksum, body) = frame.split_last_mut().expect("frames are not empty");
                *checksum = xor_checksum(body);
            }
            frame
        })
}

proptest! {
    #[test]
    fn encode_and_decode_given_any_command_round_trips(command in command()) {
        prop_assert_eq!(Command::decode(&command.encode()), Ok(command));
    }

    #[test]
    fn encode_and_decode_given_any_notification_round_trips(notification in notification()) {
        prop_assert_eq!(Notification::decode(&notification.encode()), Ok(notification));
    }

    #[test]
    fn encode_given_any_message_writes_the_model_byte_and_a_valid_checksum(
        frame in prop_oneof![
            command().prop_map(|command| command.encode().to_vec()),
            notification().prop_map(|notification| notification.encode().to_vec()),
        ]
    ) {
        let (body, checksum) = frame.split_at(frame.len() - 1);
        prop_assert_eq!(body[0], MODEL_BYTE);
        prop_assert_eq!(xor_checksum(body), checksum[0]);
    }

    /// Decoding never panics, and whatever decodes re-encodes to a frame that decodes to the
    /// same message.
    #[test]
    fn decode_given_any_bytes_is_total_and_canonical(
        bytes in prop_oneof![proptest::collection::vec(any::<u8>(), 0..16), mutated_frame()]
    ) {
        if let Ok(command) = Command::decode(&bytes) {
            prop_assert_eq!(Command::decode(&command.encode()), Ok(command));
        }
        if let Ok(notification) = Notification::decode(&bytes) {
            prop_assert_eq!(Notification::decode(&notification.encode()), Ok(notification));
        }
    }

    /// An XOR checksum catches every single-bit error in a 7-byte frame.
    #[test]
    fn command_decode_given_a_single_bit_error_reports_a_checksum_mismatch(
        command in command(), byte_index in 0..FRAME_LEN, bit in 0..8_u32
    ) {
        let mut frame = command.encode();
        frame[byte_index] ^= 1 << bit;
        let decoded = Command::decode(&frame);
        prop_assert!(
            matches!(decoded, Err(DecodeError::ChecksumMismatch { .. })),
            "decoded {:?}",
            decoded
        );
    }

    /// The same for 7-byte notifications; 10-byte ones have no verified checksum.
    #[test]
    fn notification_decode_given_a_single_bit_error_reports_a_checksum_mismatch(
        notification in notification().prop_map(without_timestamp),
        byte_index in 0..FRAME_LEN,
        bit in 0..8_u32
    ) {
        let mut frame = notification.encode().to_vec();
        prop_assert_eq!(frame.len(), FRAME_LEN);
        frame[byte_index] ^= 1 << bit;
        let decoded = Notification::decode(&frame);
        prop_assert!(
            matches!(decoded, Err(DecodeError::ChecksumMismatch { .. })),
            "decoded {:?}",
            decoded
        );
    }

    /// `from_grams` agrees with `std`'s `f32::round`, which the `no_std` crate cannot call.
    /// Any `f32` covers NaN, infinities and saturation; the other strategies cover the
    /// representable range and the halves where rounding is decided.
    #[test]
    fn from_grams_given_any_grams_matches_std_rounding(
        grams in prop_oneof![
            any::<f32>(),
            -3300.0_f32..=3300.0,
            any::<i16>().prop_map(|decigrams| (f32::from(decigrams) + 0.5) / 10.0),
        ]
    ) {
        let scaled = grams * 10.0;
        #[allow(clippy::cast_possible_truncation, reason = "`as` saturates, as intended")]
        let expected = if scaled.is_nan() { 0 } else { scaled.round() as i16 };
        prop_assert_eq!(Weight::from_grams(grams).decigrams(), expected);
    }

    #[test]
    fn grams_and_from_grams_given_any_weight_round_trip(decigrams in any::<i16>()) {
        let weight = Weight::from_decigrams(decigrams);
        prop_assert_eq!(Weight::from_grams(weight.grams()), weight);
    }

    #[test]
    fn fmt_given_any_weight_shows_the_exact_decigrams(decigrams in any::<i16>()) {
        let shown = Weight::from_decigrams(decigrams).to_string();
        let number = shown.strip_suffix(" g").unwrap();
        prop_assert_eq!(number.replace('.', "").parse::<i32>().unwrap(), i32::from(decigrams));
    }

    #[test]
    fn from_deciseconds_wrapping_given_any_input_wraps_every_256_minutes(total_deciseconds in any::<u32>()) {
        let timestamp = Timestamp::from_deciseconds_wrapping(total_deciseconds);
        prop_assert_eq!(timestamp.as_deciseconds(), total_deciseconds % (256 * 600));
        prop_assert!(Timestamp::new(timestamp.minutes(), timestamp.seconds(), timestamp.deciseconds()).is_some());
    }
}
