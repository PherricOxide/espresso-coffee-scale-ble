use core::ops::Deref;

use crate::frame::{Field, Frame, Layout, checked_frame, unknown_message_type};
use crate::weight::{Stability, Timestamp, Weight, WeightReading, WeightUnit};
use crate::{DecodeError, FRAME_LEN, TIMESTAMPED_WEIGHT_FRAME_LEN};

/// A message the scale sends on its
/// [notify characteristic](crate::gatt::NOTIFY_CHARACTERISTIC_UUID16).
///
/// ```
/// use espresso_coffee_scale_ble::{Notification, Stability, Weight, WeightReading};
///
/// // 194.0 g, from the official documentation's examples
/// let frame = [0x03, 0xCE, 0x07, 0x94, 0x00, 0x00, 0x5E];
/// let Ok(Notification::Weight(reading)) = Notification::decode(&frame) else { panic!() };
/// assert_eq!(reading.weight, Weight::from_grams(194.0));
/// assert_eq!(reading.stability, Stability::Stable);
/// assert_eq!(Notification::Weight(reading).encode(), frame);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Notification {
    /// A weight reading, sent about ten times per second.
    Weight(WeightReading),
    /// A button on the scale was pressed while an app was connected.
    Button(ButtonPress),
    /// The scale tared in response to [`Command::Tare`](crate::Command::Tare).
    TareAck {
        /// The counter of the tare command being acknowledged.
        counter: u8,
    },
    /// Reply to [`Command::SetDisplay`](crate::Command::SetDisplay).
    Status(Status),
}

/// A press of one of the scale's buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub struct ButtonPress {
    /// Which button.
    pub button: Button,
    /// How long it was held.
    pub press: Press,
}

/// The two buttons of a Decent Scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Button {
    /// The left button, marked `O`. Conventionally tares.
    Circle,
    /// The right button, marked `[]`. Conventionally starts and stops the timer.
    Square,
}

/// How long a button was held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Press {
    /// A tap.
    Short,
    /// A press held down.
    Long,
}

/// The scale's display unit, power source and firmware, sent after
/// [`Command::SetDisplay`](crate::Command::SetDisplay).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub struct Status {
    /// The unit the display shows.
    pub weight_unit: WeightUnit,
    /// Whether the scale runs on battery or USB power.
    pub power: PowerSource,
    /// The scale's firmware version.
    pub firmware: FirmwareVersion,
}

/// What powers the scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum PowerSource {
    /// Running on battery with this charge.
    Battery(BatteryPercent),
    /// Running on USB power.
    Usb,
}

/// A battery charge from 0 to 100 percent.
///
/// The original Decent Scale always reports 100 % because of a circuit board limitation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BatteryPercent(u8);

impl BatteryPercent {
    /// A full battery, which the original Decent Scale always reports.
    pub const FULL: Self = Self(100);

    /// The charge `percent`, or `None` if it exceeds 100.
    #[must_use]
    pub const fn new(percent: u8) -> Option<Self> {
        if percent <= Self::FULL.0 {
            Some(Self(percent))
        } else {
            None
        }
    }

    /// The charge in percent, `0..=100`.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

/// The firmware version byte of a [`Status`]. Any byte is accepted because clones and newer
/// scales report values the documentation does not list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub struct FirmwareVersion(pub u8);

impl FirmwareVersion {
    /// Firmware v1.0.
    pub const V1_0: Self = Self(0xFE);
    /// Firmware v1.1, which added ounces and fixed dropped commands.
    pub const V1_1: Self = Self(0x02);
    /// Firmware v1.2, which added power off and timestamped weight readings.
    pub const V1_2: Self = Self(0x03);
}

/// An encoded [`Notification`]: 7 bytes, or 10 for a timestamped weight reading.
///
/// Dereferences to the frame's bytes, and compares equal to a byte array holding them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Packet(PacketFrame);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum PacketFrame {
    Short([u8; FRAME_LEN]),
    Timestamped([u8; TIMESTAMPED_WEIGHT_FRAME_LEN]),
}

impl Deref for Packet {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match &self.0 {
            PacketFrame::Short(bytes) => bytes,
            PacketFrame::Timestamped(bytes) => bytes,
        }
    }
}

impl AsRef<[u8]> for Packet {
    fn as_ref(&self) -> &[u8] {
        self
    }
}

impl<const LEN: usize> PartialEq<[u8; LEN]> for Packet {
    fn eq(&self, other: &[u8; LEN]) -> bool {
        **self == *other
    }
}

/// Frame layout of a [`Notification::Weight`], 7 bytes or, with a timestamp, 10. Its
/// message-type byte doubles as the [`Stability`].
enum WeightLayout {}

impl Layout for WeightLayout {
    const MESSAGE_TYPE: u8 = Self::STABLE;

    fn has_message_type(message_type: u8) -> bool {
        matches!(message_type, Self::STABLE | Self::CHANGING)
    }
}

impl WeightLayout {
    /// Values of [`WeightLayout::STABILITY`].
    const STABLE: u8 = 0xCE;
    const CHANGING: u8 = 0xCA;

    /// The message-type byte: [`WeightLayout::STABLE`] or [`WeightLayout::CHANGING`].
    const STABILITY: Field<Self> = Field::at(1);
    /// Big-endian decigrams.
    const WEIGHT: [Field<Self>; 2] = [Field::at(2), Field::at(3)];
    /// The timestamp fields exist only in the 10-byte form: in the 7-byte form, byte 6 is
    /// the checksum.
    const TIMESTAMP_MINUTES: Field<Self> = Field::at(4);
    const TIMESTAMP_SECONDS: Field<Self> = Field::at(5);
    const TIMESTAMP_DECISECONDS: Field<Self> = Field::at(6);
}

/// Frame layout of a [`Notification::Button`].
enum ButtonLayout {}

impl Layout for ButtonLayout {
    const MESSAGE_TYPE: u8 = 0xAA;
}

impl ButtonLayout {
    const BUTTON: Field<Self> = Field::at(2);
    const PRESS: Field<Self> = Field::at(3);
}

/// Frame layout of a [`Notification::TareAck`].
enum TareAckLayout {}

impl Layout for TareAckLayout {
    const MESSAGE_TYPE: u8 = 0x0F;
}

impl TareAckLayout {
    const COUNTER: Field<Self> = Field::at(2);
    /// Always holds [`TareAckLayout::MARKER_VALUE`].
    const MARKER: Field<Self> = Field::at(5);
    const MARKER_VALUE: u8 = 0xFE;
}

/// Frame layout of a [`Notification::Status`].
enum StatusLayout {}

impl Layout for StatusLayout {
    const MESSAGE_TYPE: u8 = 0x0A;
}

impl StatusLayout {
    const WEIGHT_UNIT: Field<Self> = Field::at(3);
    /// The battery percentage, or [`StatusLayout::USB_POWERED`].
    const POWER: Field<Self> = Field::at(4);
    const FIRMWARE: Field<Self> = Field::at(5);
    const USB_POWERED: u8 = 0xFF;
}

impl Notification {
    /// The frame for this notification, checksum included: 10 bytes for a weight reading with
    /// a timestamp, 7 bytes otherwise.
    #[must_use]
    pub fn encode(&self) -> Packet {
        match *self {
            Self::Weight(reading) => encode_weight(reading),
            Self::Button(ButtonPress { button, press }) => {
                let mut frame = Frame::<ButtonLayout>::new();
                frame.set(
                    ButtonLayout::BUTTON,
                    match button {
                        Button::Circle => 0x01,
                        Button::Square => 0x02,
                    },
                );
                frame.set(
                    ButtonLayout::PRESS,
                    match press {
                        Press::Short => 0x01,
                        Press::Long => 0x02,
                    },
                );
                Packet(PacketFrame::Short(frame.sealed()))
            }
            Self::TareAck { counter } => {
                let mut frame = Frame::<TareAckLayout>::new();
                frame.set(TareAckLayout::COUNTER, counter);
                frame.set(TareAckLayout::MARKER, TareAckLayout::MARKER_VALUE);
                Packet(PacketFrame::Short(frame.sealed()))
            }
            Self::Status(Status {
                weight_unit,
                power,
                firmware,
            }) => {
                let mut frame = Frame::<StatusLayout>::new();
                frame.set(StatusLayout::WEIGHT_UNIT, weight_unit.to_byte());
                frame.set(
                    StatusLayout::POWER,
                    match power {
                        PowerSource::Battery(percent) => percent.get(),
                        PowerSource::Usb => StatusLayout::USB_POWERED,
                    },
                );
                frame.set(StatusLayout::FIRMWARE, firmware.0);
                Packet(PacketFrame::Short(frame.sealed()))
            }
        }
    }

    /// Parses a frame received from the scale's notify characteristic.
    ///
    /// The first (model) byte is not checked. The checksum of a 10-byte timestamped weight
    /// reading is not verified either: implementations disagree on which bytes it covers and
    /// apps ignore it. See the crate documentation's interoperability notes. A 10-byte reading
    /// whose timestamp is out of range decodes without one.
    ///
    /// # Errors
    ///
    /// Returns a [`DecodeError`] unless `bytes` is a well-formed notification of a known type
    /// with documented field values.
    pub fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        if let Ok(timestamped) = <[u8; TIMESTAMPED_WEIGHT_FRAME_LEN]>::try_from(bytes) {
            return decode_timestamped_weight(timestamped);
        }
        let bytes = checked_frame(bytes)?;
        if let Some(frame) = Frame::<WeightLayout>::view(bytes) {
            return Ok(Self::Weight(WeightReading {
                weight: weight_of(&frame),
                stability: stability_of(&frame),
                timestamp: None,
            }));
        }
        if let Some(frame) = Frame::<ButtonLayout>::view(bytes) {
            return decode_button(&frame);
        }
        if let Some(frame) = Frame::<TareAckLayout>::view(bytes) {
            return match frame.get(TareAckLayout::MARKER) {
                TareAckLayout::MARKER_VALUE => Ok(Self::TareAck {
                    counter: frame.get(TareAckLayout::COUNTER),
                }),
                _ => Err(frame.invalid(TareAckLayout::MARKER)),
            };
        }
        if let Some(frame) = Frame::<StatusLayout>::view(bytes) {
            return decode_status(&frame);
        }
        Err(unknown_message_type(bytes))
    }
}

fn decode_button(frame: &Frame<ButtonLayout>) -> Result<Notification, DecodeError> {
    Ok(Notification::Button(ButtonPress {
        button: match frame.get(ButtonLayout::BUTTON) {
            0x01 => Button::Circle,
            0x02 => Button::Square,
            _ => return Err(frame.invalid(ButtonLayout::BUTTON)),
        },
        press: match frame.get(ButtonLayout::PRESS) {
            0x01 => Press::Short,
            0x02 => Press::Long,
            _ => return Err(frame.invalid(ButtonLayout::PRESS)),
        },
    }))
}

fn decode_status(frame: &Frame<StatusLayout>) -> Result<Notification, DecodeError> {
    Ok(Notification::Status(Status {
        weight_unit: WeightUnit::from_byte(frame.get(StatusLayout::WEIGHT_UNIT))
            .ok_or_else(|| frame.invalid(StatusLayout::WEIGHT_UNIT))?,
        power: match frame.get(StatusLayout::POWER) {
            StatusLayout::USB_POWERED => PowerSource::Usb,
            percent => PowerSource::Battery(
                BatteryPercent::new(percent).ok_or_else(|| frame.invalid(StatusLayout::POWER))?,
            ),
        },
        firmware: FirmwareVersion(frame.get(StatusLayout::FIRMWARE)),
    }))
}

fn encode_weight(reading: WeightReading) -> Packet {
    match reading.timestamp {
        None => Packet(PacketFrame::Short(
            weight_frame::<FRAME_LEN>(reading).sealed(),
        )),
        Some(timestamp) => {
            let mut frame = weight_frame::<TIMESTAMPED_WEIGHT_FRAME_LEN>(reading);
            frame.set(WeightLayout::TIMESTAMP_MINUTES, timestamp.minutes());
            frame.set(WeightLayout::TIMESTAMP_SECONDS, timestamp.seconds());
            frame.set(WeightLayout::TIMESTAMP_DECISECONDS, timestamp.deciseconds());
            Packet(PacketFrame::Timestamped(frame.sealed()))
        }
    }
}

/// A weight frame of `LEN` bytes carrying `reading`'s weight and stability, but no timestamp.
fn weight_frame<const LEN: usize>(reading: WeightReading) -> Frame<WeightLayout, LEN> {
    let mut frame = Frame::new();
    frame.set(
        WeightLayout::STABILITY,
        match reading.stability {
            Stability::Stable => WeightLayout::STABLE,
            Stability::Changing => WeightLayout::CHANGING,
        },
    );
    let [high, low] = WeightLayout::WEIGHT;
    let [weight_high, weight_low] = reading.weight.to_be_bytes();
    frame.set(high, weight_high);
    frame.set(low, weight_low);
    frame
}

fn decode_timestamped_weight(
    bytes: [u8; TIMESTAMPED_WEIGHT_FRAME_LEN],
) -> Result<Notification, DecodeError> {
    // Only weight readings come in 10 bytes.
    let frame = Frame::<WeightLayout, TIMESTAMPED_WEIGHT_FRAME_LEN>::view(bytes).ok_or(
        DecodeError::InvalidLength {
            actual: TIMESTAMPED_WEIGHT_FRAME_LEN,
        },
    )?;
    Ok(Notification::Weight(WeightReading {
        weight: weight_of(&frame),
        stability: stability_of(&frame),
        // Out of range, the timestamp is dropped rather than the reading: almost-decent-scale
        // firmware sends milliseconds truncated to a byte where deciseconds belong.
        timestamp: Timestamp::new(
            frame.get(WeightLayout::TIMESTAMP_MINUTES),
            frame.get(WeightLayout::TIMESTAMP_SECONDS),
            frame.get(WeightLayout::TIMESTAMP_DECISECONDS),
        ),
    }))
}

fn weight_of<const LEN: usize>(frame: &Frame<WeightLayout, LEN>) -> Weight {
    let [high, low] = WeightLayout::WEIGHT;
    Weight::from_be_bytes([frame.get(high), frame.get(low)])
}

fn stability_of<const LEN: usize>(frame: &Frame<WeightLayout, LEN>) -> Stability {
    if frame.get(WeightLayout::STABILITY) == WeightLayout::STABLE {
        Stability::Stable
    } else {
        Stability::Changing
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checksum::seal;

    /// Weight frames from the official documentation's examples.
    const MOCK_DOCUMENTED_WEIGHTS: [([u8; 7], i16); 4] = [
        ([0x03, 0xCE, 0x00, 0x00, 0x00, 0x00, 0xCD], 0),
        ([0x03, 0xCE, 0x00, 0x65, 0x00, 0x00, 0xA8], 101),
        ([0x03, 0xCE, 0x07, 0x94, 0x00, 0x00, 0x5E], 1940),
        ([0x03, 0xCE, 0x2B, 0xAC, 0x00, 0x00, 0x4A], 11180),
    ];

    /// The documentation's 705.9 g example reuses the checksum of its 194.0 g example.
    const MOCK_MISPRINTED_WEIGHT: [u8; 7] = [0x03, 0xCE, 0x1B, 0x93, 0x00, 0x00, 0x5E];

    /// Button frames from the official documentation's log excerpt.
    const MOCK_DOCUMENTED_BUTTONS: [([u8; 7], Button, Press); 4] = [
        (
            [0x03, 0xAA, 0x01, 0x01, 0x00, 0x00, 0xA9],
            Button::Circle,
            Press::Short,
        ),
        (
            [0x03, 0xAA, 0x01, 0x02, 0x00, 0x00, 0xAA],
            Button::Circle,
            Press::Long,
        ),
        (
            [0x03, 0xAA, 0x02, 0x01, 0x00, 0x00, 0xAA],
            Button::Square,
            Press::Short,
        ),
        (
            [0x03, 0xAA, 0x02, 0x02, 0x00, 0x00, 0xA9],
            Button::Square,
            Press::Long,
        ),
    ];

    /// Status reply from the documentation: grams, battery 100 %, firmware v1.1.
    const MOCK_DOCUMENTED_STATUS: [u8; 7] = [0x03, 0x0A, 0x00, 0x00, 0x64, 0x02, 0x6F];

    #[test]
    fn encode_and_decode_given_documented_weight_frames_match_their_weights() {
        for (frame, decigrams) in MOCK_DOCUMENTED_WEIGHTS {
            // arrange
            let expected = Notification::Weight(WeightReading {
                weight: Weight::from_decigrams(decigrams),
                stability: Stability::Stable,
                timestamp: None,
            });

            // act
            let decoded = Notification::decode(&frame);

            // assert
            assert_eq!(decoded, Ok(expected), "frame {frame:02x?}");
            assert_eq!(expected.encode(), frame);
        }
    }

    #[test]
    fn decode_given_the_documentations_misprinted_weight_errors() {
        // act
        let decoded = Notification::decode(&MOCK_MISPRINTED_WEIGHT);

        // assert
        assert_eq!(
            decoded,
            Err(DecodeError::ChecksumMismatch {
                expected: 0x45,
                actual: 0x5E
            })
        );
    }

    #[test]
    fn encode_and_decode_given_documented_button_frames_match_their_presses() {
        for (frame, button, press) in MOCK_DOCUMENTED_BUTTONS {
            // arrange
            let expected = Notification::Button(ButtonPress { button, press });

            // act
            let decoded = Notification::decode(&frame);

            // assert
            assert_eq!(decoded, Ok(expected), "frame {frame:02x?}");
            assert_eq!(expected.encode(), frame);
        }
    }

    #[test]
    fn decode_given_the_documented_status_returns_it() {
        // act
        let decoded = Notification::decode(&MOCK_DOCUMENTED_STATUS);

        // assert
        assert_eq!(
            decoded,
            Ok(Notification::Status(Status {
                weight_unit: WeightUnit::Grams,
                power: PowerSource::Battery(BatteryPercent::FULL),
                firmware: FirmwareVersion::V1_1,
            }))
        );
    }

    #[test]
    fn decode_given_the_documentations_misprinted_usb_status_errors() {
        // arrange: the documentation's USB-power status example
        let misprinted_status = [0x03, 0x0A, 0x00, 0x00, 0xFF, 0x0A, 0xC7];

        // act
        let decoded = Notification::decode(&misprinted_status);

        // assert
        assert_eq!(
            decoded,
            Err(DecodeError::ChecksumMismatch {
                expected: 0xFC,
                actual: 0xC7
            })
        );
    }

    #[test]
    fn encode_and_decode_given_a_tare_ack_round_trips() {
        // arrange
        let ack = Notification::TareAck { counter: 0xFD };

        // act
        let frame = ack.encode();

        // assert
        assert_eq!(frame, [0x03, 0x0F, 0xFD, 0x00, 0x00, 0xFE, 0x0F]);
        assert_eq!(Notification::decode(&frame), Ok(ack));
    }

    #[test]
    fn encode_and_decode_given_a_timestamped_weight_round_trips_ignoring_the_checksum() {
        // arrange: the documentation's "10.1 g at 1:02.4" example, whose checksum only
        // covers the first four bytes
        let documented = [0x03, 0xCE, 0x00, 0x65, 0x01, 0x02, 0x04, 0x00, 0x00, 0xA8];
        let expected = Notification::Weight(WeightReading {
            weight: Weight::from_decigrams(101),
            stability: Stability::Stable,
            timestamp: Timestamp::new(1, 2, 4),
        });

        // act
        let decoded = Notification::decode(&documented);

        // assert
        assert_eq!(decoded, Ok(expected));
        assert_eq!(Notification::decode(&expected.encode()), Ok(expected));
    }

    #[test]
    fn encode_and_decode_given_usb_or_battery_status_round_trips() {
        // arrange
        let on_usb = Notification::Status(Status {
            weight_unit: WeightUnit::Ounces,
            power: PowerSource::Usb,
            firmware: FirmwareVersion::V1_2,
        });
        let on_battery = Notification::Status(Status {
            weight_unit: WeightUnit::Grams,
            power: PowerSource::Battery(BatteryPercent::new(57).unwrap()),
            firmware: FirmwareVersion::V1_0,
        });

        // act
        let frames = [on_usb.encode(), on_battery.encode()];

        // assert
        assert_eq!(frames[0], seal([0x03, 0x0A, 0x00, 0x01, 0xFF, 0x03, 0]));
        assert_eq!(frames[1], seal([0x03, 0x0A, 0x00, 0x00, 57, 0xFE, 0]));
        assert_eq!(Notification::decode(&frames[0]), Ok(on_usb));
        assert_eq!(Notification::decode(&frames[1]), Ok(on_battery));
    }

    #[test]
    fn battery_percent_new_given_a_percent_accepts_only_0_to_100() {
        // act
        let percents = [0, 100, 101, 255].map(BatteryPercent::new);

        // assert
        assert_eq!(
            percents.map(|percent| percent.map(BatteryPercent::get)),
            [Some(0), Some(100), None, None]
        );
    }

    #[test]
    fn encode_and_decode_given_a_changing_weight_round_trips_with_or_without_a_timestamp() {
        // arrange
        let untimed_reading = WeightReading {
            weight: Weight::from_decigrams(-12),
            stability: Stability::Changing,
            timestamp: None,
        };
        let untimed = Notification::Weight(untimed_reading);
        let timed = Notification::Weight(WeightReading {
            timestamp: Timestamp::new(3, 59, 9),
            ..untimed_reading
        });

        // act
        let frames = [untimed.encode(), timed.encode()];

        // assert
        assert_eq!(frames[0], seal([0x03, 0xCA, 0xFF, 0xF4, 0, 0, 0]));
        assert_eq!(frames[1], seal([0x03, 0xCA, 0xFF, 0xF4, 3, 59, 9, 0, 0, 0]));
        assert_eq!(Notification::decode(&frames[0]), Ok(untimed));
        assert_eq!(Notification::decode(&frames[1]), Ok(timed));
    }

    #[test]
    fn decode_given_a_timestamp_out_of_range_returns_the_weight_without_it() {
        // arrange: almost-decent-scale firmware fills byte 6 with milliseconds truncated to a
        // byte, not deciseconds, so most of its frames carry 10..=255 there; seconds of 60 is
        // the other way a timestamp can be out of range
        let milliseconds_in_byte_6 = [0x03, 0xCE, 0x01, 0x6A, 0x01, 0x01, 0xEA, 0x00, 0x00, 0xA3];
        let sixty_seconds = [0x03, 0xCA, 0x01, 0x6A, 0x00, 60, 0x00, 0x00, 0x00, 0x00];
        let reading = WeightReading {
            weight: Weight::from_decigrams(362),
            stability: Stability::Stable,
            timestamp: None,
        };

        // act
        let decoded = [
            Notification::decode(&milliseconds_in_byte_6),
            Notification::decode(&sixty_seconds),
        ];

        // assert
        assert_eq!(
            decoded,
            [
                Ok(Notification::Weight(reading)),
                Ok(Notification::Weight(WeightReading {
                    stability: Stability::Changing,
                    ..reading
                })),
            ]
        );
    }

    #[test]
    fn packet_as_ref_given_a_packet_returns_exactly_its_frame() {
        // arrange
        let packet = Notification::TareAck { counter: 1 }.encode();

        // act
        let bytes: &[u8] = packet.as_ref();

        // assert
        assert_eq!(bytes, &*packet);
        assert_eq!(bytes.len(), FRAME_LEN);
    }

    #[test]
    fn packet_eq_given_byte_arrays_compares_its_bytes_and_length() {
        // arrange
        let packet = Notification::TareAck { counter: 1 }.encode();

        // act, assert
        assert_eq!(packet, [0x03, 0x0F, 0x01, 0x00, 0x00, 0xFE, 0xF3]);
        assert_ne!(packet, [0x03, 0x0F, 0x02, 0x00, 0x00, 0xFE, 0xF3]);
        assert_ne!(packet, [0x03, 0x0F, 0x01, 0x00, 0x00, 0xFE, 0xF3, 0x00]);
    }

    #[test]
    fn decode_given_any_model_byte_ignores_it() {
        // arrange: 10.1 g, stable, with model byte 0x04, in 7 bytes and timestamped in 10
        let untimed = seal([0x04, 0xCE, 0x00, 0x65, 0, 0, 0]);
        let timed = [0x04, 0xCE, 0x00, 0x65, 0x01, 0x02, 0x04, 0x00, 0x00, 0x00];
        let reading = WeightReading {
            weight: Weight::from_decigrams(101),
            stability: Stability::Stable,
            timestamp: None,
        };

        // act
        let decoded = [Notification::decode(&untimed), Notification::decode(&timed)];

        // assert
        assert_eq!(
            decoded,
            [
                Ok(Notification::Weight(reading)),
                Ok(Notification::Weight(WeightReading {
                    timestamp: Timestamp::new(1, 2, 4),
                    ..reading
                })),
            ]
        );
    }

    #[test]
    fn decode_given_malformed_notifications_errors() {
        // arrange
        let cases: [(&[u8], DecodeError); 8] = [
            (&[0x03, 0xCE], DecodeError::InvalidLength { actual: 2 }),
            (
                &[0x03, 0x0F, 0, 0, 0, 0, 0, 0, 0, 0],
                DecodeError::InvalidLength { actual: 10 },
            ),
            (
                &seal([0x03, 0x0F, 0x01, 0, 0, 0x00, 0]),
                DecodeError::InvalidValue {
                    offset: 5,
                    value: 0x00,
                },
            ),
            (
                &seal([0x03, 0x0A, 0, 0, 101, 0x03, 0]),
                DecodeError::InvalidValue {
                    offset: 4,
                    value: 101,
                },
            ),
            (
                &seal([0x03, 0x0A, 0, 0x02, 100, 0x03, 0]),
                DecodeError::InvalidValue {
                    offset: 3,
                    value: 0x02,
                },
            ),
            (
                &seal([0x03, 0xAA, 0x03, 0x01, 0, 0, 0]),
                DecodeError::InvalidValue {
                    offset: 2,
                    value: 0x03,
                },
            ),
            (
                &seal([0x03, 0xAA, 0x01, 0x00, 0, 0, 0]),
                DecodeError::InvalidValue {
                    offset: 3,
                    value: 0x00,
                },
            ),
            (
                &seal([0x03, 0x0B, 0, 0, 0, 0, 0]),
                DecodeError::UnknownMessageType { message_type: 0x0B },
            ),
        ];

        for (frame, expected) in cases {
            // act
            let decoded = Notification::decode(frame);

            // assert
            assert_eq!(decoded, Err(expected), "frame {frame:02x?}");
        }
    }
}
