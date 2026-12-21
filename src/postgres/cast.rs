//! PostgreSQL 18's explicit casts, of a literal, `'…'::type` or `1.5::type`, and of a typed
//! value, each the input function or the cast function `pg_cast` names followed by the length
//! coercion of the target's modifier, and the typing of a numeric constant.

use alloc::string::{String, ToString};
use core::fmt;
use sqlstate::{SqlState, pg};

use super::{
    BuiltinType,
    bpchar::PgBpchar,
    datetime::{
        DateTimeError, InputContext, PgDate, PgTime, PgTimeTz, PgTimestamp, PgTimestampTz,
        USECS_PER_DAY,
    },
    float4::{Float4Error, PgFloat4},
    float8::{Float8Error, PgFloat8},
    integer::IntegerType,
    interval::{IntervalError, PgInterval, parse_interval, parse_interval_typmod},
    jsonb::{JsonbError, JsonbKind, PgJsonb},
    numeric::{NumericError, NumericTypmod, PgNumeric},
    uuid::{PgUuid, UuidError},
};

/// A literal as written before `::`, its quotes and escapes already decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Literal<'a> {
    /// A string constant, `'…'`, `E'…'` or `$$…$$`, whose type PostgreSQL leaves unknown until
    /// the cast reads it with the target's input function.
    Quoted(&'a str),
    /// A numeric constant as PostgreSQL 18's lexer reads it, `42`, `0x2A`, `1_000`, `2.5`, `.5`
    /// or `1e2`, with a leading `-` for a negation the parser folds into the constant, as in
    /// `(-2.5)::int`.
    Number(&'a str),
}

/// The length of a `varchar(n)` or `char(n)` type, in characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CharLength(usize);

/// `MaxAttrSize`, the longest length a character type takes.
const MAX_CHAR_LENGTH: usize = 10_485_760;

impl CharLength {
    /// The character count encoded by this modifier.
    #[must_use]
    pub const fn get(self) -> usize {
        self.0
    }
    /// The length PostgreSQL accepts in `varchar(n)` and `char(n)`, from 1 to 10485760.
    ///
    /// ```
    /// use sql_values::postgres::CharLength;
    ///
    /// assert!(CharLength::new(1).is_some());
    /// assert!(CharLength::new(0).is_none());
    /// assert!(CharLength::new(10_485_761).is_none());
    /// ```
    #[must_use]
    pub fn new(length: usize) -> Option<Self> {
        (1..=MAX_CHAR_LENGTH)
            .contains(&length)
            .then_some(Self(length))
    }
}

/// The value a cast produces or takes, printed by [`Display`](fmt::Display) as the type's output
/// function prints it under the default `DateStyle` of `ISO`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CastValue {
    /// A `boolean`, printed `t` or `f`.
    Boolean(bool),
    /// A `smallint`.
    Smallint(i16),
    /// An `integer`.
    Integer(i32),
    /// A `bigint`.
    Bigint(i64),
    /// A `numeric`.
    Numeric(PgNumeric),
    /// A `text`, `varchar` or `name`.
    Text(String),
    /// A `char(n)`, blank-padded to its length as PostgreSQL holds it, equal to another as
    /// PostgreSQL finds it, ignoring trailing blanks.
    Bpchar(PgBpchar<'static>),
    /// A `date`.
    Date(PgDate),
    /// A `timestamp`.
    Timestamp(PgTimestamp),
    /// A `timestamptz`, printed as under `TimeZone` `UTC`.
    TimestampTz(PgTimestampTz),
    /// A `time`.
    Time(PgTime),
    /// A `timetz`, printed with the offset it holds.
    TimeTz(PgTimeTz),
    /// A `jsonb`.
    Jsonb(PgJsonb),
    /// A `uuid`.
    Uuid(PgUuid),
    /// An `interval`, printed under the default `IntervalStyle` of `postgres`, equal to another
    /// as PostgreSQL finds it, with a month as 30 days and a day as 24 hours.
    Interval(PgInterval),
    /// A `real`, printed under the default `extra_float_digits` of 1.
    Float4(PgFloat4),
    /// A `double precision`, printed under the default `extra_float_digits` of 1.
    Float8(PgFloat8),
}

/// Why PostgreSQL refuses a cast, one variant per message it raises, or why this crate declines
/// to answer for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum CastError {
    /// Text the target's input function cannot read.
    #[error("invalid input syntax for type {}", .0.input_name())]
    InvalidInputSyntax(BuiltinType),
    /// Text the input function of an integer type, of `real` or of `double precision` reads as a
    /// number beyond the type.
    #[error("value is out of range for type {}", .0.diagnostic_name())]
    ValueOutOfRange(BuiltinType),
    /// A value the cast to an integer type finds beyond the type.
    #[error("{} out of range", .0.diagnostic_name())]
    OutOfRange(BuiltinType),
    /// A `NaN` cast to an integer type.
    #[error("cannot convert NaN to {}", .0.diagnostic_name())]
    CannotConvertNaN(BuiltinType),
    /// An infinite `numeric` cast to an integer type.
    #[error("cannot convert infinity to {}", .0.diagnostic_name())]
    CannotConvertInfinity(BuiltinType),
    /// A value beyond the precision of `numeric(p, s)` after rounding to its scale, or an
    /// infinity cast to it.
    #[error("numeric field overflow")]
    NumericFieldOverflow,
    /// A `numeric` beyond the weight or display scale PostgreSQL stores.
    #[error("value overflows numeric format")]
    NumericFormatOverflow,
    /// A year, month or day no calendar has.
    #[error("date/time field value out of range")]
    DateTimeFieldOutOfRange,
    /// A date before 4714-11-24 BC.
    #[error("date out of range")]
    DateOutOfRange,
    /// A timestamp before 4714-11-24 BC.
    #[error("timestamp out of range")]
    TimestampOutOfRange,
    /// A date from 294277-01-01 cast to `timestamp`.
    #[error("date out of range for timestamp")]
    DateOutOfRangeForTimestamp,
    /// An offset of 16 hours or more, or with minutes or seconds of 60 or more.
    #[error("time zone displacement out of range")]
    TimeZoneDisplacementOutOfRange,
    /// A number of an interval's text beyond the integer its field accumulates in.
    #[error("interval field value out of range")]
    IntervalFieldValueOutOfRange,
    /// An interval beyond the type, read or rounded to a precision.
    #[error("interval out of range")]
    IntervalOutOfRange,
    /// An infinite `interval` cast to `time`.
    #[error("cannot convert infinite interval to time")]
    CannotConvertInfiniteIntervalToTime,
    /// A finite `double precision` cast to `real` beyond the finite floats.
    #[error("value out of range: overflow")]
    FloatOverflow,
    /// A nonzero `double precision` cast to `real` that rounds to zero.
    #[error("value out of range: underflow")]
    FloatUnderflow,
    /// A value of a type with no cast to the target.
    #[error("cannot cast type {} to {}", .from.diagnostic_name(), .to.diagnostic_name())]
    CannotCast {
        /// The value's type.
        from: BuiltinType,
        /// The target's type.
        to: BuiltinType,
    },
    /// A `jsonb` of a kind the cast to a scalar type cannot take, a `null` aside, which casts
    /// to `NULL`.
    #[error("cannot cast jsonb {from} to type {}", .to.diagnostic_name())]
    CannotCastJsonb {
        /// The kind of the `jsonb`.
        from: JsonbKind,
        /// The target's type.
        to: BuiltinType,
    },
    /// Text `jsonb_in` cannot read, any number in it aside, whose refusal is `numeric_in`'s.
    #[error(transparent)]
    Jsonb(JsonbError),
    /// An array literal `array_in` cannot read.
    #[error("malformed array literal")]
    MalformedArrayLiteral,
    /// An array of more than 6 dimensions.
    #[error("number of array dimensions exceeds the maximum allowed (6)")]
    ArrayDimensionsExceeded,
    /// A specified dimension whose upper bound is less than its lower bound.
    #[error("upper bound cannot be less than lower bound")]
    UpperBoundLessThanLower,
    /// A specified dimension whose upper bound is `2147483647`.
    #[error("array upper bound is too large: {0}")]
    ArrayUpperBoundTooLarge(i32),
    /// An array whose size overflows `int32` arithmetic.
    #[error("array size exceeds the maximum allowed (134217727)")]
    ArraySizeExceeded,
    /// A dimension bound `i32` cannot hold.
    #[error("array bound is out of integer range")]
    ArrayBoundOutOfRange,
    /// A literal or cast this crate does not model. A date, timestamp or time is read only in
    /// the spellings [`PgDate::parse`], [`PgTimestamp::parse`] and [`PgTime::parse`] read, and a
    /// `timestamptz` or `timetz` only with its offset, since without one the session's
    /// `TimeZone` decides it. For the same reason no cast from `timestamptz` to `date`,
    /// `timestamp`, `time`, `timetz` or a character type, from `time` to `timetz`, or from
    /// `date` or `timestamp` to `timestamptz` is modelled.
    #[error("cast not modelled")]
    Unsupported,
}

impl CastError {
    /// The SQLSTATE PostgreSQL 18 reports with this error, or `None` for
    /// [`CastError::Unsupported`].
    ///
    /// ```
    /// use sql_values::postgres::{BuiltinType, CastError, Literal, cast_literal};
    /// use sqlstate::pg;
    ///
    /// let sqlstate = |text, target| cast_literal(Literal::Quoted(text), target).unwrap_err().sqlstate();
    /// assert_eq!(sqlstate("abc", BuiltinType::Uuid), Some(pg::INVALID_TEXT_REPRESENTATION));
    /// assert_eq!(sqlstate("abc", BuiltinType::Date), Some(pg::INVALID_DATETIME_FORMAT));
    /// assert_eq!(sqlstate("99999999999", BuiltinType::Integer), Some(pg::NUMERIC_VALUE_OUT_OF_RANGE));
    /// assert_eq!(CastError::Unsupported.sqlstate(), None);
    /// ```
    #[must_use]
    pub const fn sqlstate(&self) -> Option<SqlState> {
        Some(match self {
            Self::InvalidInputSyntax(pg_type) => pg_type.invalid_input_sqlstate(),
            Self::MalformedArrayLiteral => pg::INVALID_TEXT_REPRESENTATION,
            Self::ValueOutOfRange(_)
            | Self::OutOfRange(_)
            | Self::NumericFieldOverflow
            | Self::NumericFormatOverflow
            | Self::FloatOverflow
            | Self::FloatUnderflow => pg::NUMERIC_VALUE_OUT_OF_RANGE,
            Self::CannotConvertNaN(_) | Self::CannotConvertInfinity(_) => pg::FEATURE_NOT_SUPPORTED,
            Self::DateTimeFieldOutOfRange
            | Self::DateOutOfRange
            | Self::TimestampOutOfRange
            | Self::DateOutOfRangeForTimestamp
            | Self::IntervalOutOfRange
            | Self::CannotConvertInfiniteIntervalToTime => pg::DATETIME_FIELD_OVERFLOW,
            Self::TimeZoneDisplacementOutOfRange => pg::INVALID_TIME_ZONE_DISPLACEMENT_VALUE,
            Self::IntervalFieldValueOutOfRange => pg::INTERVAL_FIELD_OVERFLOW,
            Self::CannotCast { .. } => pg::CANNOT_COERCE,
            Self::CannotCastJsonb { .. } => pg::INVALID_PARAMETER_VALUE,
            Self::Jsonb(error) => error.sqlstate(),
            Self::UpperBoundLessThanLower => pg::ARRAY_SUBSCRIPT_ERROR,
            Self::ArrayDimensionsExceeded
            | Self::ArrayUpperBoundTooLarge(_)
            | Self::ArraySizeExceeded
            | Self::ArrayBoundOutOfRange => pg::PROGRAM_LIMIT_EXCEEDED,
            Self::Unsupported => return None,
        })
    }
}

/// The value PostgreSQL 18's explicit cast `literal::target` produces, or the error it raises,
/// with a database encoding of UTF-8.
///
/// A string constant is read by the target's input function, an interval type's with the fields
/// and precision of the target, which `coerce_type` gives `interval_in` alone. So
/// `'1.75'::interval minute` reads `1.75` as minutes, where a `text` value reads as seconds.
///
/// # Errors
///
/// The [`CastError`] PostgreSQL raises, or [`CastError::Unsupported`] for a literal or cast this
/// crate does not model.
///
/// ```
/// use sql_values::postgres::{
///     CastError, BuiltinType, CharLength, IntervalFields, IntervalTypmod, Literal, NumericTypmod,
///     cast_literal,
/// };
///
/// let cast = |literal, target| cast_literal(literal, target).map(|value| value.to_string());
/// let length = |n| CharLength::new(n);
///
/// assert_eq!(cast(Literal::Number("2.5"), BuiltinType::Integer).unwrap(), "3");
/// assert_eq!(cast(Literal::Number("-2.5"), BuiltinType::Integer).unwrap(), "-3");
/// assert_eq!(cast(Literal::Number("1e2"), BuiltinType::Integer).unwrap(), "100");
/// assert_eq!(cast(Literal::Number("2.5"), BuiltinType::Smallint).unwrap(), "3");
/// assert_eq!(
///     cast(Literal::Number("32768"), BuiltinType::Smallint),
///     Err(CastError::OutOfRange(BuiltinType::Smallint)),
/// );
/// assert_eq!(
///     cast(Literal::Quoted("2.5"), BuiltinType::Integer),
///     Err(CastError::InvalidInputSyntax(BuiltinType::Integer)),
/// );
///
/// assert_eq!(cast(Literal::Quoted("abc"), BuiltinType::Bpchar(length(2))).unwrap(), "ab");
/// assert_eq!(cast(Literal::Quoted("ab"), BuiltinType::Bpchar(length(4))).unwrap(), "ab  ");
/// assert_eq!(cast(Literal::Quoted("ab"), BuiltinType::Varchar(length(1))).unwrap(), "a");
/// assert_eq!(cast(Literal::Quoted("abc  "), BuiltinType::Varchar(length(3))).unwrap(), "abc");
///
/// let numeric_4_1 = BuiltinType::Numeric(NumericTypmod::new(4, 1));
/// assert_eq!(cast(Literal::Quoted("12.345"), numeric_4_1).unwrap(), "12.3");
/// assert_eq!(cast(Literal::Number("12.345"), numeric_4_1).unwrap(), "12.3");
///
/// assert_eq!(cast(Literal::Quoted("yes"), BuiltinType::Boolean).unwrap(), "t");
///
/// assert_eq!(cast(Literal::Quoted("2026-01-01 23:00"), BuiltinType::Date).unwrap(), "2026-01-01");
/// assert_eq!(
///     cast(Literal::Quoted("2026-01-01T23:00:00+05"), BuiltinType::Date).unwrap(),
///     "2026-01-01",
/// );
/// assert_eq!(
///     cast(Literal::Quoted("2026-01-01 23:00:00.6"), BuiltinType::Timestamp(Some(sql_values::postgres::TimePrecision::new(0)))).unwrap(),
///     "2026-01-01 23:00:01",
/// );
/// assert_eq!(cast(Literal::Quoted("today"), BuiltinType::Date), Err(CastError::Unsupported));
///
/// let instant = BuiltinType::TimestampTz(None);
/// assert_eq!(
///     cast(Literal::Quoted("2030-01-01 00:00:00+02"), instant).unwrap(),
///     "2029-12-31 22:00:00+00",
/// );
/// assert_eq!(
///     cast(Literal::Quoted("2030-01-01 00:00:00"), instant),
///     Err(CastError::Unsupported),
/// );
///
/// assert_eq!(
///     cast(Literal::Quoted(r#"{"b": 1, "a": 2.50}"#), BuiltinType::Jsonb).unwrap(),
///     r#"{"a": 2.50, "b": 1}"#,
/// );
/// assert_eq!(cast(Literal::Number("1"), BuiltinType::Jsonb), Err(CastError::CannotCast {
///     from: BuiltinType::Integer,
///     to: BuiltinType::Jsonb,
/// }));
///
/// assert_eq!(
///     cast(Literal::Quoted("{A0EEBC999C0B4EF8BB6D6BB9BD380A11}"), BuiltinType::Uuid).unwrap(),
///     "a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11",
/// );
///
/// let minute = IntervalTypmod::new(Some(IntervalFields::Minute), None).unwrap();
/// assert_eq!(cast(Literal::Quoted("1.75"), BuiltinType::Interval(minute)).unwrap(), "00:01:00");
/// assert_eq!(
///     cast(Literal::Quoted("178956971 years"), BuiltinType::Interval(minute)),
///     Err(CastError::IntervalOutOfRange),
/// );
/// ```
pub fn cast_literal(literal: Literal<'_>, target: BuiltinType) -> Result<CastValue, CastError> {
    match literal {
        Literal::Quoted(text) => cast_quoted(text, target),
        Literal::Number(_) if !target.supports_cast() => Err(CastError::Unsupported),
        Literal::Number(text) => cast_non_null(number_constant(text)?, target),
    }
}

/// The value PostgreSQL 18 makes of a numeric constant, written as [`Literal::Number`] takes it,
/// as its lexer and `make_const` type it. An integer is an `integer` when it fits, else a
/// `bigint` when it fits, else a `numeric`, and a constant with a point or an exponent is a
/// `numeric`.
///
/// # Errors
///
/// [`CastError::Unsupported`] for text that is not one numeric constant, and the error
/// `numeric_in` raises for a `numeric` PostgreSQL cannot store.
///
/// ```
/// use sql_values::postgres::{CastValue, number_constant};
///
/// assert_eq!(number_constant("2147483647"), Ok(CastValue::Integer(i32::MAX)));
/// assert_eq!(number_constant("2147483648"), Ok(CastValue::Bigint(2_147_483_648)));
/// assert_eq!(number_constant("-0x8000_0000"), Ok(CastValue::Integer(i32::MIN)));
/// let big = number_constant("9223372036854775808").unwrap();
/// assert!(matches!(big, CastValue::Numeric(_)));
/// assert_eq!(number_constant("1.50").unwrap().to_string(), "1.50");
/// ```
pub fn number_constant(text: &str) -> Result<CastValue, CastError> {
    let unsigned = text.strip_prefix('-').unwrap_or(text);
    match number_literal_type(unsigned, unsigned.len() != text.len()) {
        Some(BuiltinType::Integer) => int_input(text, IntegerType::Integer),
        Some(BuiltinType::Bigint) => int_input(text, IntegerType::Bigint),
        Some(BuiltinType::Numeric(None)) => numeric_input(text).map(CastValue::Numeric),
        _ => Err(CastError::Unsupported),
    }
}

/// The PostgreSQL type of an unsigned numeric token, optionally negated, without constructing its value.
///
/// ```
/// use sql_values::postgres::{BuiltinType, number_literal_type};
///
/// assert_eq!(number_literal_type("2147483648", false), Some(BuiltinType::Bigint));
/// assert_eq!(number_literal_type("2147483648", true), Some(BuiltinType::Integer));
/// assert_eq!(number_literal_type("1.5", false), Some(BuiltinType::Numeric(None)));
/// assert_eq!(number_literal_type("invalid", false), None);
/// ```
#[must_use]
pub fn number_literal_type(digits: &str, negative: bool) -> Option<BuiltinType> {
    match scan_number(digits.as_bytes())? {
        NumberToken::Integer => Some(match int_in(digits, IntegerType::Bigint, negative) {
            Ok(value) if i32::try_from(value).is_ok() => BuiltinType::Integer,
            Ok(_) => BuiltinType::Bigint,
            Err(_) => BuiltinType::Numeric(None),
        }),
        NumberToken::Decimal => Some(BuiltinType::Numeric(None)),
    }
}

/// The value PostgreSQL 18's explicit cast `value::target` produces, `None` for `NULL`, or the
/// error it raises.
///
/// A value of a character type is read by the target's input function, as `pg_cast`'s I/O
/// coercion does, and a value cast to a character type is printed by its type's output function,
/// `boolean` as `true` or `false` unless the target is `name`. Between the other types the cast
/// is the function `pg_cast` names, `bpchar_name`, `int4_bool`, `bool_int4`, the integer
/// narrowings, `int*_numeric`, `numeric_int*`, `i*tof`, `i*tod`, `ftoi*`, `dtoi*`, `ftod`,
/// `dtof`, `float4_numeric`, `float8_numeric`, `numeric_float4`, `numeric_float8`,
/// `date_timestamp`, `timestamp_date`, `timestamp_time`, `timetz_time`, `time_interval`,
/// `interval_time`, `jsonb_bool`, `jsonb_numeric`, `jsonb_int*`, `jsonb_float4` and
/// `jsonb_float8`, the last three through `numeric_int*`, `numeric_float4` and `numeric_float8`.
/// A `jsonb` `null` cast to `boolean`, `numeric`, `real`, `double precision` or an integer type
/// and an infinite `timestamp` cast to `time` are `NULL`, the only casts giving `NULL`. The
/// length coercion of the target's modifier follows, which for an interval type is
/// `interval_scale`, and a pair `pg_cast` has no cast for raises [`CastError::CannotCast`].
///
/// # Errors
///
/// The [`CastError`] PostgreSQL raises, or [`CastError::Unsupported`] for a cast whose answer
/// the session's `TimeZone` decides, or a text the target's input function is not modelled for.
///
/// ```
/// use sql_values::postgres::{
///     CastError, BuiltinType, CastValue, IntervalFields, IntervalTypmod, JsonbKind, PgInterval,
///     PgJsonb, PgNumeric, PgTime, PgTimestamp, cast_value, parse_interval,
/// };
///
/// let cast = |value, target| {
///     cast_value(value, target).map(|value| value.map(|value| value.to_string()))
/// };
/// let some = |text: &str| Ok(Some(text.to_owned()));
///
/// assert_eq!(cast(CastValue::Integer(1), BuiltinType::Boolean), some("t"));
/// assert_eq!(
///     cast(CastValue::Bigint(1), BuiltinType::Boolean),
///     Err(CastError::CannotCast { from: BuiltinType::Bigint, to: BuiltinType::Boolean }),
/// );
/// assert_eq!(cast(CastValue::Boolean(true), BuiltinType::Text), some("true"));
/// let half = PgNumeric::parse("-2.5").unwrap();
/// assert_eq!(cast(CastValue::Numeric(half), BuiltinType::Smallint), some("-3"));
/// assert_eq!(
///     cast(CastValue::Numeric(PgNumeric::NAN), BuiltinType::Integer),
///     Err(CastError::CannotConvertNaN(BuiltinType::Integer)),
/// );
/// assert_eq!(
///     cast(CastValue::Integer(40_000), BuiltinType::Smallint),
///     Err(CastError::OutOfRange(BuiltinType::Smallint)),
/// );
/// assert_eq!(
///     cast(CastValue::Text("x".into()), BuiltinType::Boolean),
///     Err(CastError::InvalidInputSyntax(BuiltinType::Boolean)),
/// );
///
/// let jsonb = |text| CastValue::Jsonb(PgJsonb::parse(text).unwrap());
/// assert_eq!(cast(jsonb("1.5"), BuiltinType::Integer), some("2"));
/// assert_eq!(cast(jsonb("null"), BuiltinType::Integer), Ok(None));
/// assert_eq!(
///     cast(jsonb("[1]"), BuiltinType::Numeric(None)),
///     Err(CastError::CannotCastJsonb { from: JsonbKind::Array, to: BuiltinType::Numeric(None) }),
/// );
///
/// let late = PgTime::from_hms_micro(23, 59, 59, 990_000).unwrap();
/// assert_eq!(cast(CastValue::Time(late), BuiltinType::Time(Some(sql_values::postgres::TimePrecision::new(1)))), some("24:00:00"));
/// let endless = CastValue::Timestamp(PgTimestamp::INFINITY);
/// assert_eq!(cast(endless, BuiltinType::Time(None)), Ok(None));
///
/// let hour = BuiltinType::Interval(IntervalTypmod::new(Some(IntervalFields::Hour), None).unwrap());
/// let span = CastValue::Interval(parse_interval("90 minutes").unwrap());
/// assert_eq!(cast(span, hour), some("01:00:00"));
/// let minute = IntervalTypmod::new(Some(IntervalFields::Minute), None).unwrap();
/// let seconds = cast_value(CastValue::Text("1.75".into()), BuiltinType::Interval(minute));
/// assert_eq!(seconds.unwrap().unwrap().to_string(), "00:00:00");
/// let span = CastValue::Interval(parse_interval("-1 days -01:00:00").unwrap());
/// assert_eq!(cast(span, BuiltinType::Time(None)), some("23:00:00"));
/// assert_eq!(
///     cast(CastValue::Interval(PgInterval::INFINITY), BuiltinType::Time(None)),
///     Err(CastError::CannotConvertInfiniteIntervalToTime),
/// );
/// ```
pub fn cast_value(value: CastValue, target: BuiltinType) -> Result<Option<CastValue>, CastError> {
    match (value, target) {
        (CastValue::Jsonb(value), _) => cast_jsonb(value, target),
        // `timestamp_time`, which gives `NULL` for an infinity.
        (CastValue::Timestamp(at), BuiltinType::Time(precision)) => Ok(at.time().map(|time| {
            CastValue::Time(time.adjust_for_typmod(precision.map(super::TimePrecision::get)))
        })),
        (value, _) => cast_non_null(value, target).map(Some),
    }
}

/// The cast of a `jsonb`, by `jsonb_bool`, `jsonb_numeric`, `jsonb_int*`, `jsonb_float4`,
/// `jsonb_float8` or its output function.
fn cast_jsonb(value: PgJsonb, target: BuiltinType) -> Result<Option<CastValue>, CastError> {
    let to = target.pg_type();
    let cannot_cast = |from| CastError::CannotCastJsonb { from, to };
    match target {
        BuiltinType::Boolean => Ok(value
            .to_bool()
            .map_err(cannot_cast)?
            .map(CastValue::Boolean)),
        BuiltinType::Smallint
        | BuiltinType::Integer
        | BuiltinType::Bigint
        | BuiltinType::Numeric(_)
        | BuiltinType::Real
        | BuiltinType::DoublePrecision => value
            .into_numeric()
            .map_err(cannot_cast)?
            .map(|number| cast_non_null(CastValue::Numeric(number), target))
            .transpose(),
        BuiltinType::Text
        | BuiltinType::Varchar(_)
        | BuiltinType::Bpchar(_)
        | BuiltinType::Name => Ok(Some(character(&value.to_string(), target))),
        BuiltinType::Jsonb => Ok(Some(CastValue::Jsonb(value))),
        _ => cast_non_null(CastValue::Jsonb(value), target).map(Some),
    }
}

/// The cast of a value other than a `jsonb`, and other than a `timestamp` cast to `time`, which
/// never gives `NULL`.
fn cast_non_null(value: CastValue, target: BuiltinType) -> Result<CastValue, CastError> {
    if !target.supports_cast() {
        return Err(CastError::Unsupported);
    }
    let cannot_cast = CastError::CannotCast {
        from: value.pg_type(),
        to: target.pg_type(),
    };
    match (value, target) {
        (CastValue::Text(text), _) => cast_text(&text, target),
        // `rtrim1`, dropping the blanks `char(n)` pads with.
        (CastValue::Bpchar(value), BuiltinType::Text | BuiltinType::Varchar(_)) => {
            Ok(character(value.as_text(), target))
        }
        // `bpchar_name`, dropping the blanks after the clip.
        (CastValue::Bpchar(value), BuiltinType::Name) => Ok(CastValue::Text(
            name_clip(value.as_str()).trim_end_matches(' ').into(),
        )),
        (CastValue::Bpchar(value), _) => cast_text(value.as_str(), target),
        (
            CastValue::TimestampTz(_),
            BuiltinType::Date
            | BuiltinType::Timestamp(_)
            | BuiltinType::Time(_)
            | BuiltinType::TimeTz(_)
            | BuiltinType::Text
            | BuiltinType::Varchar(_)
            | BuiltinType::Bpchar(_)
            | BuiltinType::Name,
        )
        | (CastValue::Date(_) | CastValue::Timestamp(_), BuiltinType::TimestampTz(_))
        | (CastValue::Time(_), BuiltinType::TimeTz(_)) => Err(CastError::Unsupported),
        // `booltext`.
        (
            CastValue::Boolean(value),
            BuiltinType::Text | BuiltinType::Varchar(_) | BuiltinType::Bpchar(_),
        ) => Ok(character(if value { "true" } else { "false" }, target)),
        // `pg_cast` has no cast from `boolean` to `name`, so its I/O coercion prints `t` or `f`.
        (
            value,
            BuiltinType::Text
            | BuiltinType::Varchar(_)
            | BuiltinType::Bpchar(_)
            | BuiltinType::Name,
        ) => Ok(character(&value.to_string(), target)),
        (CastValue::Boolean(value), BuiltinType::Boolean) => Ok(CastValue::Boolean(value)),
        (CastValue::Boolean(value), BuiltinType::Integer) => Ok(CastValue::Integer(value.into())),
        (CastValue::Integer(value), BuiltinType::Boolean) => Ok(CastValue::Boolean(value != 0)),
        (CastValue::Smallint(value), _) if target.takes_integer() => integer(value.into(), target),
        (CastValue::Integer(value), _) if target.takes_integer() => integer(value.into(), target),
        (CastValue::Bigint(value), _) if target.takes_integer() => integer(value, target),
        (CastValue::Numeric(value), BuiltinType::Numeric(typmod)) => numeric_typmod(value, typmod),
        (CastValue::Numeric(value), BuiltinType::Real) => {
            float4_value(PgFloat4::from_numeric(&value))
        }
        (CastValue::Numeric(value), BuiltinType::DoublePrecision) => {
            float8_value(PgFloat8::from_numeric(&value))
        }
        (CastValue::Numeric(value), _) if target.takes_integer() => {
            let to = target.pg_type();
            if value.is_nan() {
                Err(CastError::CannotConvertNaN(to))
            } else if value.is_infinite() {
                Err(CastError::CannotConvertInfinity(to))
            } else {
                let value = value.to_i64_rounded().ok_or(CastError::OutOfRange(to))?;
                integer(value, target)
            }
        }
        (CastValue::Float4(value), BuiltinType::Real) => Ok(CastValue::Float4(value)),
        (CastValue::Float4(value), BuiltinType::DoublePrecision) => {
            Ok(CastValue::Float8(value.into()))
        }
        (CastValue::Float4(value), BuiltinType::Numeric(typmod)) => {
            numeric_typmod(value.to_numeric(), typmod)
        }
        (CastValue::Float4(value), _) => match IntegerType::try_from(target) {
            Ok(integer) => integer.value(value.to_integer(integer)?),
            Err(_) => Err(cannot_cast),
        },
        (CastValue::Float8(value), BuiltinType::Real) => float4_value(PgFloat4::from_float8(value)),
        (CastValue::Float8(value), BuiltinType::DoublePrecision) => Ok(CastValue::Float8(value)),
        (CastValue::Float8(value), BuiltinType::Numeric(typmod)) => {
            numeric_typmod(value.to_numeric(), typmod)
        }
        (CastValue::Float8(value), _) => match IntegerType::try_from(target) {
            Ok(integer) => integer.value(value.to_integer(integer)?),
            Err(_) => Err(cannot_cast),
        },
        (CastValue::Date(date), BuiltinType::Date) => Ok(CastValue::Date(date)),
        (CastValue::Date(date), BuiltinType::Timestamp(precision)) => {
            // `date2timestamp` raises only this error.
            let at = date
                .to_timestamp()
                .map_err(|_| CastError::DateOutOfRangeForTimestamp)?;
            Ok(CastValue::Timestamp(at.adjust_for_typmod(
                precision.map(super::TimePrecision::get),
            )))
        }
        (CastValue::Timestamp(at), BuiltinType::Date) => Ok(CastValue::Date(at.date())),
        (CastValue::Timestamp(at), BuiltinType::Timestamp(precision)) => Ok(CastValue::Timestamp(
            at.adjust_for_typmod(precision.map(super::TimePrecision::get)),
        )),
        (CastValue::TimestampTz(at), BuiltinType::TimestampTz(precision)) => Ok(
            CastValue::TimestampTz(at.adjust_for_typmod(precision.map(super::TimePrecision::get))),
        ),
        (CastValue::Time(time), BuiltinType::Time(precision)) => Ok(CastValue::Time(
            time.adjust_for_typmod(precision.map(super::TimePrecision::get)),
        )),
        // `timetz_time`, dropping the offset.
        (CastValue::TimeTz(time), BuiltinType::Time(precision)) => Ok(CastValue::Time(
            time.time()
                .adjust_for_typmod(precision.map(super::TimePrecision::get)),
        )),
        (CastValue::TimeTz(time), BuiltinType::TimeTz(precision)) => Ok(CastValue::TimeTz(
            time.adjust_for_typmod(precision.map(super::TimePrecision::get)),
        )),
        (CastValue::Uuid(value), BuiltinType::Uuid) => Ok(CastValue::Uuid(value)),
        // `interval_time`, the clock of the microseconds, wrapped into one day.
        (CastValue::Interval(span), BuiltinType::Time(precision)) => {
            if !span.is_finite() {
                return Err(CastError::CannotConvertInfiniteIntervalToTime);
            }
            let time = PgTime::from_micros(span.microseconds.rem_euclid(USECS_PER_DAY))
                .expect("a remainder of a day is a time");
            Ok(CastValue::Time(time.adjust_for_typmod(
                precision.map(super::TimePrecision::get),
            )))
        }
        (CastValue::Interval(span), BuiltinType::Interval(typmod)) => {
            interval_value(span.adjust_for_typmod(typmod))
        }
        // `time_interval`.
        (CastValue::Time(time), BuiltinType::Interval(typmod)) => {
            let span = PgInterval {
                months: 0,
                days: 0,
                microseconds: time.micros(),
            };
            interval_value(span.adjust_for_typmod(typmod))
        }
        _ => Err(cannot_cast),
    }
}

impl BuiltinType {
    /// Whether the target is an integer type, `numeric`, `real` or `double precision`, which
    /// every integer type casts to.
    const fn takes_integer(self) -> bool {
        matches!(
            self,
            Self::Smallint
                | Self::Integer
                | Self::Bigint
                | Self::Numeric(_)
                | Self::Real
                | Self::DoublePrecision
        )
    }
}

impl CastValue {
    /// The value's type, `text` for a `varchar` or a `name`.
    const fn pg_type(&self) -> BuiltinType {
        match self {
            Self::Boolean(_) => BuiltinType::Boolean,
            Self::Smallint(_) => BuiltinType::Smallint,
            Self::Integer(_) => BuiltinType::Integer,
            Self::Bigint(_) => BuiltinType::Bigint,
            Self::Numeric(_) => BuiltinType::Numeric(None),
            Self::Text(_) => BuiltinType::Text,
            Self::Bpchar(_) => BuiltinType::Bpchar(None),
            Self::Date(_) => BuiltinType::Date,
            Self::Timestamp(_) => BuiltinType::Timestamp(None),
            Self::TimestampTz(_) => BuiltinType::TimestampTz(None),
            Self::Time(_) => BuiltinType::Time(None),
            Self::TimeTz(_) => BuiltinType::TimeTz(None),
            Self::Jsonb(_) => BuiltinType::Jsonb,
            Self::Uuid(_) => BuiltinType::Uuid,
            Self::Interval(_) => BuiltinType::Interval(super::IntervalTypmod::UNMODIFIED),
            Self::Float4(_) => BuiltinType::Real,
            Self::Float8(_) => BuiltinType::DoublePrecision,
        }
    }
}

/// The integer narrowings `int82`, `int84` and `int42`, `int*_numeric` and the `numeric()`
/// length coercion, `i*tof` or `i*tod`, of an integer to a target that
/// [`BuiltinType::takes_integer`].
fn integer(value: i64, target: BuiltinType) -> Result<CastValue, CastError> {
    match target {
        BuiltinType::Numeric(typmod) => return numeric_typmod(PgNumeric::from(value), typmod),
        BuiltinType::Real => return Ok(CastValue::Float4(PgFloat4::from_integer(value))),
        BuiltinType::DoublePrecision => {
            return Ok(CastValue::Float8(PgFloat8::from_integer(value)));
        }
        _ => {}
    }
    IntegerType::try_from(target)
        .expect("the other targets taking an integer are integer types")
        .value(value)
}

/// `numeric_in`, its refusal as the cast error.
fn numeric_input(text: &str) -> Result<PgNumeric, CastError> {
    PgNumeric::parse(text).map_err(numeric_input_error)
}

/// The cast error of a refusal by `numeric_in`, which raises only a syntax error or an overflow.
fn numeric_input_error(error: NumericError) -> CastError {
    if error == NumericError::InvalidInputSyntax {
        CastError::InvalidInputSyntax(BuiltinType::Numeric(None))
    } else {
        CastError::NumericFormatOverflow
    }
}

/// A `double precision`, the refusal of `float8in`, which raises only a syntax error or an
/// out-of-range error, as the cast error.
fn float8_value(value: Result<PgFloat8, Float8Error>) -> Result<CastValue, CastError> {
    value.map(CastValue::Float8).map_err(|error| {
        if error == Float8Error::InvalidInputSyntax {
            CastError::InvalidInputSyntax(BuiltinType::DoublePrecision)
        } else {
            CastError::ValueOutOfRange(BuiltinType::DoublePrecision)
        }
    })
}

/// A `real`, the refusal of `float4in` or `dtof` as the cast error.
fn float4_value(value: Result<PgFloat4, Float4Error>) -> Result<CastValue, CastError> {
    value.map(CastValue::Float4).map_err(|error| match error {
        Float4Error::InvalidInputSyntax => CastError::InvalidInputSyntax(BuiltinType::Real),
        Float4Error::OutOfRange(_) => CastError::ValueOutOfRange(BuiltinType::Real),
        Float4Error::Overflow => CastError::FloatOverflow,
        Float4Error::Underflow => CastError::FloatUnderflow,
    })
}

/// The cast error of a refusal by `jsonb_in`, the one by `numeric_in` for a number in it.
fn jsonb_input_error(error: JsonbError) -> CastError {
    match error {
        JsonbError::Numeric(error) => numeric_input_error(error),
        error => CastError::Jsonb(error),
    }
}

/// An interval, its refusal as the cast error.
fn interval_value(span: Result<PgInterval, IntervalError>) -> Result<CastValue, CastError> {
    span.map(CastValue::Interval).map_err(|error| match error {
        IntervalError::InvalidSyntax => {
            CastError::InvalidInputSyntax(BuiltinType::Interval(super::IntervalTypmod::UNMODIFIED))
        }
        IntervalError::FieldValueOutOfRange => CastError::IntervalFieldValueOutOfRange,
        IntervalError::OutOfRange => CastError::IntervalOutOfRange,
        IntervalError::DivisionByZero => unreachable!("no cast divides an interval"),
    })
}

/// The lexer's token for a numeric constant.
enum NumberToken {
    /// `decinteger`, `hexinteger`, `octinteger` or `bininteger`.
    Integer,
    /// `numeric` or `real`.
    Decimal,
}

/// The token PostgreSQL 18's `scan.l` reads `bytes` as, or `None` when it is not one numeric
/// constant.
fn scan_number(bytes: &[u8]) -> Option<NumberToken> {
    let (radix, digits) = match bytes {
        [b'0', b'x' | b'X', digits @ ..] => (16, digits),
        [b'0', b'o' | b'O', digits @ ..] => (8, digits),
        [b'0', b'b' | b'B', digits @ ..] => (2, digits),
        _ => return scan_decimal(bytes),
    };
    // `0[xX](_?{hexdigit})+`, where an underscore may follow the prefix.
    let mut at = 0;
    while at < digits.len() {
        at += usize::from(digits[at] == b'_');
        if !digits
            .get(at)
            .is_some_and(|&b| char::from(b).is_digit(radix))
        {
            return None;
        }
        at += 1;
    }
    (at > 0).then_some(NumberToken::Integer)
}

/// `decinteger`, `numeric` or `real`.
fn scan_decimal(bytes: &[u8]) -> Option<NumberToken> {
    let integer = scan_decinteger(bytes);
    let mut at = integer;
    let mut token = NumberToken::Integer;
    if bytes.get(at) == Some(&b'.') {
        token = NumberToken::Decimal;
        at += 1;
        let fraction = scan_decinteger(&bytes[at..]);
        if integer == 0 && fraction == 0 {
            return None;
        }
        at += fraction;
    } else if integer == 0 {
        return None;
    }
    if matches!(bytes.get(at), Some(b'e' | b'E')) {
        token = NumberToken::Decimal;
        at += 1;
        at += usize::from(matches!(bytes.get(at), Some(b'+' | b'-')));
        let exponent = scan_decinteger(&bytes[at..]);
        if exponent == 0 {
            return None;
        }
        at += exponent;
    }
    (at == bytes.len()).then_some(token)
}

/// The length of the leading `{decdigit}(_?{decdigit})*`, `0` when there is none.
fn scan_decinteger(bytes: &[u8]) -> usize {
    if !bytes.first().is_some_and(u8::is_ascii_digit) {
        return 0;
    }
    let mut at = 1;
    loop {
        let next = at + usize::from(bytes.get(at) == Some(&b'_'));
        if !bytes.get(next).is_some_and(u8::is_ascii_digit) {
            return at;
        }
        at = next + 1;
    }
}

/// The cast of an unknown literal, which reads it as [`cast_text`] does a `text` value, except
/// that `coerce_type` hands `interval_in` the target's modifier, so the fields of an interval
/// type pick the unit of a bare number, as in `interval '90' minute`.
fn cast_quoted(text: &str, target: BuiltinType) -> Result<CastValue, CastError> {
    match target {
        BuiltinType::Interval(typmod) if !text.contains('\0') => {
            interval_value(parse_interval_typmod(text, typmod))
        }
        _ => cast_text(text, target),
    }
}

/// The value PostgreSQL 18's explicit cast `value::target` produces for a `text` value, or the
/// error it raises, as [`cast_value`] casts a [`CastValue::Text`] holding `text`.
///
/// The cast is `pg_cast`'s I/O coercion, the target's input function without the target's
/// modifier, followed by the length coercion. So `'1.75'::text::interval minute` reads `1.75`
/// as seconds, where [`cast_literal`] hands `interval_in` the fields and reads it as minutes.
///
/// # Errors
///
/// The [`CastError`] PostgreSQL raises, or [`CastError::Unsupported`] for a target
/// [`BuiltinType::supports_cast`] declines, a text holding NUL, or a text the target's input
/// function is not modelled for.
///
/// ```
/// use sql_values::postgres::{
///     BuiltinType, CastError, IntervalFields, IntervalTypmod, Literal, cast_literal, cast_text,
/// };
///
/// let id = cast_text("0B8EA0C1-7A5E-4B1F-9C2D-3E4F5A6B7C8D", BuiltinType::Uuid).unwrap();
/// assert_eq!(id.to_string(), "0b8ea0c1-7a5e-4b1f-9c2d-3e4f5a6b7c8d");
/// assert_eq!(cast_text("app_user", BuiltinType::Name).unwrap().to_string(), "app_user");
/// let long = format!("{}é", "a".repeat(62));
/// assert_eq!(cast_text(&long, BuiltinType::Name).unwrap().to_string(), "a".repeat(62));
/// assert_eq!(
///     cast_text("x", BuiltinType::Boolean),
///     Err(CastError::InvalidInputSyntax(BuiltinType::Boolean)),
/// );
///
/// let minute = IntervalTypmod::new(Some(IntervalFields::Minute), None).unwrap();
/// let minute = BuiltinType::Interval(minute);
/// assert_eq!(cast_text("1.75", minute).unwrap().to_string(), "00:00:00");
/// assert_eq!(cast_literal(Literal::Quoted("1.75"), minute).unwrap().to_string(), "00:01:00");
/// ```
pub fn cast_text(text: &str, target: BuiltinType) -> Result<CastValue, CastError> {
    // A string never holds NUL, which ends a C string.
    if text.contains('\0') {
        return Err(CastError::Unsupported);
    }
    match target {
        BuiltinType::Boolean => bool_in(text).map(CastValue::Boolean),
        BuiltinType::Smallint => int_input(text, IntegerType::Smallint),
        BuiltinType::Integer => int_input(text, IntegerType::Integer),
        BuiltinType::Bigint => int_input(text, IntegerType::Bigint),
        BuiltinType::Numeric(typmod) => numeric_typmod(numeric_input(text)?, typmod),
        BuiltinType::Real => float4_value(PgFloat4::parse(text)),
        BuiltinType::DoublePrecision => float8_value(PgFloat8::parse(text)),
        BuiltinType::Text
        | BuiltinType::Varchar(_)
        | BuiltinType::Bpchar(_)
        | BuiltinType::Name => Ok(character(text, target)),
        BuiltinType::Date => PgDate::parse(text, InputContext::new())
            .map(CastValue::Date)
            .map_err(datetime_error),
        BuiltinType::Timestamp(precision) => PgTimestamp::parse(text, InputContext::new())
            .map(|at| {
                CastValue::Timestamp(at.adjust_for_typmod(precision.map(super::TimePrecision::get)))
            })
            .map_err(datetime_error),
        BuiltinType::TimestampTz(precision) => PgTimestampTz::parse(text, InputContext::new())
            .map(|at| {
                CastValue::TimestampTz(
                    at.adjust_for_typmod(precision.map(super::TimePrecision::get)),
                )
            })
            .map_err(datetime_error),
        BuiltinType::Time(precision) => PgTime::parse(text, InputContext::new())
            .map(|time| {
                CastValue::Time(time.adjust_for_typmod(precision.map(super::TimePrecision::get)))
            })
            .map_err(datetime_error),
        BuiltinType::TimeTz(precision) => PgTimeTz::parse(text, InputContext::new())
            .map(|time| {
                CastValue::TimeTz(time.adjust_for_typmod(precision.map(super::TimePrecision::get)))
            })
            .map_err(datetime_error),
        BuiltinType::Jsonb => PgJsonb::parse(text)
            .map(CastValue::Jsonb)
            .map_err(jsonb_input_error),
        BuiltinType::Uuid => {
            PgUuid::parse(text)
                .map(CastValue::Uuid)
                .map_err(|UuidError::InvalidInputSyntax| {
                    CastError::InvalidInputSyntax(BuiltinType::Uuid)
                })
        }
        BuiltinType::Interval(typmod) => {
            interval_value(parse_interval(text).and_then(|span| span.adjust_for_typmod(typmod)))
        }
        _ => Err(CastError::Unsupported),
    }
}

fn numeric_typmod(value: PgNumeric, typmod: Option<NumericTypmod>) -> Result<CastValue, CastError> {
    match typmod {
        Some(typmod) => value.apply_typmod(typmod),
        None => Ok(value),
    }
    .map(CastValue::Numeric)
}

/// The `varchar()` or `bpchar()` length coercion of an explicit cast, which truncates to the
/// length and, for `char(n)`, pads with blanks, or the clip of `namein` and `text_name`.
fn character(text: &str, target: BuiltinType) -> CastValue {
    match target {
        BuiltinType::Name => CastValue::Text(name_clip(text).into()),
        BuiltinType::Varchar(Some(length)) => CastValue::Text(clip(text, length).into()),
        BuiltinType::Bpchar(Some(length)) => {
            let clipped = clip(text, length);
            let mut padded = String::from(clipped);
            let blanks = length.0 - clipped.chars().count();
            padded.extend(core::iter::repeat_n(' ', blanks));
            CastValue::Bpchar(PgBpchar::new(padded))
        }
        BuiltinType::Bpchar(None) => CastValue::Bpchar(PgBpchar::new(String::from(text))),
        _ => CastValue::Text(text.into()),
    }
}

const NAME_MAX_BYTES: usize = 63;

/// The longest prefix of `text` within the bytes a `name` holds, ending at a character boundary
/// as `pg_mbcliplen` does.
fn name_clip(text: &str) -> &str {
    if text.len() <= NAME_MAX_BYTES {
        return text;
    }
    let mut end = NAME_MAX_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// The first `length` characters of `text`.
fn clip(text: &str, length: CharLength) -> &str {
    text.char_indices()
        .nth(length.0)
        .map_or(text, |(end, _)| &text[..end])
}

/// The C library's `isspace` in the C locale.
pub(crate) const fn is_pg_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

pub(crate) fn trim_pg_space(bytes: &[u8]) -> &[u8] {
    let start = bytes.iter().take_while(|&&b| is_pg_space(b)).count();
    let end = bytes
        .iter()
        .rposition(|&b| !is_pg_space(b))
        .map_or(start, |last| last + 1);
    &bytes[start..end.max(start)]
}

/// Reads `boolin`, reporting invalid boolean syntax.
fn bool_in(text: &str) -> Result<bool, CastError> {
    super::parse_bool(text).ok_or(CastError::InvalidInputSyntax(BuiltinType::Boolean))
}

/// Why `pg_strtoint*` refuses text.
enum IntInputError {
    Syntax,
    Range,
}

/// `int_in` read as `integer`, mapping its refusal to the error naming that type.
fn int_input(text: &str, integer: IntegerType) -> Result<CastValue, CastError> {
    let value = int_in(text, integer, false).map_err(|error| match error {
        IntInputError::Syntax => CastError::InvalidInputSyntax(integer.into()),
        IntInputError::Range => CastError::ValueOutOfRange(integer.into()),
    })?;
    Ok(integer
        .value(value)
        .expect("int_in kept the value in the type's range"))
}

/// `pg_strtoint16`, `pg_strtoint32` or `pg_strtoint64` by `integer`, reading blanks, a sign, a
/// decimal, `0x`, `0o` or `0b` integer with single underscores between digits, then blanks. An
/// overflow stops the read where it happens, before any trailing junk is seen.
fn int_in(text: &str, integer: IntegerType, negative: bool) -> Result<i64, IntInputError> {
    let bytes = text.as_bytes();
    let mut at = bytes.iter().take_while(|&&b| is_pg_space(b)).count();
    let negative = negative || bytes.get(at) == Some(&b'-');
    at += usize::from(matches!(bytes.get(at), Some(b'+' | b'-')));
    let radix = match (bytes.get(at), bytes.get(at + 1)) {
        (Some(b'0'), Some(b'x' | b'X')) => 16,
        (Some(b'0'), Some(b'o' | b'O')) => 8,
        (Some(b'0'), Some(b'b' | b'B')) => 2,
        _ => 10,
    };
    if radix != 10 {
        at += 2;
    }
    let first_digit = at;
    let is_digit = |byte: Option<&u8>| byte.is_some_and(|&b| char::from(b).is_digit(radix));
    // The magnitude of the type's minimum, which a negative value reaches.
    let limit = integer.range().start().unsigned_abs();
    let mut magnitude: u64 = 0;
    loop {
        match bytes.get(at) {
            Some(&byte) if is_digit(Some(&byte)) => {
                if magnitude > limit / u64::from(radix) {
                    return Err(IntInputError::Range);
                }
                let digit = char::from(byte).to_digit(radix).expect("checked a digit");
                magnitude = magnitude * u64::from(radix) + u64::from(digit);
                at += 1;
            }
            Some(b'_') => {
                if radix == 10 && at == first_digit {
                    return Err(IntInputError::Syntax);
                }
                at += 1;
                if !is_digit(bytes.get(at)) {
                    return Err(IntInputError::Syntax);
                }
            }
            _ => break,
        }
    }
    if at == first_digit || !bytes[at..].iter().all(|&b| is_pg_space(b)) {
        return Err(IntInputError::Syntax);
    }
    let value = if negative {
        -i128::from(magnitude)
    } else {
        i128::from(magnitude)
    };
    i64::try_from(value)
        .ok()
        .filter(|value| integer.range().contains(value))
        .ok_or(IntInputError::Range)
}

/// The cast error of a refusal by a date or time input function.
fn datetime_error(error: DateTimeError) -> CastError {
    match error {
        DateTimeError::FieldValueOutOfRange => CastError::DateTimeFieldOutOfRange,
        DateTimeError::TimeZoneDisplacementOutOfRange => CastError::TimeZoneDisplacementOutOfRange,
        DateTimeError::DateOutOfRange => CastError::DateOutOfRange,
        DateTimeError::TimestampOutOfRange => CastError::TimestampOutOfRange,

        DateTimeError::InvalidInputSyntax(pg_type) => CastError::InvalidInputSyntax(pg_type),
        DateTimeError::TimestampCannotBeNaN
        | DateTimeError::OutsideJiffRange
        | DateTimeError::NeedsTimeZone
        | DateTimeError::NeedsDateOrder
        | DateTimeError::NeedsCurrentTime
        | DateTimeError::TimeZoneNotRecognized
        | DateTimeError::AbbreviationTimeZoneNotRecognized => CastError::Unsupported,
    }
}

/// Each type's output function under `DateStyle` `ISO`, `IntervalStyle` `postgres` and
/// `TimeZone` `UTC`.
impl fmt::Display for CastValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Boolean(value) => f.write_str(if *value { "t" } else { "f" }),
            Self::Smallint(value) => write!(f, "{value}"),
            Self::Integer(value) => write!(f, "{value}"),
            Self::Bigint(value) => write!(f, "{value}"),
            Self::Numeric(value) => write!(f, "{value}"),
            Self::Text(text) => f.write_str(text),
            Self::Bpchar(value) => write!(f, "{value}"),
            Self::Date(date) => write!(f, "{date}"),
            Self::Timestamp(at) => write!(f, "{at}"),
            Self::TimestampTz(at) => write!(f, "{at}"),
            Self::Time(time) => write!(f, "{time}"),
            Self::TimeTz(time) => write!(f, "{time}"),
            Self::Jsonb(value) => write!(f, "{value}"),
            Self::Uuid(value) => write!(f, "{value}"),
            Self::Interval(span) => write!(f, "{span}"),
            Self::Float4(value) => write!(f, "{value}"),
            Self::Float8(value) => write!(f, "{value}"),
        }
    }
}
