//! Built-in identities and spellings against PostgreSQL's catalog.

#[path = "support/containers.rs"]
mod containers;
#[path = "support/exit_slot.rs"]
mod exit_slot;
#[path = "support/postgres.rs"]
mod postgres;

use diesel::prelude::*;
use sql_values::postgres::{
    BuiltinType, CastError, CastValue, Literal, PgJsonb, TimePrecision, cast_literal, cast_value,
};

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

diesel::define_sql_function! {
    #[sql_name = "pg_temp.hashes_equality"]
    fn hashes_equality(type_oid: diesel::sql_types::Oid) -> diesel::sql_types::Nullable<diesel::sql_types::Bool>;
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
        assert_eq!(BuiltinType::from_catalog_name(&name), Some(builtin));
        assert_eq!(builtin.to_string(), spelling, "{name}");
        assert_eq!(builtin.diagnostic_name(), diagnostic, "{name}");
    }
    assert_eq!(count, BuiltinType::ALL.len());
    for builtin in BuiltinType::ALL {
        assert!(builtin.oid() < 10_000);
        assert_eq!(BuiltinType::from_oid(builtin.oid()), Some(*builtin));
        assert_eq!(
            BuiltinType::from_catalog_name(builtin.catalog_name()),
            Some(*builtin)
        );
    }
}

/// Each fixed identity hashes its equality exactly when PostgreSQL plans
/// `NOT IN (subquery)` over it as a hashed subplan.
#[test]
fn hashes_equality_matches_the_planner() {
    use diesel::connection::SimpleConnection;

    let mut connection = postgres::connect(&PG18, "18");
    connection
        .batch_execute(
            r"CREATE FUNCTION pg_temp.hashes_equality(type_oid oid) RETURNS boolean LANGUAGE plpgsql AS $$
            DECLARE
                plan text := '';
                line text;
            BEGIN
                IF (SELECT typtype FROM pg_type WHERE oid = type_oid) = 'p' THEN
                    RETURN NULL;
                END IF;
                FOR line IN EXECUTE format(
                    'EXPLAIN SELECT 1 FROM (SELECT NULL::%1$s AS c FROM generate_series(1, 2) OFFSET 0) s
                     WHERE c NOT IN (SELECT NULL::%1$s FROM generate_series(1, 2))',
                    type_oid::regtype
                ) LOOP
                    plan := plan || line;
                END LOOP;
                RETURN plan LIKE '%hashed SubPlan%';
            EXCEPTION WHEN undefined_function OR ambiguous_function THEN
                RETURN false;
            END $$",
        )
        .unwrap();
    let rows = pg_type::table
        .filter(pg_type::typnamespace.eq(11_u32))
        .filter(pg_type::oid.lt(10_000_u32))
        .select((pg_type::oid, hashes_equality(pg_type::oid)))
        .load::<(u32, Option<bool>)>(&mut connection)
        .unwrap();
    assert_eq!(rows.len(), BuiltinType::ALL.len());
    for (oid, hashes) in rows {
        let builtin = BuiltinType::from_oid(oid).unwrap();
        assert_eq!(builtin.hashes_equality(), hashes, "{builtin}");
    }
}

/// Unsupported targets do not become invalid-input or invalid-cast errors.
#[test]
fn unsupported_cast_targets() {
    for target in [
        BuiltinType::Money,
        BuiltinType::IntegerArray,
        BuiltinType::Record,
    ] {
        for literal in [
            Literal::Quoted("invalid"),
            Literal::Number("1"),
            Literal::Number("1e999999999"),
        ] {
            assert_eq!(cast_literal(literal, target), Err(CastError::Unsupported));
        }
        for value in [
            CastValue::Integer(1),
            CastValue::Text("invalid".into()),
            CastValue::Jsonb(PgJsonb::parse("1").unwrap()),
        ] {
            assert_eq!(cast_value(value, target), Err(CastError::Unsupported));
        }
    }
}

#[test]
fn quoted_interval_rejects_nul() {
    use sql_values::postgres::IntervalTypmod;

    assert_eq!(
        cast_literal(
            Literal::Quoted("1\0 day"),
            BuiltinType::Interval(IntervalTypmod::UNMODIFIED),
        ),
        Err(CastError::Unsupported),
    );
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
            BuiltinType::Time(Some(TimePrecision::new(precision))),
            BuiltinType::TimeArray(Some(TimePrecision::new(precision))),
            BuiltinType::TimeTz(Some(TimePrecision::new(precision))),
            BuiltinType::TimeTzArray(Some(TimePrecision::new(precision))),
            BuiltinType::Timestamp(Some(TimePrecision::new(precision))),
            BuiltinType::TimestampArray(Some(TimePrecision::new(precision))),
            BuiltinType::TimestampTz(Some(TimePrecision::new(precision))),
            BuiltinType::TimestampTzArray(Some(TimePrecision::new(precision))),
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
        BuiltinType::Money,
        BuiltinType::IntegerArray,
        BuiltinType::Record,
    ] {
        for input in ["{}", "{NULL}"] {
            assert_eq!(PgArray::parse(input, target), Err(CastError::Unsupported));
        }
        assert_eq!(empty.cast(target), Err(CastError::Unsupported));
    }
}

diesel::table! {
    pg_catalog.pg_attribute (attrelid, attnum) {
        attrelid -> Oid,
        attnum -> SmallInt,
        atttypid -> Oid,
        atttypmod -> Integer,
    }
}

diesel::define_sql_function! {
    fn to_regclass(name: diesel::sql_types::Text) -> diesel::sql_types::Oid;
}

fn check_declaration(
    connection: &mut PgConnection,
    declaration: &str,
    expected: Option<BuiltinType>,
) {
    use diesel::connection::SimpleConnection;

    // The typed DSL cannot declare a column with a dynamic type.
    let result = connection.batch_execute(&format!(
        "CREATE TEMP TABLE typmod_probe (value {declaration})"
    ));
    assert_eq!(
        result.is_ok(),
        expected.is_some(),
        "{declaration}: {result:?}"
    );
    if let Some(expected) = expected {
        let (oid, modifier, spelling) = pg_attribute::table
            .filter(pg_attribute::attrelid.eq(to_regclass("pg_temp.typmod_probe")))
            .filter(pg_attribute::attnum.eq(1_i16))
            .select((
                pg_attribute::atttypid,
                pg_attribute::atttypmod,
                format_type(pg_attribute::atttypid, pg_attribute::atttypmod.nullable()),
            ))
            .get_result::<(u32, i32, String)>(connection)
            .unwrap();
        assert_eq!(oid, expected.oid(), "{declaration}");
        assert_eq!(modifier, expected.typmod(), "{declaration}");
        assert_eq!(spelling, expected.to_string(), "{declaration}");
        connection.batch_execute("DROP TABLE typmod_probe").unwrap();
    }
}

#[test]
fn catalog_interval_modifiers() {
    use sql_values::postgres::{IntervalFields, IntervalTypmod};

    let mut connection = postgres::connect(&PG18, "18");
    for (fields, mask) in [
        (None, 32767),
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
        for precision in [
            None,
            Some(-1),
            Some(0),
            Some(3),
            Some(6),
            Some(7),
            Some(i32::MAX),
        ] {
            let modifier = match precision {
                None => IntervalTypmod::new(fields, None),
                Some(precision) => u8::try_from(precision.min(255))
                    .ok()
                    .and_then(|precision| IntervalTypmod::new(fields, Some(precision))),
            };
            let arguments = precision.map_or_else(
                || mask.to_string(),
                |precision| format!("{mask},{precision}"),
            );
            let declaration = format!("pg_catalog.interval({arguments})");
            check_declaration(
                &mut connection,
                &declaration,
                modifier.map(BuiltinType::Interval),
            );
            check_declaration(
                &mut connection,
                &format!("{declaration}[]"),
                modifier.map(BuiltinType::IntervalArray),
            );
            if let Some(modifier) = modifier {
                for input in [
                    "2 years 3 mons 4 days 05:06:07.987654",
                    "-2 years -3 mons -4 days -05:06:07.987654",
                    "infinity",
                    "-infinity",
                ] {
                    // The cast target is the catalog declaration under test.
                    let actual = diesel::select(diesel::dsl::sql::<diesel::sql_types::Text>(
                        &format!("('{input}'::interval::{declaration})::text"),
                    ))
                    .get_result::<String>(&mut connection)
                    .unwrap();
                    assert_eq!(
                        cast_literal(Literal::Quoted(input), BuiltinType::Interval(modifier))
                            .unwrap()
                            .to_string(),
                        actual,
                        "{declaration} {input}"
                    );
                }
            }
        }
    }
    for arguments in ["0", "1", "3", "32766", "32768", "-1", "8,-1", "8,3,4"] {
        for suffix in ["", "[]"] {
            check_declaration(
                &mut connection,
                &format!("pg_catalog.interval({arguments}){suffix}"),
                None,
            );
        }
    }
}

#[test]
fn catalog_length_modifiers() {
    use sql_values::postgres::{BitLength, CharLength};

    let mut connection = postgres::connect(&PG18, "18");
    for length in [
        -1_i32,
        0,
        1,
        10_485_760,
        10_485_761,
        83_886_080,
        83_886_081,
        i32::MAX,
    ] {
        let characters = usize::try_from(length).ok().and_then(CharLength::new);
        let bits = u32::try_from(length).ok().and_then(BitLength::new);
        for (name, scalar, array) in [
            (
                "bpchar",
                characters.map(|modifier| BuiltinType::Bpchar(Some(modifier))),
                characters.map(|modifier| BuiltinType::BpcharArray(Some(modifier))),
            ),
            (
                "varchar",
                characters.map(|modifier| BuiltinType::Varchar(Some(modifier))),
                characters.map(|modifier| BuiltinType::VarcharArray(Some(modifier))),
            ),
            (
                "bit",
                bits.map(|modifier| BuiltinType::Bit(Some(modifier))),
                bits.map(|modifier| BuiltinType::BitArray(Some(modifier))),
            ),
            (
                "varbit",
                bits.map(|modifier| BuiltinType::Varbit(Some(modifier))),
                bits.map(|modifier| BuiltinType::VarbitArray(Some(modifier))),
            ),
        ] {
            check_declaration(
                &mut connection,
                &format!("pg_catalog.{name}({length})"),
                scalar,
            );
            check_declaration(
                &mut connection,
                &format!("pg_catalog.{name}({length})[]"),
                array,
            );
            check_declaration(
                &mut connection,
                &format!("pg_catalog.{name}({length},1)"),
                None,
            );
        }
    }
}

#[test]
fn catalog_numeric_modifiers() {
    use sql_values::postgres::NumericTypmod;

    let mut connection = postgres::connect(&PG18, "18");
    for precision in [-1, 0, 1, 1000, 1001, i32::MAX] {
        for scale in [-1001, -1000, -1, 0, 1, 1000, 1001, i32::MAX] {
            let modifier = u16::try_from(precision).ok().and_then(|precision| {
                i16::try_from(scale)
                    .ok()
                    .and_then(|scale| NumericTypmod::new(precision, scale))
            });
            for arguments in [format!("{precision},{scale}"), format!("{precision}")] {
                let modifier = if arguments.contains(',') {
                    modifier
                } else {
                    u16::try_from(precision)
                        .ok()
                        .and_then(|precision| NumericTypmod::new(precision, 0))
                };
                check_declaration(
                    &mut connection,
                    &format!("pg_catalog.numeric({arguments})"),
                    modifier.map(|modifier| BuiltinType::Numeric(Some(modifier))),
                );
                check_declaration(
                    &mut connection,
                    &format!("pg_catalog.numeric({arguments})[]"),
                    modifier.map(|modifier| BuiltinType::NumericArray(Some(modifier))),
                );
            }
        }
    }
    check_declaration(&mut connection, "pg_catalog.numeric(1,2,3)", None);
}

#[test]
fn catalog_datetime_modifiers() {
    let mut connection = postgres::connect(&PG18, "18");
    for precision in [-1, 0, 1, 5, 6, 7, 255, 256, i32::MAX] {
        let modifier = u8::try_from(precision.min(255)).ok();
        for (name, scalar, array) in [
            (
                "time",
                modifier.map(|modifier| BuiltinType::Time(Some(TimePrecision::new(modifier)))),
                modifier.map(|modifier| BuiltinType::TimeArray(Some(TimePrecision::new(modifier)))),
            ),
            (
                "timetz",
                modifier.map(|modifier| BuiltinType::TimeTz(Some(TimePrecision::new(modifier)))),
                modifier
                    .map(|modifier| BuiltinType::TimeTzArray(Some(TimePrecision::new(modifier)))),
            ),
            (
                "timestamp",
                modifier.map(|modifier| BuiltinType::Timestamp(Some(TimePrecision::new(modifier)))),
                modifier.map(|modifier| {
                    BuiltinType::TimestampArray(Some(TimePrecision::new(modifier)))
                }),
            ),
            (
                "timestamptz",
                modifier
                    .map(|modifier| BuiltinType::TimestampTz(Some(TimePrecision::new(modifier)))),
                modifier.map(|modifier| {
                    BuiltinType::TimestampTzArray(Some(TimePrecision::new(modifier)))
                }),
            ),
        ] {
            check_declaration(
                &mut connection,
                &format!("pg_catalog.{name}({precision})"),
                scalar,
            );
            check_declaration(
                &mut connection,
                &format!("pg_catalog.{name}({precision})[]"),
                array,
            );
            check_declaration(
                &mut connection,
                &format!("pg_catalog.{name}({precision},1)"),
                None,
            );
        }
    }
}
