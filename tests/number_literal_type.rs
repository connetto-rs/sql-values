use sql_values::postgres::{BuiltinType, number_literal_type};

#[test]
fn postgres_number_literal_types() {
    for (digits, negative, expected) in [
        ("0x8000000000000000", false, BuiltinType::Numeric(None)),
        ("0x8000000000000000", true, BuiltinType::Bigint),
        ("0x_1F", false, BuiltinType::Integer),
        ("0b101", false, BuiltinType::Integer),
        ("0o17", false, BuiltinType::Integer),
        ("1_000", false, BuiltinType::Integer),
        ("00012", false, BuiltinType::Integer),
        ("5.", false, BuiltinType::Numeric(None)),
        (".5", false, BuiltinType::Numeric(None)),
        ("1e5", false, BuiltinType::Numeric(None)),
        ("2147483648", false, BuiltinType::Bigint),
        ("2147483648", true, BuiltinType::Integer),
        ("9223372036854775808", false, BuiltinType::Numeric(None)),
        ("9223372036854775808", true, BuiltinType::Bigint),
        ("9223372036854775809", true, BuiltinType::Numeric(None)),
    ] {
        assert_eq!(
            number_literal_type(digits, negative),
            Some(expected),
            "{digits}, negative={negative}"
        );
    }
}

#[test]
fn rejects_non_numeric_tokens() {
    for digits in [
        "", "-1", "+1", " 1", "1 ", "0x", "0x_", "1__0", "1e", ".", "NaN", "Infinity", "0b2",
    ] {
        for negative in [false, true] {
            assert_eq!(number_literal_type(digits, negative), None, "{digits}");
        }
    }
}
