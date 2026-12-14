/// The scale protocol appends a checksum byte to the end with a value equal to the XOR of all bytes before it.
#[must_use]
pub(crate) fn xor_checksum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |checksum, byte| checksum ^ byte)
}

/// Writes the checksum of the bytes before the last into the last byte of `frame`.
pub(crate) fn seal<const LEN: usize>(mut frame: [u8; LEN]) -> [u8; LEN] {
    if let Some((checksum, body)) = frame.split_last_mut() {
        *checksum = xor_checksum(body);
    }
    frame
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xor_checksum_given_the_documented_tare_returns_its_checksum() {
        // arrange: the official documentation's tare, 03 0F 00 00 00 01 0D, without its checksum
        let tare_body = [0x03, 0x0F, 0x00, 0x00, 0x00, 0x01];

        // act
        let checksum = xor_checksum(&tare_body);

        // assert
        assert_eq!(checksum, 0x0D);
    }
}
