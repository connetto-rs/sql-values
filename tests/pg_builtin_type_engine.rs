//! Built-in identities and spellings against PostgreSQL's catalog.

#[path = "support/containers.rs"]
mod containers;
#[path = "support/exit_slot.rs"]
mod exit_slot;
#[path = "support/postgres.rs"]
mod postgres;

use diesel::prelude::*;
use sql_values::postgres::{BuiltinType, CastError, Literal, cast_literal};

static PG18: postgres::Slot = exit_slot::ExitSlot::new();

diesel::table! {
    pg_catalog.pg_type (oid) {
        oid -> Oid,
        typname -> Text,
        typnamespace -> Oid,
    }
}

diesel::define_sql_function! {
    fn format_type(type_oid: diesel::sql_types::Oid, modifier: diesel::sql_types::Nullable<diesel::sql_types::Integer>) -> diesel::sql_types::Text;
}

/// Fixed identities cover the catalog exactly and preserve both spelling modes.
#[test]
fn fixed_catalog_identities_and_spellings() {
    let mut connection = postgres::connect(&PG18, "18");
    let rows = pg_type::table
        .filter(pg_type::typnamespace.eq(11_u32))
        .select((
            pg_type::oid,
            pg_type::typname,
            format_type(pg_type::oid, Some(-1)),
            format_type(pg_type::oid, None::<i32>),
        ))
        .load::<(u32, String, String, String)>(&mut connection)
        .unwrap();
    let mut count = 0;
    for (oid, name, spelling, diagnostic) in rows {
        let Some(builtin) = BuiltinType::from_oid(oid) else {
            assert!(oid >= 10_000, "missing {oid} {name}");
            continue;
        };
        count += 1;
        assert_eq!(builtin.oid(), oid);
        assert_eq!(builtin.catalog_name(), name);
        assert_eq!(builtin.to_string(), spelling, "{name}");
        assert_eq!(builtin.diagnostic_name(), diagnostic, "{name}");
    }
    assert_eq!(count, BuiltinType::ALL.len());
    for builtin in BuiltinType::ALL {
        assert!(builtin.oid() < 10_000);
        assert_eq!(BuiltinType::from_oid(builtin.oid()), Some(*builtin));
    }
}

/// Unsupported targets do not become invalid-input or invalid-cast errors.
#[test]
fn unsupported_cast_targets() {
    for target in [
        BuiltinType::Real,
        BuiltinType::IntegerArray,
        BuiltinType::Record,
    ] {
        for literal in [Literal::Quoted("invalid"), Literal::Number("1")] {
            assert_eq!(cast_literal(literal, target), Err(CastError::Unsupported));
        }
    }
}

/// Every modifier family and array counterpart uses PostgreSQL's encoding and spelling.
#[test]
fn modifiers_match_format_type() {
    use sql_values::postgres::{
        BitLength, CharLength, IntervalFields, IntervalTypmod, NumericTypmod,
    };

    let mut connection = postgres::connect(&PG18, "18");
    let mut cases = Vec::new();
    for (precision, scale) in [(1, 0), (4, 2), (2, -3), (1000, 1000), (1000, -1000)] {
        let modifier = NumericTypmod::new(precision, scale).unwrap();
        let encoded = (i32::from(precision) << 16) + (i32::from(scale) & 0x7ff) + 4;
        cases.extend([
            (BuiltinType::Numeric(Some(modifier)), encoded),
            (BuiltinType::NumericArray(Some(modifier)), encoded),
        ]);
    }
    for length in [1, 42, 10_485_760] {
        let modifier = CharLength::new(length).unwrap();
        let encoded = i32::try_from(length).unwrap() + 4;
        for builtin in [
            BuiltinType::Bpchar(Some(modifier)),
            BuiltinType::BpcharArray(Some(modifier)),
            BuiltinType::Varchar(Some(modifier)),
            BuiltinType::VarcharArray(Some(modifier)),
        ] {
            cases.push((builtin, encoded));
        }
    }
    for length in [1, 42, 83_886_080] {
        let modifier = BitLength::new(length).unwrap();
        let encoded = i32::try_from(length).unwrap();
        for builtin in [
            BuiltinType::Bit(Some(modifier)),
            BuiltinType::BitArray(Some(modifier)),
            BuiltinType::Varbit(Some(modifier)),
            BuiltinType::VarbitArray(Some(modifier)),
        ] {
            cases.push((builtin, encoded));
        }
    }
    assert!(BitLength::new(0).is_none());
    assert!(BitLength::new(83_886_081).is_none());
    for precision in [0, 1, 2, 3, 4, 5, 6, 7, 255] {
        for builtin in [
            BuiltinType::Time(Some(precision)),
            BuiltinType::TimeArray(Some(precision)),
            BuiltinType::TimeTz(Some(precision)),
            BuiltinType::TimeTzArray(Some(precision)),
            BuiltinType::Timestamp(Some(precision)),
            BuiltinType::TimestampArray(Some(precision)),
            BuiltinType::TimestampTz(Some(precision)),
            BuiltinType::TimestampTzArray(Some(precision)),
        ] {
            cases.push((builtin, i32::from(precision.min(6))));
        }
    }
    for (fields, mask) in [
        (None, 0x7fff),
        (Some(IntervalFields::Year), 4),
        (Some(IntervalFields::Month), 2),
        (Some(IntervalFields::Day), 8),
        (Some(IntervalFields::Hour), 1024),
        (Some(IntervalFields::Minute), 2048),
        (Some(IntervalFields::Second), 4096),
        (Some(IntervalFields::YearToMonth), 6),
        (Some(IntervalFields::DayToHour), 1032),
        (Some(IntervalFields::DayToMinute), 3080),
        (Some(IntervalFields::DayToSecond), 7176),
        (Some(IntervalFields::HourToMinute), 3072),
        (Some(IntervalFields::HourToSecond), 7168),
        (Some(IntervalFields::MinuteToSecond), 6144),
    ] {
        for precision in [None, Some(0), Some(3), Some(6), Some(7)] {
            let Some(modifier) = IntervalTypmod::new(fields, precision) else {
                continue;
            };
            let encoded = if fields.is_none() && precision.is_none() {
                -1
            } else {
                (mask << 16) | precision.map_or(0xffff, |digits| i32::from(digits.min(6)))
            };
            cases.extend([
                (BuiltinType::Interval(modifier), encoded),
                (BuiltinType::IntervalArray(modifier), encoded),
            ]);
        }
    }
    for (builtin, encoded) in cases {
        assert_eq!(builtin.typmod(), encoded, "{builtin:?}");
        let spelling = diesel::select(format_type(builtin.oid(), Some(encoded)))
            .get_result::<String>(&mut connection)
            .unwrap();
        assert_eq!(builtin.to_string(), spelling, "{builtin:?}");
    }
}

/// Empty and null-only arrays still reject unsupported element identities.
#[test]
fn arrays_reject_unsupported_elements_without_values() {
    use sql_values::postgres::PgArray;

    let empty = PgArray::parse("{}", BuiltinType::Integer).unwrap();
    for target in [
        BuiltinType::Real,
        BuiltinType::IntegerArray,
        BuiltinType::Record,
    ] {
        for input in ["{}", "{NULL}"] {
            assert_eq!(PgArray::parse(input, target), Err(CastError::Unsupported));
        }
        assert_eq!(empty.cast(target), Err(CastError::Unsupported));
    }
}
