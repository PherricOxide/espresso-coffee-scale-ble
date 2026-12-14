//! Frames typed by their layout, so a field can only be read from or written to a frame of
//! the message it belongs to.
//!
//! Every message type has its own layout: which byte holds what. A layout is a marker type
//! that is never built, such as `TareLayout`. A [`Field<L>`] is a byte offset that belongs to
//! layout `L`, and a [`Frame<L>`] only accepts fields of `L`, so reading a display field from a
//! tare frame does not compile. The type parameter exists only at compile time: a `Field<L>`
//! is a `usize` and a `Frame<L>` is a byte array at run time.

use core::marker::PhantomData;

use crate::checksum::{seal, xor_checksum};
use crate::{DecodeError, FRAME_LEN, MODEL_BYTE};

/// Index of the model byte, the first byte of every frame.
const MODEL_OFFSET: usize = 0;
/// Index of the message-type byte, which says which layout the rest of the frame has.
const MESSAGE_TYPE_OFFSET: usize = 1;

/// The layout of one kind of frame, identified by its message-type byte.
pub(crate) trait Layout {
    /// The message-type byte a new frame of this layout starts with.
    const MESSAGE_TYPE: u8;

    /// Whether a received frame with this message-type byte has this layout.
    fn has_message_type(message_type: u8) -> bool {
        message_type == Self::MESSAGE_TYPE
    }
}

/// A byte offset within frames of layout `L`.
pub(crate) struct Field<L> {
    offset: usize,
    layout: PhantomData<L>,
}

impl<L> Field<L> {
    pub(crate) const fn at(offset: usize) -> Self {
        Self {
            offset,
            layout: PhantomData,
        }
    }
}

// Derives would require `L: Clone`, but `L` is a marker that is never built.
impl<L> Clone for Field<L> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<L> Copy for Field<L> {}

/// A frame of layout `L`, `LEN` bytes long.
pub(crate) struct Frame<L, const LEN: usize = FRAME_LEN> {
    bytes: [u8; LEN],
    layout: PhantomData<L>,
}

impl<L: Layout, const LEN: usize> Frame<L, LEN> {
    /// A frame of this layout: the model byte, the layout's message type, then zeros.
    pub(crate) fn new() -> Self {
        let mut bytes = [0; LEN];
        bytes[MODEL_OFFSET] = MODEL_BYTE;
        bytes[MESSAGE_TYPE_OFFSET] = L::MESSAGE_TYPE;
        Self {
            bytes,
            layout: PhantomData,
        }
    }

    /// `bytes` as a frame of this layout, if its message-type byte says it has this layout.
    pub(crate) fn view(bytes: [u8; LEN]) -> Option<Self> {
        L::has_message_type(bytes[MESSAGE_TYPE_OFFSET]).then_some(Self {
            bytes,
            layout: PhantomData,
        })
    }

    pub(crate) fn get(&self, field: Field<L>) -> u8 {
        self.bytes[field.offset]
    }

    pub(crate) fn set(&mut self, field: Field<L>, value: u8) {
        self.bytes[field.offset] = value;
    }

    /// The error for `field` holding a value outside the documented set.
    pub(crate) fn invalid(&self, field: Field<L>) -> DecodeError {
        DecodeError::InvalidValue {
            offset: field.offset,
            value: self.get(field),
        }
    }

    /// The frame's bytes, with the checksum written into the last byte.
    pub(crate) fn sealed(self) -> [u8; LEN] {
        seal(self.bytes)
    }
}

/// Checks the length and checksum shared by every 7-byte frame.
///
/// The model byte is not checked: apps ignore it, so this crate does too.
pub(crate) fn checked_frame(bytes: &[u8]) -> Result<[u8; FRAME_LEN], DecodeError> {
    let frame: [u8; FRAME_LEN] = bytes.try_into().map_err(|_| DecodeError::InvalidLength {
        actual: bytes.len(),
    })?;
    verify_checksum(frame)?;
    Ok(frame)
}

fn verify_checksum(frame: [u8; FRAME_LEN]) -> Result<(), DecodeError> {
    // Not `let [body @ .., actual] = frame`: Kani does not support sub-array patterns.
    let (body, checksum) = frame.split_at(FRAME_LEN - 1);
    let actual = checksum[0];
    let expected = xor_checksum(body);
    if actual != expected {
        return Err(DecodeError::ChecksumMismatch { expected, actual });
    }
    Ok(())
}

/// The error for a checked frame whose message type no layout of this direction has.
pub(crate) fn unknown_message_type(frame: [u8; FRAME_LEN]) -> DecodeError {
    DecodeError::UnknownMessageType {
        message_type: frame[MESSAGE_TYPE_OFFSET],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    enum MockLayout {}

    impl Layout for MockLayout {
        const MESSAGE_TYPE: u8 = 0x42;
    }

    #[test]
    fn new_given_a_layout_writes_the_model_byte_and_its_message_type() {
        // act
        let frame = Frame::<MockLayout>::new();

        // assert
        assert_eq!(frame.sealed(), [0x03, 0x42, 0, 0, 0, 0, 0x41]);
    }

    #[test]
    fn view_given_another_message_type_returns_none() {
        // arrange
        let other_message_type = [0x03, 0x43, 0, 0, 0, 0, 0];

        // act
        let frame = Frame::<MockLayout>::view(other_message_type);

        // assert
        assert!(frame.is_none());
    }

    #[test]
    fn get_given_a_field_set_at_run_time_returns_its_value() {
        // arrange: built at run time so coverage sees it; layouts' fields are constants,
        // evaluated at compile time
        let field = Field::<MockLayout>::at(4);
        let mut frame = Frame::<MockLayout>::new();

        // act: the explicit clone runs the hand-written `Clone` impl, so coverage counts it
        #[allow(clippy::clone_on_copy)]
        frame.set(Clone::clone(&field), 0x99);

        // assert
        assert_eq!(frame.get(field), 0x99);
        assert_eq!(
            frame.invalid(field),
            DecodeError::InvalidValue {
                offset: 4,
                value: 0x99
            }
        );
    }
}
