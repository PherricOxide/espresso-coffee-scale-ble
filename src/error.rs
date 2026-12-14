use core::fmt;

/// Why a byte sequence is not a valid Decent Scale frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DecodeError {
    /// The frame's length is not valid for this direction, or for its message type.
    InvalidLength {
        /// Length of the rejected frame in bytes.
        actual: usize,
    },
    /// The last byte is not the XOR of the bytes before it.
    ChecksumMismatch {
        /// The checksum computed over the frame.
        expected: u8,
        /// The checksum byte the frame carried.
        actual: u8,
    },
    /// The second byte names no message this crate understands for this direction.
    UnknownMessageType {
        /// The second byte of the rejected frame.
        message_type: u8,
    },
    /// A field holds a value outside the documented set.
    InvalidValue {
        /// Index of the offending byte within the frame.
        offset: usize,
        /// The offending byte.
        value: u8,
    },
}

impl fmt::Display for DecodeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::InvalidLength { actual } => write!(formatter, "invalid frame length {actual}"),
            Self::ChecksumMismatch { expected, actual } => write!(
                formatter,
                "checksum mismatch: expected {expected:#04x}, frame has {actual:#04x}"
            ),
            Self::UnknownMessageType { message_type } => {
                write!(formatter, "unknown message type {message_type:#04x}")
            }
            Self::InvalidValue { offset, value } => {
                write!(formatter, "invalid value {value:#04x} at byte {offset}")
            }
        }
    }
}

impl core::error::Error for DecodeError {}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::string::ToString;

    #[test]
    fn fmt_given_each_error_names_the_problem_and_the_offending_bytes() {
        // arrange
        let errors = [
            DecodeError::InvalidLength { actual: 3 },
            DecodeError::ChecksumMismatch {
                expected: 0x01,
                actual: 0xFF,
            },
            DecodeError::UnknownMessageType { message_type: 0xC0 },
            DecodeError::InvalidValue {
                offset: 4,
                value: 0x02,
            },
        ];

        // act
        let messages = errors.map(|error| error.to_string());

        // assert
        assert_eq!(
            messages,
            [
                "invalid frame length 3",
                "checksum mismatch: expected 0x01, frame has 0xff",
                "unknown message type 0xc0",
                "invalid value 0x02 at byte 4",
            ]
        );
    }
}
