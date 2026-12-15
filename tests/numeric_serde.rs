//! A `numeric` serializes as the text `numeric_out` prints and deserializes through `numeric_in`,
//! keeping `NaN`, the infinities and the display scale and refusing what `numeric_in` refuses.
#![cfg(feature = "serde")]

use proptest::prelude::*;
use sql_values::postgres::PgNumeric;

/// The value read back from its JSON, after checking that the JSON is the printed text.
fn round_trip(numeric: &PgNumeric) -> PgNumeric {
    let json = serde_json::to_string(numeric).unwrap();
    assert_eq!(json, format!("\"{numeric}\""));
    serde_json::from_str(&json).unwrap()
}

#[test]
fn a_numeric_serializes_as_its_printed_text() {
    for (text, json) in [
        ("1.50", "\"1.50\""),
        ("-0.000", "\"0.000\""),
        ("1e3", "\"1000\""),
        ("-1.2e-3", "\"-0.0012\""),
        ("0x1F", "\"31\""),
        ("nan", "\"NaN\""),
        ("inf", "\"Infinity\""),
        ("-inf", "\"-Infinity\""),
    ] {
        let numeric = PgNumeric::parse(text).unwrap();
        assert_eq!(serde_json::to_string(&numeric).unwrap(), json, "{text}");
    }
}

#[test]
fn a_numeric_deserializes_to_the_value_and_scale_it_was_serialized_with() {
    let third = PgNumeric::from(1).checked_div(&PgNumeric::from(3)).unwrap();
    let largest =
        PgNumeric::parse(&format!("{}.{}", "9".repeat(131_072), "9".repeat(16_383))).unwrap();
    let smallest = PgNumeric::parse("-1e-16383").unwrap();
    for numeric in [
        PgNumeric::parse("1.50").unwrap(),
        PgNumeric::parse("0.000").unwrap(),
        PgNumeric::NAN,
        PgNumeric::INFINITY,
        PgNumeric::NEG_INFINITY,
        third,
        largest,
        smallest,
    ] {
        let read = round_trip(&numeric);
        assert_eq!(read, numeric);
        assert_eq!(read.to_string(), numeric.to_string());
    }
}

#[test]
fn deserializing_refuses_what_numeric_in_refuses() {
    for (json, message) in [
        ("\"1e131072\"", "value overflows numeric format"),
        ("\"1e-16384\"", "value overflows numeric format"),
        ("\"1.5x\"", "invalid input syntax for type numeric"),
        ("\"\"", "invalid input syntax for type numeric"),
        ("1.5", "invalid type: floating point `1.5`"),
        ("null", "invalid type: null"),
    ] {
        let error = serde_json::from_str::<PgNumeric>(json).unwrap_err();
        assert!(error.to_string().starts_with(message), "{json}: {error}");
    }
}

proptest! {
    #[test]
    fn every_parsed_numeric_survives_a_round_trip(
        negative in any::<bool>(),
        integer in "[0-9]{0,40}",
        fraction in "[0-9]{0,40}",
        exponent in -16_383_i32..=131_031,
    ) {
        let sign = if negative { "-" } else { "" };
        let text = format!("{sign}{integer}.{fraction}0e{exponent}");
        if let Ok(numeric) = PgNumeric::parse(&text) {
            let read = round_trip(&numeric);
            prop_assert_eq!(&read, &numeric);
            prop_assert_eq!(read.to_string(), numeric.to_string());
        }
    }
}
