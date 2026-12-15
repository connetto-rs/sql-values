#![no_main]

use libfuzzer_sys::fuzz_target;
use sql_values::postgres::{
    BuiltinType, CastValue, CharLength, Literal, NumericTypmod, TimePrecision, cast_literal,
};

/// The `varchar(n)` and `char(n)` length the input's length picks.
fn char_length(len: usize) -> usize {
    len % 5 + 1
}

/// The target the input's length picks, so no input byte is spent choosing one.
fn target(len: usize) -> BuiltinType {
    let length = CharLength::new(char_length(len));
    match len % 20 {
        0 => BuiltinType::Boolean,
        1 => BuiltinType::Smallint,
        2 => BuiltinType::Integer,
        3 => BuiltinType::Bigint,
        4 => BuiltinType::Numeric(None),
        5 => BuiltinType::Numeric(NumericTypmod::new(4, 1)),
        6 => BuiltinType::Numeric(NumericTypmod::new(2, -1)),
        7 => BuiltinType::Text,
        8 => BuiltinType::Varchar(length),
        9 => BuiltinType::Bpchar(length),
        10 => BuiltinType::Date,
        11 => BuiltinType::Timestamp(u8::try_from(len % 8).ok().map(TimePrecision::new)),
        12 => BuiltinType::TimestampTz(u8::try_from(len % 8).ok().map(TimePrecision::new)),
        13 => BuiltinType::Time(u8::try_from(len % 8).ok().map(TimePrecision::new)),
        14 => BuiltinType::TimeTz(u8::try_from(len % 8).ok().map(TimePrecision::new)),
        15 => BuiltinType::Jsonb,
        16 => BuiltinType::Uuid,
        17 => BuiltinType::DoublePrecision,
        18 => BuiltinType::Real,
        _ => BuiltinType::Bpchar(None),
    }
}

/// A `varchar(n)` value has at most `n` characters and a `char(n)` value exactly `n`, and every
/// other value prints as text that reads back as the same value and the same text.
fn assert_reads_back(text: &str, target: BuiltinType, value: &CastValue) {
    let length = char_length(text.len());
    match (target, value) {
        (BuiltinType::Varchar(Some(_)), CastValue::Text(clipped)) => {
            assert!(clipped.chars().count() <= length, "{text:?} as {clipped:?}");
        }
        (BuiltinType::Bpchar(Some(_)), CastValue::Bpchar(padded)) => {
            assert_eq!(padded.as_str().chars().count(), length, "{text:?} as {padded:?}");
        }
        (BuiltinType::Text | BuiltinType::Varchar(None) | BuiltinType::Bpchar(None), _) => {}
        _ => {
            let printed = value.to_string();
            let reread = cast_literal(Literal::Quoted(&printed), target)
                .unwrap_or_else(|error| panic!("{text:?} printed as {printed:?}: {error}"));
            assert_eq!(&reread, value, "{text:?} printed as {printed:?}");
            assert_eq!(
                reread.to_string(),
                printed,
                "{text:?} printed as {printed:?}"
            );
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let Ok(text) = core::str::from_utf8(data) else {
        return;
    };
    let target = target(text.len());
    for literal in [Literal::Quoted(text), Literal::Number(text)] {
        if let Ok(value) = cast_literal(literal, target) {
            assert_reads_back(text, target, &value);
        }
    }
});
