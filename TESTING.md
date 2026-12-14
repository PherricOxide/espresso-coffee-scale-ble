# Testing espresso-coffee-scale-ble

The crate parses bytes from whatever app or scale is on the other end of a Bluetooth
connection, so it must never panic and never misread a frame. It is tested at three levels of
rigor, and the tests themselves are graded by coverage and mutation testing.

| Technique | Tool | Inputs covered | Found |
| --- | --- | --- | --- |
| Example-based | `cargo test` | Every frame in the official documentation | **5 errata in the official protocol documentation** |
| Property-based | [proptest](https://github.com/proptest-rs/proptest) | 256 random cases per property by default, 2,000,000 on demand | Nothing |
| Bounded model checking | [Kani](https://github.com/model-checking/kani) | Every possible input | Nothing |
| Coverage and mutation testing | [cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov), [cargo-mutants](https://mutants.rs) | Grades the tests, not the code | Untested behaviors, now tested |

## How do I run them?

```sh
cargo test                                                     # unit, property and doc tests
PROPTEST_CASES=2000000 cargo test --release --test properties  # ~4 s

cargo install --locked kani-verifier && cargo kani setup       # once
cargo kani                                                     # 8 harnesses, ~30 s

cargo install cargo-llvm-cov cargo-mutants                     # once
cargo llvm-cov --lib                                           # unit-test line coverage
cargo mutants                                                  # every mutant must be caught

cargo install cargo-semver-checks                              # once
cargo semver-checks --baseline-rev v0.1.0                      # breaking API changes since a release
```

The last check is about the public API rather than behavior: it fails if the API changed
incompatibly since the given release without a version bump that allows it (0.1.x → 0.2.0).
CI compares with the latest `v*` tag.

CI runs all of them on every push.

## Unit tests

Every example frame in the
[official documentation](https://decentespresso.com/decentscale_api) is a unit test. Five of
them turned out to be wrong or to contradict each other: three bad checksums, a button table
that disagrees with its own examples, and 10-byte weight examples whose checksum covers only
bytes 0–3. Checking other scale firmware and apps showed that no two implementations agree on
the 10-byte checksum, so the crate deliberately does not verify it. The
[README](README.md#interoperability-notes-and-documentation-errata) lists the errata.

## Property-based tests

`tests/properties.rs` describes how to generate inputs and what must hold for all of them:

| Property | Why it matters |
| --- | --- |
| Every `Command` and `Notification` survives encode → decode | The encoder and decoder agree on the layout |
| Every encoded frame starts with the model byte and carries a valid checksum | Apps that verify checksums accept our frames |
| Decoding arbitrary bytes never panics, and anything that decodes re-encodes to the same value | The decoder handles bytes from any app or scale, and decoding gives one canonical value |
| Flipping any single bit of a command or 7-byte notification is reported as a checksum mismatch | The XOR checksum detects every single-bit error |
| `Weight::from_grams` equals `std`'s `f32::round`, saturated | The `no_std` rounding has no `std` to call, so we check it against `std` |
| `Weight` survives `grams()` → `from_grams()`, and `Display` shows the exact value | Converting between units loses nothing |
| `Timestamp` wraps every 256 minutes and always has valid fields | Wrapping arithmetic is easy to get wrong |

Uniformly random bytes rarely form a valid frame: one in 256 has the right checksum, and few of
those have a known message type and valid fields. So the "arbitrary bytes" property also takes
valid frames and overwrites a few bytes, and half of those get a fresh checksum. This reaches
the decoders' deeper branches. Likewise, `any::<f32>()` mostly yields huge magnitudes that
saturate, so the rounding property also draws from the representable range and from exact
halves.

All properties pass at 256 and at 2,000,000 cases each.

## Bounded model checking

A Kani *proof harness* looks like a test, except its inputs are `kani::any()`, meaning every
possible value of the type. Kani turns the harness into a logic formula and a SAT solver
decides whether any input breaks an assertion, so a passing harness is a proof for every
input. Kani also checks for panics, arithmetic overflow, out-of-bounds indexing and NaN
without being asked. It unrolls loops only to a fixed bound, which suits a protocol whose
frames have at most 10 bytes.

The harnesses are in `src/verification.rs`, behind `#[cfg(kani)]`:

| Harness | Proven for |
| --- | --- |
| `command_decode_given_any_bytes_is_total_and_canonical` | Every byte string of length 0–12: decoding never panics, and anything decoded re-encodes canonically |
| `notification_decode_given_any_bytes_is_total_and_canonical` | The same for notifications |
| `encode_and_decode_given_any_command_round_trips` | Every `Command` value |
| `encode_and_decode_given_any_notification_round_trips` | Every `Notification` value, with a valid checksum |
| `command_decode_given_a_single_bit_error_reports_a_checksum_mismatch` | Every command, every byte and every bit |
| `notification_decode_given_a_single_bit_error_reports_a_checksum_mismatch` | Every 7-byte notification, every byte and every bit |
| `from_grams_given_any_grams_rounds_to_the_nearest_tenth` | Every `f32`, including NaN, infinities and subnormals |
| `from_deciseconds_wrapping_given_any_input_wraps_every_256_minutes` | Every `u32` |

`Timestamp` and `BatteryPercent` have invariants, so their `kani::Arbitrary` impls use
`kani::assume` to produce only valid values.

## Are the tests sensitive enough? A seeded bug

To check that the tests would catch a real mistake, an off-by-one was injected into
`Weight::from_grams` (`fraction >= 0.5` became `fraction > 0.5`, so exact halves round down):

| Check | Caught it? |
| --- | --- |
| proptest, default 256 cases | **No** |
| proptest, 2,000,000 cases | Yes, shrunk to `grams = 288.85` |
| Unit test with a `0.05 g` case | Yes |
| Kani | Yes, counterexample `grams = 0.05` |

Random `f32` values almost never land exactly on a half. A harness that fails on a seeded bug
also shows that its `kani::assume`s do not exclude the inputs that matter.

## Coverage and mutation testing

Coverage asks which lines the unit tests run. Mutation testing makes small deliberate bugs
(`<` for `<=`, `%` for `+`, a function body replaced with a default) and asks whether any test
notices. The bar is at least 90% unit-test line coverage of every file, and no surviving
mutants. Property and doc tests do not count towards coverage. The only mutant excluded is an
equivalent one, listed with the reason in `.cargo/mutants.toml`.

Their first run found no bugs, but it found behaviors that only proptest or Kani checked:

| Finding | Tool | Resolution |
| --- | --- | --- |
| `Timestamp::from_deciseconds_wrapping` was untested at `u32::MAX`, the only input where replacing `%` with `+` changes the result | mutants | Test added |
| `DecodeError`'s `Display` had no test | coverage, mutants | Test added |
| Malformed notifications, status frames and changing-weight frames were reached only by property tests | coverage | Unit tests added |
| `expand_uuid16` showed as unrun because its callers are constants, evaluated at compile time | coverage | A test calls it at run time |
| `expand_uuid16`: `\|` → `^` gives the same result, because the base UUID is zero where the 16-bit UUID goes | mutants | Excluded as an equivalent mutant |
