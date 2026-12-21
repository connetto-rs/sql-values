//! Explicit casts of literals answered as PostgreSQL 18 answers them, each value by the text its
//! output function prints and each refusal by the message PostgreSQL raises.

#[path = "support/containers.rs"]
mod containers;
#[path = "support/exit_slot.rs"]
mod exit_slot;
#[path = "support/pg18.rs"]
mod pg18;
#[path = "support/postgres.rs"]
mod postgres;

use core::{cmp::Ordering, hash::BuildHasher};
use std::hash::RandomState;

use diesel::{
    dsl::sql,
    prelude::*,
    sql_types::{Bool, Integer, Text},
};
use pg18::{connect, pg_nullable_text, pg_order, pg_text, quoted};
use sql_values::postgres::{
    BuiltinType, CastError, CastValue, CharLength, IntegerType, IntervalFields, IntervalTypmod,
    JsonbError, JsonbKind, Literal, NumericError, NumericTypmod, PgBpchar, PgNumeric, PgValue,
    TimePrecision, cast_literal, cast_text, cast_value, number_constant,
};

/// Every target with the SQL that names it.
fn targets() -> Vec<(&'static str, BuiltinType)> {
    let length = |n| Some(CharLength::new(n).expect("a valid length"));
    let numeric = |p, s| BuiltinType::Numeric(Some(NumericTypmod::new(p, s).expect("a typmod")));
    let interval = |fields, precision| {
        BuiltinType::Interval(IntervalTypmod::new(fields, precision).expect("a typmod"))
    };
    vec![
        ("boolean", BuiltinType::Boolean),
        ("smallint", BuiltinType::Smallint),
        ("integer", BuiltinType::Integer),
        ("bigint", BuiltinType::Bigint),
        ("numeric", BuiltinType::Numeric(None)),
        ("numeric(4,1)", numeric(4, 1)),
        ("numeric(3)", numeric(3, 0)),
        ("numeric(2,-1)", numeric(2, -1)),
        ("numeric(3,3)", numeric(3, 3)),
        ("numeric(1000,500)", numeric(1000, 500)),
        ("text", BuiltinType::Text),
        ("varchar", BuiltinType::Varchar(None)),
        ("varchar(1)", BuiltinType::Varchar(length(1))),
        ("varchar(3)", BuiltinType::Varchar(length(3))),
        ("char", BuiltinType::Bpchar(length(1))),
        ("char(4)", BuiltinType::Bpchar(length(4))),
        ("bpchar", BuiltinType::Bpchar(None)),
        ("name", BuiltinType::Name),
        ("date", BuiltinType::Date),
        ("timestamp", BuiltinType::Timestamp(None)),
        (
            "timestamp(0)",
            BuiltinType::Timestamp(Some(TimePrecision::new(0))),
        ),
        (
            "timestamp(3)",
            BuiltinType::Timestamp(Some(TimePrecision::new(3))),
        ),
        (
            "timestamp(6)",
            BuiltinType::Timestamp(Some(TimePrecision::new(6))),
        ),
        ("timestamptz", BuiltinType::TimestampTz(None)),
        (
            "timestamptz(0)",
            BuiltinType::TimestampTz(Some(TimePrecision::new(0))),
        ),
        ("time", BuiltinType::Time(None)),
        ("time(0)", BuiltinType::Time(Some(TimePrecision::new(0)))),
        ("time(1)", BuiltinType::Time(Some(TimePrecision::new(1)))),
        ("time(3)", BuiltinType::Time(Some(TimePrecision::new(3)))),
        ("time(6)", BuiltinType::Time(Some(TimePrecision::new(6)))),
        ("time(9)", BuiltinType::Time(Some(TimePrecision::new(9)))),
        ("timetz", BuiltinType::TimeTz(None)),
        (
            "timetz(0)",
            BuiltinType::TimeTz(Some(TimePrecision::new(0))),
        ),
        (
            "timetz(1)",
            BuiltinType::TimeTz(Some(TimePrecision::new(1))),
        ),
        ("interval", interval(None, None)),
        ("interval(0)", interval(None, Some(0))),
        ("interval year", interval(Some(IntervalFields::Year), None)),
        (
            "interval month",
            interval(Some(IntervalFields::Month), None),
        ),
        ("interval day", interval(Some(IntervalFields::Day), None)),
        ("interval hour", interval(Some(IntervalFields::Hour), None)),
        (
            "interval minute",
            interval(Some(IntervalFields::Minute), None),
        ),
        (
            "interval second(1)",
            interval(Some(IntervalFields::Second), Some(1)),
        ),
        (
            "interval year to month",
            interval(Some(IntervalFields::YearToMonth), None),
        ),
        (
            "interval day to minute",
            interval(Some(IntervalFields::DayToMinute), None),
        ),
        (
            "interval hour to second(3)",
            interval(Some(IntervalFields::HourToSecond), Some(3)),
        ),
        ("jsonb", BuiltinType::Jsonb),
        ("uuid", BuiltinType::Uuid),
        ("real", BuiltinType::Real),
        ("float8", BuiltinType::DoublePrecision),
    ]
}

/// String constants reaching every input function's branches.
const QUOTED: &[&str] = &[
    // boolean
    "t",
    "TRUE",
    "tr",
    "True ",
    "  yes",
    "y",
    "Ye",
    "no",
    "N",
    "on",
    "ON",
    "of",
    "Off",
    "o",
    "onn",
    "ofx",
    "truex",
    "1",
    "0",
    "10",
    "",
    "  ",
    "\x0bf\x0c",
    // integers
    "-0",
    "+12",
    " 12 ",
    "\t12\n",
    "\x0b12",
    "2.5",
    "1e2",
    "0x1F",
    "-0x80000000",
    "0X7fff",
    "0o17",
    "0b101",
    "0b_1",
    "0x_1F",
    "1_000",
    "_1",
    "1_",
    "1__0",
    "0x",
    "0x1_",
    "-0x",
    "32767",
    "32768",
    "-32768",
    "-32769",
    "2147483647",
    "2147483648",
    "-2147483648",
    "-2147483649",
    "2147483649x",
    "21474836480x",
    "9223372036854775807",
    "9223372036854775808",
    "-9223372036854775808",
    "-9223372036854775809",
    "99999999999999999999x",
    "0x8000000000000000",
    "-0x8000000000000000",
    "abc",
    "- 5",
    "+-5",
    "１２",
    // numeric
    "1.50",
    ".5",
    "5.",
    "-0.0",
    "1e-3",
    "1.5E+3",
    "1_000.5",
    "1_000_.5",
    "1._5",
    "1e1_0",
    "1e_1",
    "1e",
    ".e5",
    "NaN",
    "nan",
    "-NaN",
    "+NaN",
    "Infinity",
    "-inf",
    "+INF",
    "infinity ",
    "infx",
    "Infinityx",
    "2.7",
    "-2.7",
    "12.345",
    "99.95",
    "123.45",
    "0.0005",
    "-0.0004",
    "0.05",
    "15",
    "95",
    "1e1000",
    "-1e-500",
    "1e131072",
    "1e-16383",
    "1e-16384",
    "0e-16384",
    "1e1073741823",
    "1e1073741824x",
    "0x1F.5",
    "0xFFFFFFFFFFFFFFFFFFFF",
    "-0b1111",
    "1e2x",
    "0.00049",
    "0.5",
    "-0.5",
    "9223372036854775807.5",
    "-9223372036854775808.5",
    // character
    "abc",
    "abc  ",
    "ab",
    "héllo",
    "日本語テキスト",
    "  lead",
    "a'b",
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaab",
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaéb",
    // date and time
    "2026-01-01",
    "2026-01-01 23:00",
    "2026-01-01T23:00:00+05",
    "2026-01-01 23:00:00.6",
    "2026-01-01 23:00:00.5",
    "2026-01-01 23:00:00.4999995",
    "2026-01-01 23:00:00.123456",
    "2026-01-01 23:00+0530",
    "2026-01-01 23:00-15:59:59",
    "2026-01-01 23:00+16",
    "2026-01-01 23:00Z",
    "2026-01-01 BC",
    "2026-01-01 23:00:00.5 BC",
    "0001-01-01 BC",
    "0000-01-01",
    "0000-01-01 BC",
    "2026-13-01",
    "2026-00-01",
    "2026-01-00",
    "2026-02-29",
    "2024-02-29",
    "2026-04-31",
    "0001-02-29 BC",
    "4714-11-24 BC",
    "4714-11-23 BC",
    "4714-11-23 23:00-02 BC",
    "4714-11-24 00:00+01 BC",
    "4714-10-31 23:00-02 BC",
    "4714-11-24 00:00:00.4 BC",
    "4714-11-24 00:00:00.6 BC",
    "4715-01-01 BC",
    "300000-01-01 BC",
    "100000-01-01",
    "262142-12-31 23:59:59.999999",
    " 2026-01-01 ",
    "\t2026-01-01\n",
    "2026-01-01 24:00",
    "2026-01-01 23:60",
    "2026-01-01 23:59:60",
    "today",
    "now",
    "epoch",
    "infinity",
    "01/02/2026",
    "2026-1-1",
    "1999-12-31 23:59:59.5",
    "2000-01-01 00:00:00.5",
    "1999-12-31 23:59:59.4999",
    "2030-01-01 00:00:00+02",
    "2030-01-01 00:00:00",
    "2030-01-01 00:00:00.5+00:00:01",
    "5874897-12-31",
    "5874898-01-01",
    "5874897-12-31 BC",
    "294276-12-31 23:59:59.999999",
    "294276-12-31 23:59:59.9999995",
    "294277-01-01 00:59:59+01",
    "294276-12-31 23:59:59.6",
    "294277-01-01",
    "4714-11-23 23:59:59.999999 BC",
    "12345678-01-01",
    "1000000000-01-01",
    "2147483648-01-01",
    "+infinity",
    "-infinity",
    " -INFINITY ",
    "Infinity",
    "EPOCH",
    "2026-01-01 24:00:01",
    "2026-01-01 24:00:00.5",
    "2026-01-01 23:59:60.5",
    "2026-01-01 25:00+16",
    "2026-01-01 23:61+16",
    "2026-13-01 12:00+16",
    "2026-01-01 12:00:00.1234565",
    "2026-01-01 12:00:00.1234575",
    "2026-01-01 12:00:00.",
    "2026-01-01  12:00",
    "2026-01-01t12:00",
    "2026-01-01 12:00:00z",
    "2026-01-01 12:00:00 Z",
    "2026-01-01 12:00:00 +05",
    "2026-01-01 12:00+5",
    "2026-01-01 12:00+123",
    "2026-01-01 12:00+05:3",
    "2026-01-01 12:00+0560",
    "2026-01-01 12:00+05:30:60",
    "2026-01-01 12:00-00:00:01",
    "2026-01-01 12:00:00 bc",
    "2026-01-01 12:00:00BC",
    "2026-01-01BC",
    "2026-01-01 AD",
    "2026-01-01 12:00 AD",
    "2026-01-01 12:00:00 BC AD",
    "10000-01-01",
    "2026-01-01 12:00:00Z BC",
    "2026-01-01 12:00 CEST",
    "2026-01-01 12:00CEST",
    "2026-01-01 12:00 cest bc",
    "2026-01-01 12:00 BC CEST",
    "2026-01-01 12:00 CEST CET",
    "2026-01-01 12:00+01 CET",
    "2026-01-01 MSK",
    "2010-07-15 12:00 MSK",
    "2012-01-15 12:00 msk",
    "2026-01-01 12:00 zulu",
    "2026-01-01 12:00 UTC",
    "2026-01-01 12:00 factory",
    "2026-01-01 12:00 nowhere",
    "4714-11-24 00:30 BC CET",
    "294276-12-31 23:30 CET",
    "294277-01-01 00:30 CET",
    "12:34:56.789",
    "12:34:56.75",
    "12:34:56.25",
    "12:34:56.123456",
    "23:59:59.99",
    "23:59:59.5",
    "23:59:59.9999995",
    "00:00:00.4",
    "24:00:00",
    "allballs",
    "23:59:59.99+02",
    "12:00:00.05-05:30",
    "00:00:00.5+15:59",
    // jsonb
    r#"{"b": [1, 2.50, null], "a": {"y": true, "x": false}, "a": "last"}"#,
    r#" [ "\u00e9\ud83d\ude00\n\/", -0.0, 1E+2, 0e0 ] "#,
    "null",
    "true",
    "\"t\"",
    "-12.5e-1",
    "[]",
    "{}",
    "[1,]",
    r#"{"a" 1}"#,
    r#"{"a":1 "b":2}"#,
    "{1:2}",
    "[1 2]",
    "1 2",
    "[",
    r#""\u0000""#,
    r#""\udc00""#,
    r#""\ud800\ud800""#,
    r#""\u12g4""#,
    r#""\x""#,
    "\"a\tb\"",
    "01",
    "+1",
    ".5",
    "1e1000000",
    "1e-2000000000",
    "nul",
    // uuid
    "A0EEBC99-9C0B-4EF8-BB6D-6BB9BD380A11",
    "{a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11}",
    "a0ee-bc99-9c0b4ef8-bb6d-6bb9-bd38-0a11",
    "a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11 ",
    "a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a1",
    // interval
    "90 minutes",
    "-90 minutes",
    "1.75",
    "-1.75",
    "3 4",
    "1:30.5",
    "1-2",
    "1 year 2 mons 3 days 04:05:06.789",
    "-1 days +23:59:59.999999",
    "P1Y2M3DT4H5M6.5S",
    "@ 1 hour ago",
    "infinity",
    "-infinity",
    "178956971 years",
    "9223372036854775807 usecs",
    "P1000000000000000D",
];

/// Numeric constants of every lexer token and every type `make_const` gives them.
const NUMBERS: &[&str] = &[
    "0",
    "-0",
    "2",
    "2.5",
    "-2.5",
    "2.7",
    "-2.7",
    "1e2",
    "1.5e-3",
    "1.50",
    ".5",
    "5.",
    "1_000",
    "0x1F",
    "-0x1F",
    "0o17",
    "0b101",
    "0x_1F",
    "32767",
    "32768",
    "-32768",
    "-32769",
    "2147483647",
    "2147483648",
    "-2147483648",
    "-2147483649",
    "9223372036854775807",
    "9223372036854775808",
    "-9223372036854775808",
    "-9223372036854775809",
    "9223372036854775807.4",
    "9223372036854775807.5",
    "-9223372036854775808.5",
    "0xFFFFFFFFFFFFFFFFF",
    "-0x8000000000000000",
    "1e20",
    "12.345",
    "99.95",
    "0.0005",
    "-0.0004",
    "12345",
    "1e-16383",
    "1e-16384",
    "1e1073741824",
    "1.e5",
    "0.5",
    "-0.5",
    "1__0",
    "0x",
    "1e",
    "abc",
    "--1",
];

/// Every literal under every target, skipping the casts the crate declines.
#[test]
#[cfg_attr(not(feature = "tzdb"), ignore = "reads IANA zone names")]
fn pg18_casts_every_literal_to_every_target() {
    let mut conn = connect();
    let mut mismatches = Vec::new();
    let mut answered = 0;
    let literals = QUOTED
        .iter()
        .map(|&text| (Literal::Quoted(text), quoted(text)))
        .chain(
            NUMBERS
                .iter()
                .map(|&text| (Literal::Number(text), format!("({text})"))),
        );
    for (literal, sql_literal) in literals {
        for (type_name, target) in targets() {
            let got = match cast_literal(literal, target) {
                Err(CastError::Unsupported) => continue,
                got => got.map(|value| value.to_string()),
            };
            answered += 1;
            let expression = format!("{sql_literal}::{type_name}");
            let expected = pg_text(&mut conn, &expression);
            if got != expected {
                mismatches.push(format!(
                    "{expression}: crate {got:?}, PostgreSQL {expected:?}"
                ));
            }
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
    assert!(answered > 2_000, "only {answered} casts answered");
}

/// Every quoted literal as a `text` value under every target, skipping the casts the crate
/// declines.
#[test]
#[cfg_attr(not(feature = "tzdb"), ignore = "reads IANA zone names")]
fn pg18_casts_every_text_to_every_target() {
    let mut conn = connect();
    let mut mismatches = Vec::new();
    let mut answered = 0;
    for &text in QUOTED {
        for (type_name, target) in targets() {
            let got = match cast_text(text, target) {
                Err(CastError::Unsupported) => continue,
                got => got.map(|value| value.to_string()),
            };
            answered += 1;
            let expression = format!("({}::text)::{type_name}", quoted(text));
            let expected = pg_text(&mut conn, &expression);
            if got != expected {
                mismatches.push(format!(
                    "{expression}: crate {got:?}, PostgreSQL {expected:?}"
                ));
            }
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
    assert!(answered > 1_000, "only {answered} casts answered");
}

fn numeric(text: &str) -> PgNumeric {
    match cast_literal(Literal::Quoted(text), BuiltinType::Numeric(None)) {
        Ok(CastValue::Numeric(value)) => value,
        other => panic!("{text:?}::numeric: {other:?}"),
    }
}

/// PostgreSQL's `numeric_cmp` of two literals it reads.
fn pg_numeric_cmp(conn: &mut PgConnection, left: &str, right: &str) -> Ordering {
    // Raw SQL, since diesel has no typed cast from `text` to `numeric`.
    let cmp: i32 = diesel::select(
        sql::<Integer>("numeric_cmp(")
            .bind::<Text, _>(left)
            .sql("::numeric, ")
            .bind::<Text, _>(right)
            .sql("::numeric)"),
    )
    .get_result(conn)
    .unwrap_or_else(|e| panic!("numeric_cmp({left:?}, {right:?}): {e}"));
    cmp.cmp(&0)
}

/// Every pair of numerics, in both orders, orders as `numeric_cmp` orders it, and equal pairs hash
/// equal.
#[test]
fn pg18_orders_and_equates_every_numeric_pair() {
    let mut conn = connect();
    let texts = [
        "NaN",
        "Infinity",
        "-Infinity",
        "0",
        "-0.00",
        "0.000",
        "1",
        "1.0",
        "1.50",
        "1.5",
        "-1.5",
        "-1.50",
        "10",
        "1e1",
        "9.99",
        "-9.99",
        "-10",
        "0.001",
        "-0.001",
        "1e100",
        "-1e100",
        "123456789012345678901234567890",
        "123456789012345678901234567891",
        "0.1",
        "0.10000001",
    ];
    let hasher = RandomState::new();
    let mut mismatches = Vec::new();
    for left_text in &texts {
        for right_text in &texts {
            let (left, right) = (numeric(left_text), numeric(right_text));
            let expected = pg_numeric_cmp(&mut conn, left_text, right_text);
            if left.cmp(&right) != expected {
                mismatches.push(format!(
                    "{left_text:?} vs {right_text:?}: crate {:?}, PostgreSQL {expected:?}",
                    left.cmp(&right)
                ));
            }
            if expected == Ordering::Equal && hasher.hash_one(&left) != hasher.hash_one(&right) {
                mismatches.push(format!(
                    "{left_text:?} and {right_text:?} are equal but hash apart"
                ));
            }
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

/// Typed values of every source type, each as the literal and the type PostgreSQL reads it as.
const VALUES: &[(&str, &str)] = &[
    ("true", "boolean"),
    ("false", "boolean"),
    ("0", "smallint"),
    ("-32768", "smallint"),
    ("1", "integer"),
    ("0", "integer"),
    ("-1", "integer"),
    ("40000", "integer"),
    ("-2147483648", "integer"),
    ("1", "bigint"),
    ("40000", "bigint"),
    ("2147483648", "bigint"),
    ("-9223372036854775808", "bigint"),
    ("9007199254740993", "bigint"),
    ("0", "numeric"),
    ("0.1000000000000000055511151231257827", "numeric"),
    ("1e400", "numeric"),
    ("-1e-400", "numeric"),
    ("0", "float8"),
    ("-0", "float8"),
    ("0.1", "float8"),
    ("0.1234567890123456789", "float8"),
    ("2.5", "float8"),
    ("3.5", "float8"),
    ("-2.5", "float8"),
    ("32767.5", "float8"),
    ("2147483647.5", "float8"),
    ("-2147483648.5", "float8"),
    ("1e20", "float8"),
    ("9223372036854775807", "float8"),
    ("-9223372036854775808", "float8"),
    ("1e300", "float8"),
    ("1.5e-7", "float8"),
    ("4.9e-324", "float8"),
    ("NaN", "float8"),
    ("Infinity", "float8"),
    ("-Infinity", "float8"),
    ("0", "real"),
    ("-0", "real"),
    ("0.1", "real"),
    ("2.5", "real"),
    ("3.5", "real"),
    ("-2.5", "real"),
    ("32767.5", "real"),
    ("16777217", "real"),
    ("2147483520", "real"),
    ("2147483647", "real"),
    ("-2147483648", "real"),
    ("9223371487098961920", "real"),
    ("9223372036854775807", "real"),
    ("1e20", "real"),
    ("3.4028235e38", "real"),
    ("1.4e-45", "real"),
    ("NaN", "real"),
    ("Infinity", "real"),
    ("-Infinity", "real"),
    ("1e-40", "float8"),
    ("3.4028235677973366e38", "float8"),
    ("2.5", "numeric"),
    ("-2.5", "numeric"),
    ("1.50", "numeric"),
    ("12.345", "numeric"),
    ("32767.5", "numeric"),
    ("2147483647.5", "numeric"),
    ("9223372036854775807.5", "numeric"),
    ("1e20", "numeric"),
    ("NaN", "numeric"),
    ("Infinity", "numeric"),
    ("-Infinity", "numeric"),
    ("x", "text"),
    ("t", "text"),
    (" yes ", "text"),
    (" 12 ", "text"),
    ("2.5", "text"),
    ("0x1F", "text"),
    ("2026-01-01", "text"),
    ("2026-01-01 10:00:00.5", "text"),
    ("ab  ", "text"),
    ("abcdef", "varchar"),
    ("ab", "char(4)"),
    ("t", "char(4)"),
    ("12", "char(4)"),
    ("ab  ", "bpchar"),
    (
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  x",
        "bpchar",
    ),
    ("ab  ", "name"),
    ("12", "name"),
    ("2026-01-01", "date"),
    ("4714-11-24 BC", "date"),
    ("294276-12-31", "date"),
    ("294277-01-01", "date"),
    ("5874897-12-31", "date"),
    ("infinity", "date"),
    ("-infinity", "date"),
    ("2026-01-01 23:59:59.9", "timestamp"),
    ("2026-01-01 10:00:00.123456", "timestamp"),
    ("294276-12-31 23:59:59.999999", "timestamp"),
    ("4714-11-24 00:00:00 BC", "timestamp"),
    ("infinity", "timestamp"),
    ("-infinity", "timestamp"),
    ("12:34:56.789", "time"),
    ("23:59:59.99", "time"),
    ("24:00:00", "time"),
    ("00:00:00", "time"),
    ("23:59:59.99+02", "timetz"),
    ("12:00:00.05-05:30", "timetz"),
    ("2026-01-01 10:00:00.5+02", "timestamptz"),
    ("infinity", "timestamptz"),
    ("null", "jsonb"),
    ("true", "jsonb"),
    ("false", "jsonb"),
    ("1.5", "jsonb"),
    ("-2.5", "jsonb"),
    ("12.345", "jsonb"),
    ("40000", "jsonb"),
    ("3e9", "jsonb"),
    ("1e20", "jsonb"),
    ("\"12\"", "jsonb"),
    ("[1]", "jsonb"),
    (r#"{"b": 1, "a": [true, "x\ny"]}"#, "jsonb"),
    (r#" {"a": 1} "#, "text"),
    ("[1,", "text"),
    ("A0EEBC99-9C0B-4EF8-BB6D-6BB9BD380A11", "uuid"),
    ("{00000000000000000000000000000000}", "uuid"),
    ("a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11", "text"),
    ("a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11", "char(4)"),
    ("1.75", "text"),
    ("90 minutes", "text"),
    ("1.75", "char(4)"),
    ("90 minutes", "interval"),
    ("-90 minutes", "interval"),
    ("1 year 2 mons 3 days 04:05:06.789", "interval"),
    ("-1 days +23:59:59.999999", "interval"),
    ("26:00:00.05", "interval"),
    ("-26:00:00", "interval"),
    ("9223372036854775807 usecs", "interval"),
    ("-9223372036854775807 usecs", "interval"),
    ("infinity", "interval"),
    ("-infinity", "interval"),
    ("1.75", "interval minute"),
    ("1:30.55", "interval hour to second(3)"),
];

/// Every typed value under every target, skipping the casts the crate declines.
#[test]
fn pg18_casts_every_value_to_every_target() {
    let mut conn = connect();
    let mut mismatches = Vec::new();
    let mut answered = 0;
    let all_targets = targets();
    for &(text, source_name) in VALUES {
        let source = all_targets
            .iter()
            .find(|(name, _)| *name == source_name)
            .map_or_else(|| panic!("{source_name}"), |&(_, target)| target);
        let value = cast_literal(Literal::Quoted(text), source)
            .unwrap_or_else(|error| panic!("{text:?}::{source_name}: {error}"));
        for &(type_name, target) in &all_targets {
            let got = match cast_value(value.clone(), target) {
                Err(CastError::Unsupported) => continue,
                got => got.map(|value| value.map(|value| value.to_string())),
            };
            answered += 1;
            let expression = format!("({}::{source_name})::{type_name}", quoted(text));
            let expected = pg_nullable_text(&mut conn, &expression);
            if got != expected {
                mismatches.push(format!(
                    "{expression}: crate {got:?}, PostgreSQL {expected:?}"
                ));
            }
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
    assert!(answered > 1_000, "only {answered} casts answered");
}

/// Every numeric constant gets the type and the value PostgreSQL's `make_const` gives it.
#[test]
fn pg18_types_every_numeric_constant() {
    let mut conn = connect();
    let mut mismatches = Vec::new();
    for &text in NUMBERS {
        let got = match number_constant(text) {
            Err(CastError::Unsupported) => continue,
            got => got.map(|value| {
                let type_name = match value {
                    CastValue::Integer(_) => "integer",
                    CastValue::Bigint(_) => "bigint",
                    CastValue::Numeric(_) => "numeric",
                    other => panic!("{text:?} typed as {other:?}"),
                };
                format!("{type_name}|{value}")
            }),
        };
        let expression = format!("pg_typeof({text})::text || '|' || ({text})::text");
        let expected = pg_text(&mut conn, &expression);
        if got != expected {
            mismatches.push(format!("{text}: crate {got:?}, PostgreSQL {expected:?}"));
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

const INTEGER_TYPES: [IntegerType; 3] = [
    IntegerType::Smallint,
    IntegerType::Integer,
    IntegerType::Bigint,
];

/// Every arithmetic operator over every pair of integer types gives the type
/// [`IntegerType::wider`] names.
#[test]
fn pg18_types_integer_arithmetic_as_the_wider_type() {
    let mut conn = connect();
    let mut mismatches = Vec::new();
    for left in INTEGER_TYPES {
        for right in INTEGER_TYPES {
            let got = Ok(BuiltinType::from(left.wider(right)).to_string());
            let (left, right) = (BuiltinType::from(left), BuiltinType::from(right));
            for operator in ["+", "-", "*", "/", "%"] {
                let expression = format!("pg_typeof(6::{left} {operator} 4::{right})::text");
                let expected = pg_text(&mut conn, &expression);
                if got != expected {
                    mismatches.push(format!(
                        "{expression}: crate {got:?}, PostgreSQL {expected:?}"
                    ));
                }
            }
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

/// Every integer type holds the `bigint` values PostgreSQL's cast keeps, across
/// [`IntegerType::range`], and refuses the rest with PostgreSQL's error.
#[test]
fn pg18_holds_every_bigint_in_every_integer_type() {
    let (i16_min, i16_max) = (i64::from(i16::MIN), i64::from(i16::MAX));
    let (i32_min, i32_max) = (i64::from(i32::MIN), i64::from(i32::MAX));
    let values = [
        i64::MIN,
        i64::MIN + 1,
        i32_min - 1,
        i32_min,
        i16_min - 1,
        i16_min,
        0,
        i16_max,
        i16_max + 1,
        i32_max,
        i32_max + 1,
        i64::MAX,
    ];
    let mut conn = connect();
    let mut mismatches = Vec::new();
    for integer in INTEGER_TYPES {
        for value in values {
            let got = integer.value(value).map(|value| value.to_string());
            if integer.range().contains(&value) != got.is_ok() {
                mismatches.push(format!("{integer:?} {value}: range disagrees with {got:?}"));
            }
            let expression = format!("'{value}'::bigint::{}", BuiltinType::from(integer));
            let expected = pg_text(&mut conn, &expression);
            if got != expected {
                mismatches.push(format!(
                    "{expression}: crate {got:?}, PostgreSQL {expected:?}"
                ));
            }
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

/// Texts a `char(n)` row image or a literal carries, blank-padded or not, with the blanks
/// PostgreSQL drops and the whitespace it keeps.
const BPCHARS: &[&str] = &[
    "",
    " ",
    "    ",
    "ab",
    "ab ",
    "ab  ",
    "ab   ",
    " ab",
    " ab ",
    "a b",
    "AB",
    "ab\t",
    "ab\t ",
    "ab\n",
    "ab\u{a0}",
    "ab\u{3000}",
    "é",
    "é  ",
];

/// What PostgreSQL's `=` answers for `left = right`, both written inline.
fn pg_equal(conn: &mut PgConnection, left: &str, right: &str) -> bool {
    // Raw SQL with the literals inline, since a bound parameter is typed `text` and resolves
    // the operator as `text` does, never as the unknown literal under test.
    diesel::select(sql::<Bool>(&format!("{left} = {right}")))
        .get_result(conn)
        .unwrap_or_else(|e| panic!("{left} = {right}: {e}"))
}

/// Every pair of `bpchar` values equates as `bpchareq` does, against an untyped literal, a
/// `varchar`, a `bpchar` and a `char(n)`, and equal pairs hash equal.
#[test]
fn pg18_equates_every_bpchar_pair() {
    let mut conn = connect();
    let hasher = RandomState::new();
    let mut mismatches = Vec::new();
    for left_text in BPCHARS {
        let left = PgBpchar::new(*left_text);
        for right_text in BPCHARS {
            let right = PgBpchar::new(*right_text);
            for right_sql in [
                quoted(right_text),
                format!("{}::varchar", quoted(right_text)),
                format!("{}::bpchar", quoted(right_text)),
            ] {
                let expected = pg_equal(
                    &mut conn,
                    &format!("{}::bpchar", quoted(left_text)),
                    &right_sql,
                );
                if (left == right) != expected {
                    mismatches.push(format!(
                        "{left_text:?}::bpchar = {right_sql}: crate {}, PostgreSQL {expected}",
                        left == right
                    ));
                }
            }
            if left == right && hasher.hash_one(&left) != hasher.hash_one(&right) {
                mismatches.push(format!(
                    "{left_text:?} and {right_text:?} are equal but hash apart"
                ));
            }
        }
        let column = format!("{}::char(4)", quoted(left_text));
        let padded = match cast_literal(
            Literal::Quoted(left_text),
            BuiltinType::Bpchar(CharLength::new(4)),
        ) {
            Ok(CastValue::Bpchar(value)) => value,
            other => panic!("{column}: {other:?}"),
        };
        for right_text in BPCHARS {
            let expected = pg_equal(&mut conn, &column, &quoted(right_text));
            let got = padded == PgBpchar::new(*right_text);
            if got != expected {
                mismatches.push(format!(
                    "{column} = {right_text:?}: crate {got}, PostgreSQL {expected}"
                ));
            }
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

/// Every `bpchar` value compared with a `text` value through the `bpchar::text` cast equates as
/// `texteq` does after that cast.
#[test]
fn pg18_equates_every_bpchar_with_every_text() {
    let mut conn = connect();
    let mut mismatches = Vec::new();
    for left_text in BPCHARS {
        let left = PgBpchar::new(*left_text);
        for right_text in BPCHARS {
            let left_sql = format!("{}::bpchar", quoted(left_text));
            let right_sql = format!("{}::text", quoted(right_text));
            let expected = pg_equal(&mut conn, &left_sql, &right_sql);
            let got = left.as_text() == *right_text;
            if got != expected {
                mismatches.push(format!(
                    "{left_sql} = {right_sql}: crate {got}, PostgreSQL {expected}"
                ));
            }
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

/// Values of every type [`PgValue`] holds, each as the literal and the type PostgreSQL reads it
/// as, at the edges of each comparison.
const COMPARED: &[(&str, &str)] = &[
    ("f", "boolean"),
    ("t", "boolean"),
    ("-32768", "smallint"),
    ("0", "smallint"),
    ("4", "smallint"),
    ("-2147483648", "integer"),
    ("4", "integer"),
    ("2147483647", "integer"),
    ("-9223372036854775808", "bigint"),
    ("4", "bigint"),
    ("9223372036854775807", "bigint"),
    ("4.00", "numeric"),
    ("-4", "numeric"),
    ("3.999", "numeric"),
    ("4.0001", "numeric"),
    ("-0.0", "numeric"),
    ("2147483647.0", "numeric"),
    ("9223372036854775808", "numeric"),
    ("-9223372036854775808.000", "numeric"),
    ("-9223372036854775809", "numeric"),
    ("1e100", "numeric"),
    ("NaN", "numeric"),
    ("Infinity", "numeric"),
    ("-Infinity", "numeric"),
    ("", "text"),
    ("B", "text"),
    ("a", "text"),
    ("ab", "text"),
    ("a b", "text"),
    ("é", "text"),
    ("4", "text"),
    ("t", "text"),
    ("2026-01-01", "text"),
    ("2026-01-01", "date"),
    ("2025-12-31", "date"),
    ("294276-12-31", "date"),
    ("294277-01-01", "date"),
    ("5874897-12-31", "date"),
    ("4714-11-24 BC", "date"),
    ("infinity", "date"),
    ("-infinity", "date"),
    ("2026-01-01 00:00", "timestamp"),
    ("2025-12-31 23:59:59.999999", "timestamp"),
    ("2026-01-01 00:00:00.000001", "timestamp"),
    ("294276-12-31 23:59:59.999999", "timestamp"),
    ("4714-11-24 00:00 BC", "timestamp"),
    ("infinity", "timestamp"),
    ("-infinity", "timestamp"),
    ("[]", "jsonb"),
    ("null", "jsonb"),
    ("\"4\"", "jsonb"),
    ("1", "jsonb"),
    ("1.00", "jsonb"),
    ("-1e3", "jsonb"),
    ("true", "jsonb"),
    ("[null]", "jsonb"),
    ("[1, 2]", "jsonb"),
    ("[[]]", "jsonb"),
    ("{}", "jsonb"),
    (r#"{"a": 1}"#, "jsonb"),
    (r#"{"a": 1.0}"#, "jsonb"),
    (r#"{"a": 1, "bb": 2}"#, "jsonb"),
    ("00000000-0000-0000-0000-000000000000", "uuid"),
    ("00000000-0000-0000-0000-0000000000ff", "uuid"),
    ("01000000-0000-0000-0000-000000000000", "uuid"),
    ("A0EEBC99-9C0B-4EF8-BB6D-6BB9BD380A11", "uuid"),
    ("a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11", "uuid"),
    ("ffffffff-ffff-ffff-ffff-ffffffffffff", "uuid"),
];

/// Every pair of values orders as PostgreSQL's `<` and `=` order it where PostgreSQL has an
/// operator between their types, text under the `C` collation, and is unequal where it has none.
/// Equal pairs hash equal.
#[test]
fn pg18_compares_every_value_pair() {
    let all_targets = targets();
    let values: Vec<(String, PgValue)> = COMPARED
        .iter()
        .map(|&(text, type_name)| {
            let target = all_targets
                .iter()
                .find(|(name, _)| *name == type_name)
                .map_or_else(|| panic!("{type_name}"), |&(_, target)| target);
            let value = cast_literal(Literal::Quoted(text), target)
                .unwrap_or_else(|error| panic!("{text:?}::{type_name}: {error}"));
            let value = PgValue::from(value);
            let collation = if type_name == "text" {
                " COLLATE \"C\""
            } else {
                ""
            };
            (format!("{}::{type_name}{collation}", quoted(text)), value)
        })
        .collect();
    let mut conn = connect();
    let hasher = RandomState::new();
    let mut mismatches = Vec::new();
    for (left_sql, left) in &values {
        for (right_sql, right) in &values {
            let got = left.cmp(right);
            match pg_order(&mut conn, left_sql, right_sql) {
                Some(expected) if got != expected => mismatches.push(format!(
                    "{left_sql} vs {right_sql}: crate {got:?}, PostgreSQL {expected:?}"
                )),
                None if got == Ordering::Equal => mismatches.push(format!(
                    "{left_sql} vs {right_sql}: crate equal, PostgreSQL has no operator"
                )),
                _ => {}
            }
            if got == Ordering::Equal && hasher.hash_one(left) != hasher.hash_one(right) {
                mismatches.push(format!(
                    "{left_sql} and {right_sql} are equal but hash apart"
                ));
            }
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

/// An expression raising each [`CastError`] with the message and the SQLSTATE PostgreSQL 18
/// reports with it.
#[test]
fn pg18_reports_every_cast_error_with_its_sqlstate() {
    let interval = BuiltinType::Interval(IntervalTypmod::UNMODIFIED);
    let refusals = [
        (
            "'x'::boolean",
            CastError::InvalidInputSyntax(BuiltinType::Boolean),
        ),
        (
            "'x'::smallint",
            CastError::InvalidInputSyntax(BuiltinType::Smallint),
        ),
        (
            "'x'::integer",
            CastError::InvalidInputSyntax(BuiltinType::Integer),
        ),
        (
            "'x'::bigint",
            CastError::InvalidInputSyntax(BuiltinType::Bigint),
        ),
        (
            "'x'::numeric",
            CastError::InvalidInputSyntax(BuiltinType::Numeric(None)),
        ),
        (
            "'x'::float8",
            CastError::InvalidInputSyntax(BuiltinType::DoublePrecision),
        ),
        (
            "'x'::uuid",
            CastError::InvalidInputSyntax(BuiltinType::Uuid),
        ),
        (
            "'x'::date",
            CastError::InvalidInputSyntax(BuiltinType::Date),
        ),
        (
            "'x'::time",
            CastError::InvalidInputSyntax(BuiltinType::Time(None)),
        ),
        (
            "'x'::timetz",
            CastError::InvalidInputSyntax(BuiltinType::TimeTz(None)),
        ),
        (
            "'x'::timestamp",
            CastError::InvalidInputSyntax(BuiltinType::Timestamp(None)),
        ),
        (
            "'x'::timestamptz",
            CastError::InvalidInputSyntax(BuiltinType::TimestampTz(None)),
        ),
        ("'x'::interval", CastError::InvalidInputSyntax(interval)),
        (
            "'99999999999'::integer",
            CastError::ValueOutOfRange(BuiltinType::Integer),
        ),
        (
            "'1e400'::float8",
            CastError::ValueOutOfRange(BuiltinType::DoublePrecision),
        ),
        (
            "'x'::real",
            CastError::InvalidInputSyntax(BuiltinType::Real),
        ),
        (
            "'1e39'::real",
            CastError::ValueOutOfRange(BuiltinType::Real),
        ),
        ("'1e300'::float8::real", CastError::FloatOverflow),
        ("'1e-300'::float8::real", CastError::FloatUnderflow),
        (
            "99999999999::integer",
            CastError::OutOfRange(BuiltinType::Integer),
        ),
        (
            "'NaN'::numeric::integer",
            CastError::CannotConvertNaN(BuiltinType::Integer),
        ),
        (
            "'Infinity'::numeric::bigint",
            CastError::CannotConvertInfinity(BuiltinType::Bigint),
        ),
        ("'123.45'::numeric(3, 1)", CastError::NumericFieldOverflow),
        ("'1e1000000'::numeric", CastError::NumericFormatOverflow),
        ("'2026-02-30'::date", CastError::DateTimeFieldOutOfRange),
        ("'4714-11-23 BC'::date", CastError::DateOutOfRange),
        ("'4714-11-23 BC'::timestamp", CastError::TimestampOutOfRange),
        (
            "'294277-01-01'::date::timestamp",
            CastError::DateOutOfRangeForTimestamp,
        ),
        (
            "'12:00+16'::timetz",
            CastError::TimeZoneDisplacementOutOfRange,
        ),
        (
            "'2147483648 days'::interval",
            CastError::IntervalFieldValueOutOfRange,
        ),
        ("'178956971 years'::interval", CastError::IntervalOutOfRange),
        (
            "'infinity'::interval::time",
            CastError::CannotConvertInfiniteIntervalToTime,
        ),
        (
            "1::integer::date",
            CastError::CannotCast {
                from: BuiltinType::Integer,
                to: BuiltinType::Date,
            },
        ),
        (
            "'\"x\"'::jsonb::integer",
            CastError::CannotCastJsonb {
                from: JsonbKind::String,
                to: BuiltinType::Integer,
            },
        ),
        ("'nul'::jsonb", CastError::Jsonb(JsonbError::InvalidToken)),
        (
            r#"'"\u0000"'::jsonb"#,
            CastError::Jsonb(JsonbError::CodePointZero),
        ),
        (
            "'1e1000000'::jsonb",
            CastError::Jsonb(JsonbError::Numeric(NumericError::FormatOverflow)),
        ),
        (
            "'x'::numeric",
            CastError::Jsonb(JsonbError::Numeric(NumericError::InvalidInputSyntax)),
        ),
        (
            "1::numeric / 0",
            CastError::Jsonb(JsonbError::Numeric(NumericError::DivisionByZero)),
        ),
        ("'{1'::integer[]", CastError::MalformedArrayLiteral),
        (
            "'{{{{{{{1}}}}}}}'::integer[]",
            CastError::ArrayDimensionsExceeded,
        ),
        ("'[2:1]={1}'::integer[]", CastError::UpperBoundLessThanLower),
        (
            "'[1:2147483647]={1}'::integer[]",
            CastError::ArrayUpperBoundTooLarge(i32::MAX),
        ),
        (
            "'[-2147483648:2147483646]={1}'::integer[]",
            CastError::ArraySizeExceeded,
        ),
        (
            "'[1:2147483648]={1}'::integer[]",
            CastError::ArrayBoundOutOfRange,
        ),
    ];
    let mut conn = connect();
    let mut mismatches = Vec::new();
    for (expression, error) in refusals {
        let expected = Err((error.to_string(), error.sqlstate()));
        // `pg_text` refuses with the SQLSTATE PostgreSQL reports.
        let refusal = pg_text(&mut conn, expression)
            .map_err(|refusal| (refusal.to_string(), refusal.sqlstate()));
        if refusal != expected {
            mismatches.push(format!(
                "{expression}: crate {expected:?}, PostgreSQL {refusal:?}"
            ));
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

/// Every value prints as PostgreSQL's output function prints it, converts back to the
/// [`CastValue`] it came from at its type's width, and is the value each of its accessors gives.
#[test]
fn pg18_prints_and_converts_every_value() {
    let all_targets = targets();
    let target = |type_name: &str| {
        all_targets
            .iter()
            .find(|(name, _)| *name == type_name)
            .map_or_else(|| panic!("{type_name}"), |&(_, target)| target)
    };
    let mut conn = connect();
    let mut mismatches = Vec::new();
    for &(text, type_name) in COMPARED {
        let target = target(type_name);
        let cast = cast_literal(Literal::Quoted(text), target)
            .unwrap_or_else(|error| panic!("{text:?}::{type_name}: {error}"));
        let value = PgValue::from(cast.clone());
        let sql = format!("{}::{type_name}", quoted(text));
        let expected = pg_text(&mut conn, &sql);
        if Ok(value.to_string()) != expected {
            mismatches.push(format!("{sql}: crate {value}, PostgreSQL {expected:?}"));
        }
        let accessed = [
            value.as_numeric().map(PgValue::Numeric),
            value.as_text().map(|text| PgValue::Text(text.into())),
            value.as_date().map(PgValue::Date),
            value.as_timestamp().map(PgValue::Timestamp),
        ];
        if accessed.iter().flatten().any(|accessed| *accessed != value) {
            mismatches.push(format!("{sql}: an accessor gives another value"));
        }
        let width = IntegerType::try_from(target).unwrap_or(IntegerType::Bigint);
        if value.into_cast_value(width) != Ok(cast) {
            mismatches.push(format!("{sql}: the cast value does not come back"));
        }
    }
    for (text, type_name) in [
        ("ab", "char(4)"),
        ("2026-01-01 00:00+00", "timestamptz"),
        ("12:00", "time"),
        ("12:00+01", "timetz"),
        ("90 minutes", "interval"),
        ("0.1", "real"),
        ("0.1", "float8"),
    ] {
        let cast = cast_literal(Literal::Quoted(text), target(type_name))
            .unwrap_or_else(|error| panic!("{text:?}::{type_name}: {error}"));
        let value = PgValue::from(cast.clone());
        if value.into_cast_value(IntegerType::Integer) != Ok(cast) {
            mismatches.push(format!("{text:?}::{type_name} does not round trip"));
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}
