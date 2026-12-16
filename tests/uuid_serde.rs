//! A `uuid` serializes as the text `uuid_out` prints and deserializes through `uuid_in`,
//! refusing what `uuid_in` refuses.
#![cfg(feature = "serde")]

use proptest::prelude::*;
use sql_values::postgres::PgUuid;

#[test]
fn a_uuid_serializes_as_its_printed_text() {
    for text in [
        "A0EEBC99-9C0B-4EF8-BB6D-6BB9BD380A11",
        "{a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11}",
        "a0eebc999c0b4ef8bb6d6bb9bd380a11",
        "a0ee-bc99-9c0b4ef8-bb6d-6bb9-bd38-0a11",
    ] {
        let uuid = PgUuid::parse(text).unwrap();
        assert_eq!(
            serde_json::to_string(&uuid).unwrap(),
            "\"a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11\"",
            "{text}"
        );
    }
}

#[test]
fn a_uuid_deserializes_from_every_spelling_uuid_in_reads() {
    let canonical = PgUuid::parse("a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11").unwrap();
    for json in [
        "\"A0EEBC99-9C0B-4EF8-BB6D-6BB9BD380A11\"",
        "\"{a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11}\"",
        "\"a0eebc999c0b4ef8bb6d6bb9bd380a11\"",
    ] {
        assert_eq!(
            serde_json::from_str::<PgUuid>(json).unwrap(),
            canonical,
            "{json}"
        );
    }
}

#[test]
fn deserializing_refuses_what_uuid_in_refuses() {
    for (json, message) in [
        (
            "\" a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11\"",
            "invalid input syntax for type uuid",
        ),
        (
            "\"a0eebc99--9c0b-4ef8-bb6d-6bb9bd380a11\"",
            "invalid input syntax for type uuid",
        ),
        (
            "\"{a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11\"",
            "invalid input syntax for type uuid",
        ),
        ("\"\"", "invalid input syntax for type uuid"),
        ("[160, 238]", "invalid type: sequence"),
        ("null", "invalid type: null"),
    ] {
        let error = serde_json::from_str::<PgUuid>(json).unwrap_err();
        assert!(error.to_string().starts_with(message), "{json}: {error}");
    }
}

proptest! {
    #[test]
    fn every_uuid_survives_a_round_trip(bytes in any::<[u8; 16]>()) {
        let uuid = PgUuid::from(bytes);
        let json = serde_json::to_string(&uuid).unwrap();
        prop_assert_eq!(&json, &format!("\"{uuid}\""));
        prop_assert_eq!(serde_json::from_str::<PgUuid>(&json).unwrap(), uuid);
    }
}
