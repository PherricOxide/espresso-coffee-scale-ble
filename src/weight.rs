use core::fmt;
use core::time::Duration;

/// A weight as the protocol carries it: a signed 16-bit count of tenths of a gram
/// (decigrams), so the representable range is -3276.8 g to 3276.7 g.
///
/// ```
/// use espresso_coffee_scale_ble::Weight;
///
/// let espresso = Weight::from_grams(36.04);
/// assert_eq!(espresso.decigrams(), 360);
/// assert_eq!(espresso.to_string(), "36.0 g");
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub struct Weight(i16);

impl Weight {
    /// Nothing on the scale.
    pub const ZERO: Self = Self(0);
    /// The heaviest representable weight, 3276.7 g.
    pub const MAX: Self = Self(i16::MAX);
    /// The lightest representable weight, -3276.8 g.
    pub const MIN: Self = Self(i16::MIN);

    const DECIGRAMS_PER_GRAM: i16 = 10;

    /// A weight of `decigrams` tenths of a gram.
    #[must_use]
    pub const fn from_decigrams(decigrams: i16) -> Self {
        Self(decigrams)
    }

    /// The weight rounded to the nearest tenth of a gram (halves away from zero), saturating at
    /// [`Weight::MIN`] and [`Weight::MAX`]. `NaN` becomes [`Weight::ZERO`].
    #[must_use]
    pub fn from_grams(grams: f32) -> Self {
        let decigrams = (grams * f32::from(Self::DECIGRAMS_PER_GRAM))
            .clamp(f32::from(i16::MIN), f32::from(i16::MAX));
        // Within the i16 range every f32 integer part is exact, so subtracting it leaves the
        // exact fraction. `as` maps NaN to 0, and NaN fails both comparisons below.
        #[allow(
            clippy::cast_possible_truncation,
            reason = "clamped to the i16 range above"
        )]
        let truncated = decigrams as i16;
        let fraction = decigrams - f32::from(truncated);
        if fraction >= 0.5 {
            Self(truncated.saturating_add(1))
        } else if fraction <= -0.5 {
            Self(truncated.saturating_sub(1))
        } else {
            Self(truncated)
        }
    }

    /// The weight in tenths of a gram.
    #[must_use]
    pub const fn decigrams(self) -> i16 {
        self.0
    }

    /// The weight in grams.
    #[must_use]
    pub fn grams(self) -> f32 {
        f32::from(self.0) / f32::from(Self::DECIGRAMS_PER_GRAM)
    }

    pub(crate) const fn to_be_bytes(self) -> [u8; 2] {
        self.0.to_be_bytes()
    }

    pub(crate) const fn from_be_bytes(bytes: [u8; 2]) -> Self {
        Self(i16::from_be_bytes(bytes))
    }
}

impl fmt::Display for Weight {
    /// Formats as grams with one decimal, such as `-0.5 g`.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let magnitude = self.0.unsigned_abs();
        write!(formatter, "{sign}{}.{} g", magnitude / 10, magnitude % 10)
    }
}

/// Whether the scale considers the weight settled.
///
/// The official documentation warns that the scale's own guess is unreliable; apps usually
/// apply their own smoothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Stability {
    /// Sent as message type `0xCE`.
    Stable,
    /// Sent as message type `0xCA`.
    Changing,
}

/// Time since the scale's reference point, as firmware v1.2+ attaches to weight readings.
///
/// It lets an app compute flow rate and detect dropped or reordered notifications. The
/// minutes field is a single byte, so a scale's clock wraps after 256 minutes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp {
    minutes: u8,
    seconds: u8,
    deciseconds: u8,
}

impl Timestamp {
    const SECONDS_PER_MINUTE: u8 = 60;
    const DECISECONDS_PER_SECOND: u8 = 10;
    const DECISECONDS_PER_MINUTE: u32 =
        Self::SECONDS_PER_MINUTE as u32 * Self::DECISECONDS_PER_SECOND as u32;
    /// Deciseconds after which the one-byte minutes field wraps around.
    const PERIOD_DECISECONDS: u32 = 256 * Self::DECISECONDS_PER_MINUTE;

    /// A timestamp from its fields, or `None` unless `seconds < 60` and `deciseconds < 10`.
    #[must_use]
    pub const fn new(minutes: u8, seconds: u8, deciseconds: u8) -> Option<Self> {
        if seconds < Self::SECONDS_PER_MINUTE && deciseconds < Self::DECISECONDS_PER_SECOND {
            Some(Self {
                minutes,
                seconds,
                deciseconds,
            })
        } else {
            None
        }
    }

    /// The timestamp `total_deciseconds` after zero, wrapping like a scale's clock does after
    /// 256 minutes.
    #[must_use]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "each field is reduced below 256 first"
    )]
    pub const fn from_deciseconds_wrapping(total_deciseconds: u32) -> Self {
        let within_period = total_deciseconds % Self::PERIOD_DECISECONDS;
        let deciseconds_per_second = Self::DECISECONDS_PER_SECOND as u32;
        Self {
            minutes: (within_period / Self::DECISECONDS_PER_MINUTE) as u8,
            seconds: ((within_period % Self::DECISECONDS_PER_MINUTE) / deciseconds_per_second)
                as u8,
            deciseconds: (within_period % deciseconds_per_second) as u8,
        }
    }

    /// Minutes since the reference point.
    #[must_use]
    pub const fn minutes(self) -> u8 {
        self.minutes
    }

    /// Seconds within the minute, `0..60`.
    #[must_use]
    pub const fn seconds(self) -> u8 {
        self.seconds
    }

    /// Tenths of a second within the second, `0..10`.
    #[must_use]
    pub const fn deciseconds(self) -> u8 {
        self.deciseconds
    }

    /// Total tenths of a second since the reference point.
    #[must_use]
    pub const fn as_deciseconds(self) -> u32 {
        self.minutes as u32 * Self::DECISECONDS_PER_MINUTE
            + self.seconds as u32 * Self::DECISECONDS_PER_SECOND as u32
            + self.deciseconds as u32
    }

    /// Time since the reference point.
    #[must_use]
    pub const fn as_duration(self) -> Duration {
        Duration::from_millis(self.as_deciseconds() as u64 * 100)
    }
}

/// The unit the scale's display shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum WeightUnit {
    /// Grams, the default.
    #[default]
    Grams,
    /// Ounces (scale firmware v1.1+).
    Ounces,
}

impl WeightUnit {
    pub(crate) const fn to_byte(self) -> u8 {
        match self {
            Self::Grams => 0x00,
            Self::Ounces => 0x01,
        }
    }

    pub(crate) const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0x00 => Some(Self::Grams),
            0x01 => Some(Self::Ounces),
            _ => None,
        }
    }
}

/// One weight notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub struct WeightReading {
    /// The weight on the scale, relative to the last tare.
    pub weight: Weight,
    /// Whether the scale considers the weight settled.
    pub stability: Stability,
    /// Present in the 10-byte form sent by firmware v1.2+; absent in the 7-byte form, and when
    /// a 10-byte frame's timestamp is out of range.
    pub timestamp: Option<Timestamp>,
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::string::ToString;

    #[test]
    fn from_grams_given_fractional_grams_rounds_to_the_nearest_tenth() {
        // arrange
        let cases = [
            (0.04, 0),
            (0.05, 1),
            (-0.05, -1),
            (18.26, 183),
            (-18.24, -182),
        ];

        // act
        let decigrams = cases.map(|(grams, _)| Weight::from_grams(grams).decigrams());

        // assert
        assert_eq!(decigrams, cases.map(|(_, expected)| expected));
    }

    #[test]
    fn from_grams_given_out_of_range_or_nan_saturates_or_returns_zero() {
        // arrange
        let inputs = [1e9, -1e9, f32::INFINITY, f32::NEG_INFINITY, f32::NAN];

        // act
        let weights = inputs.map(Weight::from_grams);

        // assert
        assert_eq!(
            weights,
            [
                Weight::MAX,
                Weight::MIN,
                Weight::MAX,
                Weight::MIN,
                Weight::ZERO
            ]
        );
    }

    #[test]
    fn fmt_given_weights_shows_one_decimal_and_the_sign() {
        // arrange
        let weights = [
            Weight::from_decigrams(-5),
            Weight::MIN,
            Weight::MAX,
            Weight::ZERO,
        ];

        // act
        let shown = weights.map(|weight| weight.to_string());

        // assert
        assert_eq!(shown, ["-0.5 g", "-3276.8 g", "3276.7 g", "0.0 g"]);
    }

    #[test]
    #[allow(
        clippy::float_cmp,
        reason = "decigrams / 10 rounds to the same f32 as the decimal literal"
    )]
    fn grams_given_decigrams_returns_them_divided_by_ten() {
        // act
        let grams = [-12, 0, 185].map(|decigrams| Weight::from_decigrams(decigrams).grams());

        // assert
        assert_eq!(grams, [-1.2, 0.0, 18.5]);
    }

    #[test]
    fn timestamp_new_given_out_of_range_fields_returns_none() {
        // arrange, act, assert
        assert!(Timestamp::new(255, 59, 9).is_some());
        assert!(Timestamp::new(0, 60, 0).is_none());
        assert!(Timestamp::new(0, 0, 10).is_none());
    }

    #[test]
    fn as_deciseconds_given_a_timestamp_converts_back_unchanged() {
        // arrange
        let one_minute_two_point_three_seconds = Timestamp::new(1, 2, 3).unwrap();

        // act
        let total = one_minute_two_point_three_seconds.as_deciseconds();

        // assert
        assert_eq!(total, 623);
        assert_eq!(
            Timestamp::from_deciseconds_wrapping(total),
            one_minute_two_point_three_seconds
        );
        assert_eq!(
            one_minute_two_point_three_seconds.as_duration(),
            Duration::from_millis(62_300)
        );
    }

    #[test]
    fn from_deciseconds_wrapping_given_just_over_256_minutes_wraps_to_zero() {
        // arrange
        let just_past_wrap = 256 * 600 + 7;

        // act
        let timestamp = Timestamp::from_deciseconds_wrapping(just_past_wrap);

        // assert
        assert_eq!(timestamp, Timestamp::new(0, 0, 7).unwrap());
    }

    #[test]
    fn from_deciseconds_wrapping_given_u32_max_wraps_without_overflowing() {
        // arrange: u32::MAX is 4095 deciseconds past a multiple of 256 minutes
        let largest = u32::MAX;

        // act
        let timestamp = Timestamp::from_deciseconds_wrapping(largest);

        // assert
        assert_eq!(timestamp, Timestamp::new(6, 49, 5).unwrap());
    }
}
