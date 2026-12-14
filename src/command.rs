use crate::frame::{Field, Frame, Layout, checked_frame, unknown_message_type};
use crate::weight::WeightUnit;
use crate::{DecodeError, FRAME_LEN};

/// A message an app writes to the scale's
/// [write characteristic](crate::gatt::WRITE_CHARACTERISTIC_UUID16).
///
/// Every command is a 7-byte frame: [`MODEL_BYTE`](crate::MODEL_BYTE), a message type, four
/// data bytes and an XOR checksum.
///
/// ```
/// use espresso_coffee_scale_ble::{Command, HeartbeatRequirement};
///
/// let tare = Command::Tare { counter: 1, heartbeat: HeartbeatRequirement::Required };
/// assert_eq!(tare.encode(), [0x03, 0x0F, 0x01, 0x00, 0x00, 0x01, 0x0C]);
/// assert_eq!(Command::decode(&tare.encode()), Ok(tare));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Command {
    /// Zero the scale. It answers with
    /// [`Notification::TareAck`](crate::Notification::TareAck) echoing `counter`.
    Tare {
        /// Any value not used recently; the scale echoes it in its acknowledgement.
        /// Always byte 2 of the frame, even for apps that put a counter in byte 3.
        counter: u8,
        /// Whether the scale should require [`Command::Heartbeat`] from now on.
        heartbeat: HeartbeatRequirement,
    },
    /// The scale answers with [`Notification::Status`](crate::Notification::Status).
    SetDisplay(DisplaySettings),
    /// Power the scale off (scale firmware v1.2+).
    PowerOff,
    /// Keep a connection alive whose app asked for [`HeartbeatRequirement::Required`].
    /// Send at least once per [`HEARTBEAT_TIMEOUT`](crate::HEARTBEAT_TIMEOUT).
    Heartbeat,
    /// Control the scale's on-screen timer.
    Timer(TimerAction),
}

/// Arguments of [`Command::SetDisplay`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub struct DisplaySettings {
    /// Show the weight. Turning it off blanks the display.
    pub weight_shown: bool,
    /// Show the timer next to the weight.
    pub timer_shown: bool,
    /// Unit of the displayed weight. Notifications are always in grams.
    pub weight_unit: WeightUnit,
    /// Whether the scale should require [`Command::Heartbeat`] from now on.
    pub heartbeat: HeartbeatRequirement,
}

/// Whether the scale should drop a connection that stops sending [`Command::Heartbeat`].
///
/// Heartbeats let a scale detect zombie connections, which are common on older Android
/// versions. Apps unaware of heartbeats send [`HeartbeatRequirement::NotRequired`].
///
/// Both [`Command::Tare`] and [`Command::SetDisplay`] carry it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum HeartbeatRequirement {
    /// The scale keeps the connection without heartbeats.
    #[default]
    NotRequired,
    /// The scale may disconnect after [`HEARTBEAT_TIMEOUT`](crate::HEARTBEAT_TIMEOUT) without
    /// a heartbeat.
    Required,
}

/// What [`Command::Timer`] does to the scale's timer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum TimerAction {
    /// Start or resume counting.
    Start,
    /// Pause counting.
    Stop,
    /// Set the timer back to zero.
    Reset,
}

/// Frame layout of [`Command::Tare`]. Bytes not listed for a layout are reserved: encoders
/// write zero and decoders ignore them, because apps disagree on their contents (for example,
/// a tare's counter at byte 2 or at byte 3).
enum TareLayout {}

impl Layout for TareLayout {
    const MESSAGE_TYPE: u8 = 0x0F;
}

impl TareLayout {
    const COUNTER: Field<Self> = Field::at(2);
    const HEARTBEAT: Field<Self> = Field::at(5);
}

/// Frame layout shared by [`Command::SetDisplay`], [`Command::PowerOff`] and
/// [`Command::Heartbeat`]: the [`MODE`](DisplayLayout::MODE) byte says which one it is.
enum DisplayLayout {}

impl Layout for DisplayLayout {
    const MESSAGE_TYPE: u8 = 0x0A;
}

impl DisplayLayout {
    const MODE: Field<Self> = Field::at(2);
    const TIMER_SHOWN: Field<Self> = Field::at(3);
    const WEIGHT_UNIT: Field<Self> = Field::at(4);
    const HEARTBEAT: Field<Self> = Field::at(5);
    /// Where a heartbeat carries [`display_mode::HEARTBEAT_MARKER`].
    const HEARTBEAT_MARKER: [Field<Self>; 2] = [Field::at(3), Field::at(4)];
}

/// Frame layout of [`Command::Timer`].
enum TimerLayout {}

impl Layout for TimerLayout {
    const MESSAGE_TYPE: u8 = 0x0B;
}

impl TimerLayout {
    const ACTION: Field<Self> = Field::at(2);
}

/// Values of [`DisplayLayout::MODE`].
mod display_mode {
    pub const WEIGHT_HIDDEN: u8 = 0x00;
    pub const WEIGHT_SHOWN: u8 = 0x01;
    pub const POWER_OFF: u8 = 0x02;
    /// Followed by [`HEARTBEAT_MARKER`]; Half Decent Scale firmware also uses other
    /// follow-ups for low-power modes, which this crate does not decode.
    pub const HEARTBEAT: u8 = 0x03;
    pub const HEARTBEAT_MARKER: u8 = 0xFF;
}

/// Values of [`TimerLayout::ACTION`].
mod timer_action {
    pub const STOP: u8 = 0x00;
    pub const RESET: u8 = 0x02;
    pub const START: u8 = 0x03;
}

impl Command {
    /// The 7-byte frame for this command, checksum included.
    #[must_use]
    pub fn encode(&self) -> [u8; FRAME_LEN] {
        match *self {
            Self::Tare { counter, heartbeat } => {
                let mut frame = Frame::<TareLayout>::new();
                frame.set(TareLayout::COUNTER, counter);
                frame.set(TareLayout::HEARTBEAT, heartbeat.to_byte());
                frame.sealed()
            }
            Self::SetDisplay(settings) => {
                let mut frame = Frame::<DisplayLayout>::new();
                frame.set(
                    DisplayLayout::MODE,
                    if settings.weight_shown {
                        display_mode::WEIGHT_SHOWN
                    } else {
                        display_mode::WEIGHT_HIDDEN
                    },
                );
                frame.set(DisplayLayout::TIMER_SHOWN, u8::from(settings.timer_shown));
                frame.set(DisplayLayout::WEIGHT_UNIT, settings.weight_unit.to_byte());
                frame.set(DisplayLayout::HEARTBEAT, settings.heartbeat.to_byte());
                frame.sealed()
            }
            Self::PowerOff => {
                let mut frame = Frame::<DisplayLayout>::new();
                frame.set(DisplayLayout::MODE, display_mode::POWER_OFF);
                frame.sealed()
            }
            Self::Heartbeat => {
                let mut frame = Frame::<DisplayLayout>::new();
                frame.set(DisplayLayout::MODE, display_mode::HEARTBEAT);
                for marker in DisplayLayout::HEARTBEAT_MARKER {
                    frame.set(marker, display_mode::HEARTBEAT_MARKER);
                }
                frame.sealed()
            }
            Self::Timer(action) => {
                let mut frame = Frame::<TimerLayout>::new();
                frame.set(
                    TimerLayout::ACTION,
                    match action {
                        TimerAction::Stop => timer_action::STOP,
                        TimerAction::Reset => timer_action::RESET,
                        TimerAction::Start => timer_action::START,
                    },
                );
                frame.sealed()
            }
        }
    }

    /// Parses a frame written to the scale's write characteristic.
    ///
    /// # Errors
    ///
    /// Returns a [`DecodeError`] unless `bytes` is a 7-byte frame with a valid checksum, a
    /// known command type and documented field values. The first (model) byte is not checked.
    pub fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let bytes = checked_frame(bytes)?;
        if let Some(frame) = Frame::<TareLayout>::view(bytes) {
            return Ok(Self::Tare {
                counter: frame.get(TareLayout::COUNTER),
                heartbeat: decode_heartbeat(&frame, TareLayout::HEARTBEAT)?,
            });
        }
        if let Some(frame) = Frame::<DisplayLayout>::view(bytes) {
            return decode_display(&frame);
        }
        if let Some(frame) = Frame::<TimerLayout>::view(bytes) {
            return match frame.get(TimerLayout::ACTION) {
                timer_action::STOP => Ok(Self::Timer(TimerAction::Stop)),
                timer_action::RESET => Ok(Self::Timer(TimerAction::Reset)),
                timer_action::START => Ok(Self::Timer(TimerAction::Start)),
                _ => Err(frame.invalid(TimerLayout::ACTION)),
            };
        }
        Err(unknown_message_type(bytes))
    }
}

fn decode_display(frame: &Frame<DisplayLayout>) -> Result<Command, DecodeError> {
    match frame.get(DisplayLayout::MODE) {
        mode @ (display_mode::WEIGHT_HIDDEN | display_mode::WEIGHT_SHOWN) => {
            Ok(Command::SetDisplay(DisplaySettings {
                weight_shown: mode == display_mode::WEIGHT_SHOWN,
                timer_shown: decode_flag(frame, DisplayLayout::TIMER_SHOWN)?,
                weight_unit: WeightUnit::from_byte(frame.get(DisplayLayout::WEIGHT_UNIT))
                    .ok_or_else(|| frame.invalid(DisplayLayout::WEIGHT_UNIT))?,
                heartbeat: decode_heartbeat(frame, DisplayLayout::HEARTBEAT)?,
            }))
        }
        display_mode::POWER_OFF => Ok(Command::PowerOff),
        display_mode::HEARTBEAT => {
            for marker in DisplayLayout::HEARTBEAT_MARKER {
                if frame.get(marker) != display_mode::HEARTBEAT_MARKER {
                    return Err(frame.invalid(marker));
                }
            }
            Ok(Command::Heartbeat)
        }
        _ => Err(frame.invalid(DisplayLayout::MODE)),
    }
}

fn decode_flag<L: Layout>(frame: &Frame<L>, flag: Field<L>) -> Result<bool, DecodeError> {
    match frame.get(flag) {
        0x00 => Ok(false),
        0x01 => Ok(true),
        _ => Err(frame.invalid(flag)),
    }
}

fn decode_heartbeat<L: Layout>(
    frame: &Frame<L>,
    flag: Field<L>,
) -> Result<HeartbeatRequirement, DecodeError> {
    Ok(if decode_flag(frame, flag)? {
        HeartbeatRequirement::Required
    } else {
        HeartbeatRequirement::NotRequired
    })
}

impl HeartbeatRequirement {
    const fn to_byte(self) -> u8 {
        match self {
            Self::NotRequired => 0x00,
            Self::Required => 0x01,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checksum::seal;

    /// Frames from the official documentation, with the command each one means.
    const MOCK_DOCUMENTED_COMMANDS: [([u8; 7], Command); 10] = [
        (
            [0x03, 0x0F, 0x00, 0x00, 0x00, 0x01, 0x0D],
            Command::Tare {
                counter: 0,
                heartbeat: HeartbeatRequirement::Required,
            },
        ),
        (
            [0x03, 0x0F, 0x00, 0x00, 0x00, 0x00, 0x0C],
            Command::Tare {
                counter: 0,
                heartbeat: HeartbeatRequirement::NotRequired,
            },
        ),
        (
            [0x03, 0x0A, 0x01, 0x01, 0x00, 0x01, 0x08],
            Command::SetDisplay(DisplaySettings {
                weight_shown: true,
                timer_shown: true,
                weight_unit: WeightUnit::Grams,
                heartbeat: HeartbeatRequirement::Required,
            }),
        ),
        (
            [0x03, 0x0A, 0x01, 0x01, 0x01, 0x00, 0x08],
            Command::SetDisplay(DisplaySettings {
                weight_shown: true,
                timer_shown: true,
                weight_unit: WeightUnit::Ounces,
                heartbeat: HeartbeatRequirement::NotRequired,
            }),
        ),
        (
            [0x03, 0x0A, 0x00, 0x00, 0x00, 0x00, 0x09],
            Command::SetDisplay(DisplaySettings {
                weight_shown: false,
                timer_shown: false,
                weight_unit: WeightUnit::Grams,
                heartbeat: HeartbeatRequirement::NotRequired,
            }),
        ),
        (
            [0x03, 0x0A, 0x02, 0x00, 0x00, 0x00, 0x0B],
            Command::PowerOff,
        ),
        (
            [0x03, 0x0A, 0x03, 0xFF, 0xFF, 0x00, 0x0A],
            Command::Heartbeat,
        ),
        (
            [0x03, 0x0B, 0x03, 0x00, 0x00, 0x00, 0x0B],
            Command::Timer(TimerAction::Start),
        ),
        (
            [0x03, 0x0B, 0x02, 0x00, 0x00, 0x00, 0x0A],
            Command::Timer(TimerAction::Reset),
        ),
        (
            [0x03, 0x0B, 0x00, 0x00, 0x00, 0x00, 0x08],
            Command::Timer(TimerAction::Stop),
        ),
    ];

    #[test]
    fn decode_given_documented_frames_returns_their_commands() {
        for (frame, expected) in MOCK_DOCUMENTED_COMMANDS {
            // act
            let decoded = Command::decode(&frame);

            // assert
            assert_eq!(decoded, Ok(expected), "frame {frame:02x?}");
        }
    }

    #[test]
    fn encode_given_documented_commands_returns_their_frames() {
        for (expected, command) in MOCK_DOCUMENTED_COMMANDS {
            // act
            let frame = command.encode();

            // assert
            assert_eq!(frame, expected, "{command:?}");
        }
    }

    #[test]
    fn decode_given_nonzero_reserved_bytes_ignores_them() {
        // arrange: a tare with 0xFD at byte 2 (its counter) and 0x07 at reserved byte 3
        let tare_with_reserved_bytes = seal([0x03, 0x0F, 0xFD, 0x07, 0x00, 0x01, 0x00]);

        // act
        let decoded = Command::decode(&tare_with_reserved_bytes);

        // assert
        assert_eq!(
            decoded,
            Ok(Command::Tare {
                counter: 0xFD,
                heartbeat: HeartbeatRequirement::Required
            })
        );
    }

    #[test]
    fn decode_given_any_model_byte_ignores_it() {
        // arrange: the documented tare with model byte 0x04, resealed
        let other_model_tare = seal([0x04, 0x0F, 0x00, 0x00, 0x00, 0x01, 0x00]);

        // act
        let decoded = Command::decode(&other_model_tare);

        // assert
        assert_eq!(
            decoded,
            Ok(Command::Tare {
                counter: 0,
                heartbeat: HeartbeatRequirement::Required
            })
        );
    }

    #[test]
    fn decode_given_the_documentations_misprinted_tare_errors() {
        // arrange: the documentation's command table prints this tare with checksum 0x0E
        let misprinted_tare = [0x03, 0x0F, 0x00, 0x00, 0x00, 0x01, 0x0E];

        // act
        let decoded = Command::decode(&misprinted_tare);

        // assert
        assert_eq!(
            decoded,
            Err(DecodeError::ChecksumMismatch {
                expected: 0x0D,
                actual: 0x0E
            })
        );
    }

    #[test]
    fn decode_given_malformed_frames_errors() {
        // arrange
        let cases: [(&[u8], DecodeError); 12] = [
            (&[], DecodeError::InvalidLength { actual: 0 }),
            (
                &[0x03, 0x0F, 0x00, 0x00, 0x00, 0x01, 0x0D, 0x00],
                DecodeError::InvalidLength { actual: 8 },
            ),
            (
                &[0x04, 0x0F, 0x00, 0x00, 0x00, 0x01, 0x0D],
                DecodeError::ChecksumMismatch {
                    expected: 0x0A,
                    actual: 0x0D,
                },
            ),
            (
                &seal([0x03, 0x42, 0, 0, 0, 0, 0]),
                DecodeError::UnknownMessageType { message_type: 0x42 },
            ),
            (
                &seal([0x03, 0x0B, 0x01, 0, 0, 0, 0]),
                DecodeError::InvalidValue {
                    offset: 2,
                    value: 0x01,
                },
            ),
            (
                &seal([0x03, 0x0F, 0x00, 0, 0, 0x02, 0]),
                DecodeError::InvalidValue {
                    offset: 5,
                    value: 0x02,
                },
            ),
            (
                &seal([0x03, 0x0A, 0x01, 0x00, 0x00, 0x02, 0]),
                DecodeError::InvalidValue {
                    offset: 5,
                    value: 0x02,
                },
            ),
            (
                &seal([0x03, 0x0A, 0x03, 0x00, 0xFF, 0, 0]),
                DecodeError::InvalidValue {
                    offset: 3,
                    value: 0x00,
                },
            ),
            (
                &seal([0x03, 0x0A, 0x03, 0xFF, 0x01, 0, 0]),
                DecodeError::InvalidValue {
                    offset: 4,
                    value: 0x01,
                },
            ),
            (
                &seal([0x03, 0x0A, 0x04, 0, 0, 0, 0]),
                DecodeError::InvalidValue {
                    offset: 2,
                    value: 0x04,
                },
            ),
            (
                &seal([0x03, 0x0A, 0x01, 0x02, 0, 0, 0]),
                DecodeError::InvalidValue {
                    offset: 3,
                    value: 0x02,
                },
            ),
            (
                &seal([0x03, 0x0A, 0x01, 0x00, 0x02, 0, 0]),
                DecodeError::InvalidValue {
                    offset: 4,
                    value: 0x02,
                },
            ),
        ];

        for (frame, expected) in cases {
            // act
            let decoded = Command::decode(frame);

            // assert
            assert_eq!(decoded, Err(expected), "frame {frame:02x?}");
        }
    }
}
