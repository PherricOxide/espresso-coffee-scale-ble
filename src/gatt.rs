//! Bluetooth LE identifiers of a Decent Scale.
//!
//! A scale advertises [`DEVICE_NAME`] and exposes one primary service, [`SERVICE_UUID16`].
//! Apps subscribe to notifications on [`NOTIFY_CHARACTERISTIC_UUID16`], which carries every
//! [`Notification`](crate::Notification), and write each [`Command`](crate::Command) to
//! [`WRITE_CHARACTERISTIC_UUID16`].
//!
//! Source: <https://decentespresso.com/decentscale_api> for the characteristics. The
//! documentation does not name the service; [`SERVICE_UUID16`] is the one apps expect.

/// The advertised local name. Apps match any name starting with [`DEVICE_NAME_PREFIX`].
pub const DEVICE_NAME: &str = "Decent Scale";

/// The prefix apps look for in an advertised name, which clones and newer scales share.
pub const DEVICE_NAME_PREFIX: &str = "Decent";

/// 16-bit UUID of the scale's primary GATT service.
pub const SERVICE_UUID16: u16 = 0xFFF0;

/// 16-bit UUID of the characteristic the scale notifies weight, buttons and replies on.
pub const NOTIFY_CHARACTERISTIC_UUID16: u16 = 0xFFF4;

/// 16-bit UUID of the characteristic apps write commands to.
pub const WRITE_CHARACTERISTIC_UUID16: u16 = 0x36F5;

// The 128-bit UUIDs are numbers, most significant byte first, as `uuid::Uuid::from_u128`
// takes them. On the air, BLE sends UUIDs least significant byte first.

/// [`SERVICE_UUID16`] expanded with the Bluetooth Base UUID.
pub const SERVICE_UUID: u128 = expand_uuid16(SERVICE_UUID16);

/// [`NOTIFY_CHARACTERISTIC_UUID16`] expanded with the Bluetooth Base UUID.
pub const NOTIFY_CHARACTERISTIC_UUID: u128 = expand_uuid16(NOTIFY_CHARACTERISTIC_UUID16);

/// [`WRITE_CHARACTERISTIC_UUID16`] expanded with the Bluetooth Base UUID.
pub const WRITE_CHARACTERISTIC_UUID: u128 = expand_uuid16(WRITE_CHARACTERISTIC_UUID16);

/// `0000xxxx-0000-1000-8000-00805F9B34FB`, the Bluetooth Base UUID that 16-bit UUIDs are
/// shorthand for (Bluetooth Core Specification, Vol 3, Part B, Section 2.5.1).
const BLUETOOTH_BASE_UUID: u128 = 0x0000_0000_0000_1000_8000_0080_5F9B_34FB;

const fn expand_uuid16(uuid16: u16) -> u128 {
    BLUETOOTH_BASE_UUID | ((uuid16 as u128) << 96)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_uuid16_given_each_uuid_returns_the_documented_128_bit_form() {
        // arrange
        let documented_notify_uuid = 0x0000_FFF4_0000_1000_8000_0080_5F9B_34FB;
        let documented_write_uuid = 0x0000_36F5_0000_1000_8000_0080_5F9B_34FB;

        // act
        let (notify_uuid, write_uuid) = (NOTIFY_CHARACTERISTIC_UUID, WRITE_CHARACTERISTIC_UUID);

        // assert
        assert_eq!(notify_uuid, documented_notify_uuid);
        assert_eq!(write_uuid, documented_write_uuid);
        assert_eq!(SERVICE_UUID, 0x0000_FFF0_0000_1000_8000_0080_5F9B_34FB);
    }

    #[test]
    fn expand_uuid16_given_a_uuid16_places_it_in_bits_96_to_111() {
        // arrange: the Weight Measurement characteristic, as listed in the Bluetooth
        // Assigned Numbers
        let weight_measurement = 0x2A9D;

        // act, at run time so coverage sees it; the constants above are evaluated at
        // compile time
        let expanded = expand_uuid16(weight_measurement);

        // assert
        assert_eq!(expanded, 0x0000_2A9D_0000_1000_8000_0080_5F9B_34FB);
    }
}
