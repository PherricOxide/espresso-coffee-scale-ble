# espresso-coffee-scale-ble

A `no_std`, zero-dependency, allocation-free codec for the Bluetooth LE protocol of the
[Decent Scale](https://decentespresso.com/scale), an espresso scale that many espresso apps
support. Tested with [Beanconqueror](https://beanconqueror.com).

Use it on either side of the connection:

* **Apps** decode `Notification`s (weight, buttons, acknowledgements) and encode
  `Command`s (tare, display, timer, heartbeat).
* **Scale firmware** — including DIY scales that want to work with those apps — decodes
  `Command`s and encodes `Notification`s. It was written for, and runs in, a DIY scale's
  bare-metal ESP32-C6 firmware.

The crate does no I/O. Pair it with any BLE stack (`btleplug`, `trouble-host`, `bluer`,
`CoreBluetooth`, ...) using the UUIDs in the `gatt` module.

## Example: an app

```rust
use espresso_coffee_scale_ble::{Command, HeartbeatRequirement, Notification, TimerAction};

// Bytes to write to the write characteristic (gatt::WRITE_CHARACTERISTIC_UUID16).
let tare = Command::Tare { counter: 1, heartbeat: HeartbeatRequirement::NotRequired };
let start_timer = Command::Timer(TimerAction::Start);
assert_eq!(tare.encode(), [0x03, 0x0F, 0x01, 0x00, 0x00, 0x00, 0x0D]);
assert_eq!(start_timer.encode(), [0x03, 0x0B, 0x03, 0x00, 0x00, 0x00, 0x0B]);

// Bytes received from the notify characteristic (gatt::NOTIFY_CHARACTERISTIC_UUID16).
let received = [0x03, 0xCA, 0x01, 0x6A, 0x00, 0x00, 0xA2];
match Notification::decode(&received) {
    Ok(Notification::Weight(reading)) => assert_eq!(reading.weight.to_string(), "36.2 g"),
    other => panic!("unexpected {other:?}"),
}
```

## Example: a scale

```rust
use espresso_coffee_scale_ble::{
    Command, FirmwareVersion, Notification, PowerSource, Stability, Status, Weight,
    WeightReading, WeightUnit,
};

fn on_write(written: &[u8]) -> Option<Notification> {
    match Command::decode(written).ok()? {
        Command::Tare { counter, .. } => Some(Notification::TareAck { counter }),
        Command::SetDisplay(_) => Some(Notification::Status(Status {
            weight_unit: WeightUnit::Grams,
            power: PowerSource::Usb,
            firmware: FirmwareVersion::V1_1,
        })),
        _ => None,
    }
}

let reply = on_write(&[0x03, 0x0F, 0x07, 0x00, 0x00, 0x01, 0x0A]).unwrap();
assert_eq!(reply.encode(), [0x03, 0x0F, 0x07, 0x00, 0x00, 0xFE, 0xF5]);

let reading = Notification::Weight(WeightReading {
    weight: Weight::from_grams(18.04),
    stability: Stability::Stable,
    timestamp: None,
});
assert_eq!(reading.encode(), [0x03, 0xCE, 0x00, 0xB4, 0x00, 0x00, 0x79]);
```

## Protocol summary

Every frame starts with the model byte `0x03` and a message type, and ends with an XOR of all
preceding bytes. Commands and most notifications are 7 bytes; scale firmware v1.2+ sends
10-byte weight readings with a timestamp. Weights are big-endian signed 16-bit tenths of a
gram.

| Direction | Type   | Bytes (checksum `xx`)             | Meaning                                    |
| --------- | ------ | --------------------------------- | ------------------------------------------ |
| app→scale | `0x0F` | `03 0F cc 00 00 hh xx`            | Tare, counter `cc`, heartbeat flag `hh`    |
| app→scale | `0x0A` | `03 0A ww tt uu hh xx`            | Display weight `ww`, timer `tt`, unit `uu` |
| app→scale | `0x0A` | `03 0A 02 00 00 00 0B`            | Power off                                  |
| app→scale | `0x0A` | `03 0A 03 FF FF 00 0A`            | Heartbeat                                  |
| app→scale | `0x0B` | `03 0B aa 00 00 00 xx`            | Timer: `03` start, `00` stop, `02` reset   |
| scale→app | `0xCE` | `03 CE WW WW 00 00 xx`            | Stable weight (`0xCA`: changing)           |
| scale→app | `0xCE` | `03 CE WW WW mm ss dd 00 00 xx`   | Weight at `mm:ss.d` (firmware v1.2+)       |
| scale→app | `0xAA` | `03 AA bb pp 00 00 xx`            | Button `bb` (1 `O`, 2 `[]`), short/long    |
| scale→app | `0x0F` | `03 0F cc 00 00 FE xx`            | Tare acknowledged                          |
| scale→app | `0x0A` | `03 0A 00 uu bb ff xx`            | Status: unit, battery % or `FF` USB, firmware |

GATT: service `FFF0`, notify characteristic `FFF4`, write characteristic `36F5`, advertised
name `Decent Scale`. See the `gatt` module.

## Decoding policy

* Length, message type and every enumerated field are checked; a frame outside the
  documented set is a `DecodeError`, never a panic or a guess.
* The model byte is written as `0x03` but not checked when decoding, because apps ignore it.
* Reserved bytes are ignored, because apps disagree on them: one app sends tare as
  `03 0F FD <counter> 00 01`, another as `03 0F <counter> 00 00 01`. The counter is always
  read from byte 2, so the first form decodes with counter `0xFD`, which a scale then echoes.
* A 10-byte weight reading whose timestamp is out of range decodes without one, rather than
  as an error: [almost-decent-scale](https://github.com/tadelv/almost-decent-scale) firmware
  sends milliseconds truncated to a byte where deciseconds belong.
* The checksum is verified on every 7-byte frame. It is **not** verified on 10-byte
  timestamped weight readings, because nobody agrees which bytes it covers:

  | Source                                                            | 10-byte checksum covers |
  | ----------------------------------------------------------------- | ----------------------- |
  | [Official documentation](https://decentespresso.com/decentscale_api) examples | bytes 0–3 (4 of 5 examples; a 5th fits any rule) |
  | [almost-decent-scale](https://github.com/tadelv/almost-decent-scale) firmware | bytes 0–3        |
  | [espresso-scale](https://github.com/isyourbrainfoss/espresso-scale) firmware  | bytes 0–5        |
  | The protocol's own rule, used by this crate's encoder             | bytes 0–8               |
  | Beanconqueror                                                     | not checked             |

## Interoperability notes and documentation errata

Encoding the [official documentation](https://decentespresso.com/decentscale_api)'s examples
as unit tests found five errata in it:

1. The command table prints tare as `030F000000010E`. The correct checksum is `0D`, as in
   the quick-start section.
2. The 705.9 g weight example `03CE1B9300005E` reuses the checksum of the 194.0 g example.
   The correct checksum is `45`.
3. The USB-power status example `030a0000ff0ac7` has a wrong checksum. The correct
   checksum is `FC`.
4. The button table says the last byte is `00`. Its own examples, and real scales, carry the
   XOR checksum.
5. The 10-byte timestamped weight examples carry checksums over bytes 0–3 only, unlike every
   other frame (see the table above).

The Half Decent Scale's status reply also differs from the documented layout: weight in bytes
2–3, and the firmware minor version in place of the checksum. It therefore decodes as an
error.

## Testing

The crate has unit tests against every documented frame, property-based tests
([proptest](https://github.com/proptest-rs/proptest)), and bounded model checking
([Kani](https://github.com/model-checking/kani)) that proves decoding never panics and
encoding round-trips for every possible input.
[`TESTING.md`](https://github.com/PherricOxide/espresso-coffee-scale-ble/blob/main/TESTING.md)
explains how to run each one and what it found.

## Sources and affiliation

This crate is an independent implementation and is not affiliated with or endorsed by Decent
Espresso. "Decent" and "Decent Scale" name the scale this crate interoperates with, and the
crate's own name deliberately does not use them.

The protocol details come from Decent Espresso's
[Decent Scale API documentation](https://decentespresso.com/decentscale_api), which Decent
publishes as an open API for app developers. Decent licenses its website text under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). No code from other projects is
included.

## License

Copyright (C) 2026 David T. Clark

This program is free software: you can redistribute it and/or modify it under the terms of
the GNU General Public License as published by the Free Software Foundation, either version 3
of the License, or (at your option) any later version.

This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY;
without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See
the [GNU General Public License](https://github.com/PherricOxide/espresso-coffee-scale-ble/blob/main/LICENSE)
for more details.
