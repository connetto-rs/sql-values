//! A finite `numeric` converts to the `BigDecimal` its printed text spells, scale included, and
//! `NaN` and the infinities refuse. A `BigDecimal` converts to the `numeric` its text reads as.
#![cfg(feature = "decimal")]

use core::str::FromStr;

use bigdecimal::{
    BigDecimal,
    num_bigint::{BigInt, Sign},
};
use proptest::prelude::*;
use sql_values::postgres::{NonFiniteNumeric, NumericError, PgNumeric};
use sqlstate::pg;

#[test]
fn a_finite_numeric_is_the_big_decimal_its_text_spells() {
    for text in [
        "0",
        "0.000",
        "-0.0",
        "1",
        "-1",
        "1.50",
        "-7.5",
        "1000",
        "1e3",
        "1.000e3",
        "0.001",
        "-0.000120",
        "12345678901234567890.123456789",
        "9999999999999999999999999999999999999999",
        "1e-100",
        "-1.5e100",
    ] {
        let numeric = PgNumeric::parse(text).unwrap();
        let printed = numeric.to_string();
        let converted = BigDecimal::try_from(&numeric).unwrap();
        let expected = BigDecimal::from_str(&printed).unwrap();
        assert_eq!(converted, expected, "{text}");
        assert_eq!(converted.to_string(), expected.to_string(), "{text} scale");
    }
}

#[test]
fn nan_and_the_infinities_have_no_big_decimal() {
    for text in ["NaN", "Infinity", "-Infinity"] {
        let numeric = PgNumeric::parse(text).unwrap();
        assert_eq!(
            BigDecimal::try_from(&numeric),
            Err(NonFiniteNumeric),
            "{text}"
        );
    }
}

#[test]
fn a_big_decimal_is_the_numeric_its_text_reads_as() {
    for text in [
        "0",
        "0.000",
        "-0.00",
        "0E+5",
        "-1234.5600",
        "1E+3",
        "1.20E+2",
        "0.001",
        "-7.5",
        "340282366920938463463374607431768211455",
        "340282366920938463463374607431768211456",
        "-123456789012345678901234567890123456789012345.6789000",
        "1E-16383",
        "9E+131071",
    ] {
        let decimal = BigDecimal::from_str(text).unwrap();
        let converted = PgNumeric::try_from(&decimal).unwrap();
        let parsed = PgNumeric::parse(text).unwrap();
        assert_eq!(converted, parsed, "{text}");
        assert_eq!(converted.to_string(), parsed.to_string(), "{text} scale");
    }
}

#[test]
fn a_big_decimal_numeric_cannot_hold_overflows_the_numeric_format() {
    for (integer, scale) in [
        (1, 16_384),
        (0, 16_384),
        (1, -131_072),
        (10, -131_071),
        (-1, i64::MAX),
        (0, i64::MAX),
        (1, i64::MIN),
        (100, i64::MIN),
    ] {
        let decimal = BigDecimal::new(BigInt::from(integer), scale);
        let error = PgNumeric::try_from(&decimal).unwrap_err();
        assert_eq!(error, NumericError::FormatOverflow, "{integer}E{}", -scale);
        assert_eq!(error.sqlstate(), pg::NUMERIC_VALUE_OUT_OF_RANGE);
    }
    let zero = BigDecimal::new(BigInt::from(0), i64::MIN);
    assert_eq!(PgNumeric::try_from(&zero).unwrap().to_string(), "0");
}

proptest! {
    #[test]
    fn a_big_decimal_converts_as_its_text_parses_and_round_trips(
        negative in any::<bool>(),
        digits in proptest::collection::vec(0u8..10, 1..=60),
        scale in -140_000i64..=20_000,
    ) {
        let sign = if negative { Sign::Minus } else { Sign::Plus };
        let decimal = BigDecimal::new(BigInt::from_radix_be(sign, &digits, 10).unwrap(), scale);
        let converted = PgNumeric::try_from(&decimal);
        let parsed = PgNumeric::parse(&decimal.to_string());
        prop_assert_eq!(&converted, &parsed);
        if let (Ok(converted), Ok(parsed)) = (converted, parsed) {
            prop_assert_eq!(converted.to_string(), parsed.to_string());
            let back = BigDecimal::try_from(&converted).unwrap();
            prop_assert_eq!(&back, &decimal);
            prop_assert_eq!(back.fractional_digit_count(), scale.max(0));
        }
    }
}
