//! A `jsonb` serializes as the text `jsonb_out` prints and deserializes through `jsonb_in`,
//! refusing what `jsonb_in` refuses.
#![cfg(feature = "serde")]

use proptest::prelude::*;
use sql_values::postgres::PgJsonb;

/// The value read back from its JSON, after checking that the JSON is the printed text.
fn round_trip(jsonb: &PgJsonb) -> PgJsonb {
    let json = serde_json::to_string(jsonb).unwrap();
    assert_eq!(json, serde_json::to_string(&jsonb.to_string()).unwrap());
    serde_json::from_str(&json).unwrap()
}

#[test]
fn a_jsonb_serializes_as_its_printed_text() {
    for (text, json) in [
        (
            r#"{"bb":1.50,"a":[true,null],"a":2}"#,
            r#""{\"a\": 2, \"bb\": 1.50}""#,
        ),
        (" [ 1e2 , \"\\u00e9\\n\" ] ", r#""[100, \"é\\n\"]""#),
        ("-0.0", r#""0.0""#),
        ("null", r#""null""#),
    ] {
        let jsonb = PgJsonb::parse(text).unwrap();
        assert_eq!(serde_json::to_string(&jsonb).unwrap(), json, "{text}");
    }
}

#[test]
fn a_jsonb_deserializes_to_the_value_and_text_it_was_serialized_with() {
    let depth = 10_000;
    for text in [
        r#"{"bb": 1.50, "a": [true, null, "\"quoted\"\t"]}"#,
        "[]",
        "{}",
        r#""\u001f\u00e9 \ud83d\ude00""#,
        "1.000",
        "-1e-16383",
        &("[".repeat(depth) + &"]".repeat(depth)),
    ] {
        let jsonb = PgJsonb::parse(text).unwrap();
        let read = round_trip(&jsonb);
        assert_eq!(read, jsonb);
        assert_eq!(read.to_string(), jsonb.to_string());
    }
}

#[test]
fn deserializing_refuses_what_jsonb_in_refuses() {
    for (json, message) in [
        (
            r#""{\"a\":1,}""#,
            "invalid input syntax for type json: Expected string",
        ),
        (
            r#""01""#,
            "invalid input syntax for type json: Token is invalid",
        ),
        (
            r#""\"\\u0000\"""#,
            r"unsupported Unicode escape sequence: \u0000",
        ),
        (r#""1e1000000""#, "value overflows numeric format"),
        (
            r#""""#,
            "invalid input syntax for type json: The input string ended unexpectedly",
        ),
        (r#"{"a": 1}"#, "invalid type: map"),
        ("1", "invalid type: integer"),
        ("null", "invalid type: null"),
    ] {
        let error = serde_json::from_str::<PgJsonb>(json).unwrap_err();
        assert!(error.to_string().starts_with(message), "{json}: {error}");
    }
}

/// JSON text with duplicate keys, escapes, and numbers with scales and exponents.
fn json_text() -> impl Strategy<Value = String> {
    let string = r#""([a-z é😀]|\\["\\/bfnrt]|\\u00(0[1-9a-f]|1[0-9a-f]|e9)|\\ud83d\\ude00)*""#;
    let leaf = prop_oneof![
        Just("null".to_owned()),
        Just("true".to_owned()),
        Just("false".to_owned()),
        "-?(0|[1-9][0-9]{0,20})(\\.[0-9]{1,20})?([eE][+-]?[0-9]{1,3})?",
        string,
    ];
    leaf.prop_recursive(4, 32, 4, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..4)
                .prop_map(|elements| format!("[{}]", elements.join(" , "))),
            prop::collection::vec(("\"[ab]{0,2}\"", inner), 0..4).prop_map(|pairs| {
                let pairs: Vec<String> = pairs
                    .into_iter()
                    .map(|(key, value)| format!("{key}:{value}"))
                    .collect();
                format!("{{{}}}", pairs.join(","))
            }),
        ]
    })
}

proptest! {
    #[test]
    fn every_parsed_jsonb_survives_a_round_trip(text in json_text()) {
        let jsonb = PgJsonb::parse(&text).unwrap();
        let read = round_trip(&jsonb);
        prop_assert_eq!(&read, &jsonb);
        prop_assert_eq!(read.to_string(), jsonb.to_string());
    }
}
