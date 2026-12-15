//! A known PostgreSQL value of one of the types whose comparisons need no setting, compared as
//! PostgreSQL 18's comparison operators compare it, across types where it has an operator between
//! them.

use alloc::string::String;
use core::{
    cmp::Ordering,
    fmt,
    hash::{Hash, Hasher},
};

use super::{
    array::PgArray,
    bpchar::PgBpchar,
    bytea::{PgBytea, write_hex},
    cast::{CastError, CastValue},
    datetime::{PgDate, PgTime, PgTimeTz, PgTimestamp, PgTimestampTz},
    float4::PgFloat4,
    float8::PgFloat8,
    integer::IntegerType,
    interval::PgInterval,
    jsonb::PgJsonb,
    numeric::PgNumeric,
    uuid::PgUuid,
};

/// A known PostgreSQL value, equal, ordered and hashed by its type's comparison operators.
///
/// An integer of every width and a `numeric` compare by value, as `int48eq`, or `numeric_eq` after
/// `int8_numeric`, compares them, so `4`, `4::bigint` and `4.00` are one value. A `date` compares
/// with a `timestamp` as `date_cmp_timestamp` does, equal to its midnight. A `text` compares by
/// its bytes, as under the `C` collation, and so do the strings in a `jsonb`. A `uuid` compares by
/// its bytes, as `uuid_cmp` does. A `real` compares with a `double precision` as `float48eq`
/// compares them, by its exact `double precision`. Each remaining variant has a separate
/// comparison family, ordered after `uuid` in the order `bpchar`, `timestamptz`, `time`, `timetz`,
/// `interval`, `real` and `double precision`, `bytea`. A `real` or `double precision` stands apart
/// from the integers and `numeric`, since PostgreSQL compares them by casting the other side to
/// the float type, which equates two different `numeric` values with one float. Cross-family
/// comparisons require the caller's coercion and session settings.
///
/// Its [`Display`](fmt::Display) uses `DateStyle` `ISO`, `TimeZone` `UTC`, `IntervalStyle`
/// `postgres` and `extra_float_digits` `1`, as [`CastValue`]'s does, and `bytea_output` `hex`.
///
/// [`PgValueRef`] borrows a value's payload and compares, hashes and prints as the value does.
///
/// ```
/// extern crate alloc;
///
/// use alloc::collections::BTreeSet;
///
/// use sql_values::postgres::{
///     InputContext, PgDate, PgFloat4, PgFloat8, PgNumeric, PgTimestamp, PgValue,
/// };
///
/// let four = PgValue::Numeric(PgNumeric::parse("4.00").unwrap());
/// assert_eq!(PgValue::Integer(4), four);
/// assert!(PgValue::Integer(5) > four);
/// assert_eq!(BTreeSet::from([PgValue::Integer(4), four]).len(), 1);
///
/// let tenth = PgValue::Float8(PgFloat8::from(0.1));
/// let exact_tenth = PgValue::Numeric(PgNumeric::parse("0.1").unwrap());
/// assert_ne!(tenth, exact_tenth);
/// assert_eq!(BTreeSet::from([tenth.clone(), exact_tenth]).len(), 2);
///
/// let real_tenth = PgValue::Float4(PgFloat4::from(0.1));
/// assert_ne!(real_tenth, tenth);
/// assert_eq!(real_tenth, PgValue::Float8(PgFloat8::from(f64::from(0.1_f32))));
///
/// let day = PgValue::Date(PgDate::from_ymd(2026, 1, 1).unwrap());
/// let midnight = PgTimestamp::parse("2026-01-01 00:00", InputContext::new()).unwrap();
/// assert_eq!(day, PgValue::Timestamp(midnight));
///
/// assert!(PgValue::Text("B".into()) < PgValue::Text("a".into()));
/// assert!(PgValue::Boolean(true) < PgValue::Integer(0));
/// assert_eq!(PgValue::Boolean(true).to_string(), "t");
/// ```
#[derive(Debug, Clone)]
pub enum PgValue {
    /// A `boolean`, `false` before `true`.
    Boolean(bool),
    /// A `smallint`, `integer` or `bigint`, whichever its width.
    Integer(i64),
    /// A `numeric`.
    Numeric(PgNumeric),
    /// A `text` or `varchar`.
    Text(String),
    /// A `date`.
    Date(PgDate),
    /// A `timestamp`.
    Timestamp(PgTimestamp),
    /// An array of values over its dimensions, in row-major order.
    Array(PgArray),
    /// A `jsonb`.
    Jsonb(PgJsonb),
    /// A `uuid`.
    Uuid(PgUuid),
    /// A `char(n)`, compared without trailing spaces under the `C` collation.
    Bpchar(PgBpchar<'static>),
    /// A `timestamptz`, compared by instant.
    TimestampTz(PgTimestampTz),
    /// A `time`.
    Time(PgTime),
    /// A `timetz`, compared by UTC time and then by offset west of UTC.
    TimeTz(PgTimeTz),
    /// An `interval`, compared with months as 30 days and days as 24 hours.
    Interval(PgInterval),
    /// A `real`, compared as `float4_cmp_internal` does, and with a `double precision` as
    /// `float48eq` and its siblings do.
    Float4(PgFloat4),
    /// A `double precision`, compared as `float8_cmp_internal` does, with `NaN` above every
    /// other value and `-0` equal to `0`.
    Float8(PgFloat8),
    /// A `bytea`, compared bytewise as `byteacmp` does, a prefix before the longer value.
    Bytea(PgBytea),
}

impl PgValue {
    /// The value as a [`CastValue`], an integer held as `integer`.
    ///
    /// # Errors
    ///
    /// [`CastError::OutOfRange`] for an integer outside [`IntegerType::range`], and
    /// [`CastError::Unsupported`] for an array or a `bytea`, which [`CastValue`] does not hold.
    ///
    /// ```
    /// use sql_values::postgres::{CastError, CastValue, IntegerType, BuiltinType, PgValue};
    ///
    /// let value = || PgValue::Integer(40_000);
    /// let held = value().into_cast_value(IntegerType::Integer);
    /// assert_eq!(held, Ok(CastValue::Integer(40_000)));
    /// assert_eq!(
    ///     value().into_cast_value(IntegerType::Smallint),
    ///     Err(CastError::OutOfRange(BuiltinType::Smallint)),
    /// );
    /// assert_eq!(PgValue::from(CastValue::Smallint(7)), PgValue::Integer(7));
    /// ```
    pub fn into_cast_value(self, integer: IntegerType) -> Result<CastValue, CastError> {
        Ok(match self {
            Self::Boolean(value) => CastValue::Boolean(value),
            Self::Integer(value) => return integer.value(value),
            Self::Numeric(value) => CastValue::Numeric(value),
            Self::Text(text) => CastValue::Text(text),
            Self::Date(date) => CastValue::Date(date),
            Self::Timestamp(at) => CastValue::Timestamp(at),
            Self::Jsonb(value) => CastValue::Jsonb(value),
            Self::Uuid(value) => CastValue::Uuid(value),
            Self::Bpchar(value) => CastValue::Bpchar(value),
            Self::TimestampTz(value) => CastValue::TimestampTz(value),
            Self::Time(value) => CastValue::Time(value),
            Self::TimeTz(value) => CastValue::TimeTz(value),
            Self::Interval(value) => CastValue::Interval(value),
            Self::Float4(value) => CastValue::Float4(value),
            Self::Float8(value) => CastValue::Float8(value),
            Self::Array(_) | Self::Bytea(_) => return Err(CastError::Unsupported),
        })
    }

    /// The `numeric` of an integer, as `int8_numeric` makes it, or a `numeric` itself.
    #[must_use]
    pub fn as_numeric(&self) -> Option<PgNumeric> {
        match self {
            Self::Integer(value) => Some(PgNumeric::from(*value)),
            Self::Numeric(value) => Some(value.clone()),
            _ => None,
        }
    }

    /// The text of a `text`.
    #[must_use]
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    /// A `date`.
    #[must_use]
    pub const fn as_date(&self) -> Option<PgDate> {
        match self {
            Self::Date(date) => Some(*date),
            _ => None,
        }
    }

    /// The `timestamp` the value equals, a `timestamp` itself or a `date`'s midnight, which a date
    /// from 294277-01-01 has none of.
    ///
    /// ```
    /// use sql_values::postgres::{PgDate, PgValue};
    ///
    /// let day = PgValue::Date(PgDate::from_ymd(2026, 1, 1).unwrap());
    /// assert_eq!(day.as_timestamp().unwrap().to_string(), "2026-01-01 00:00:00");
    /// let late = PgValue::Date(PgDate::from_ymd(294_277, 1, 1).unwrap());
    /// assert_eq!(late.as_timestamp(), None);
    /// ```
    #[must_use]
    pub fn as_timestamp(&self) -> Option<PgTimestamp> {
        match self {
            Self::Date(date) => date.to_timestamp().ok(),
            Self::Timestamp(at) => Some(*at),
            _ => None,
        }
    }

    /// The type's output function, or `None` when session settings decide its spelling.
    ///
    /// ```
    /// use sql_values::postgres::{PgDate, PgValue};
    ///
    /// let flag = PgValue::Boolean(false);
    /// assert_eq!(flag.output().map(|output| output.to_string()).as_deref(), Some("f"));
    /// assert!(PgValue::Date(PgDate::from_ymd(2026, 1, 1).unwrap()).output().is_none());
    /// ```
    #[must_use]
    pub fn output(&self) -> Option<impl fmt::Display + '_> {
        self.has_stable_output().then_some(self)
    }

    /// Whether output is independent of session settings, including nested array elements.
    fn has_stable_output(&self) -> bool {
        match self {
            Self::Date(_)
            | Self::Timestamp(_)
            | Self::TimestampTz(_)
            | Self::Interval(_)
            | Self::Float4(_)
            | Self::Float8(_)
            | Self::Bytea(_) => false,
            Self::Array(array) => array
                .elements()
                .iter()
                .flatten()
                .all(Self::has_stable_output),
            _ => true,
        }
    }
}

/// Preserves every value represented by [`CastValue`].
impl From<CastValue> for PgValue {
    fn from(value: CastValue) -> Self {
        match value {
            CastValue::Boolean(value) => Self::Boolean(value),
            CastValue::Smallint(value) => Self::Integer(value.into()),
            CastValue::Integer(value) => Self::Integer(value.into()),
            CastValue::Bigint(value) => Self::Integer(value),
            CastValue::Numeric(value) => Self::Numeric(value),
            CastValue::Text(text) => Self::Text(text),
            CastValue::Date(date) => Self::Date(date),
            CastValue::Timestamp(at) => Self::Timestamp(at),
            CastValue::Jsonb(value) => Self::Jsonb(value),
            CastValue::Uuid(value) => Self::Uuid(value),
            CastValue::Bpchar(value) => Self::Bpchar(value),
            CastValue::TimestampTz(value) => Self::TimestampTz(value),
            CastValue::Time(value) => Self::Time(value),
            CastValue::TimeTz(value) => Self::TimeTz(value),
            CastValue::Interval(value) => Self::Interval(value),
            CastValue::Float4(value) => Self::Float4(value),
            CastValue::Float8(value) => Self::Float8(value),
        }
    }
}

/// Copies the borrowed payload.
impl From<PgValueRef<'_>> for PgValue {
    fn from(value: PgValueRef<'_>) -> Self {
        match value {
            PgValueRef::Boolean(value) => Self::Boolean(value),
            PgValueRef::Integer(value) => Self::Integer(value),
            PgValueRef::Numeric(value) => Self::Numeric(value.clone()),
            PgValueRef::Text(text) => Self::Text(text.into()),
            PgValueRef::Date(date) => Self::Date(date),
            PgValueRef::Timestamp(at) => Self::Timestamp(at),
            PgValueRef::Array(array) => Self::Array(array.clone()),
            PgValueRef::Jsonb(value) => Self::Jsonb(value.clone()),
            PgValueRef::Uuid(value) => Self::Uuid(value),
            PgValueRef::Bpchar(value) => Self::Bpchar(PgBpchar::new(String::from(value.as_str()))),
            PgValueRef::TimestampTz(value) => Self::TimestampTz(value),
            PgValueRef::Time(value) => Self::Time(value),
            PgValueRef::TimeTz(value) => Self::TimeTz(value),
            PgValueRef::Interval(value) => Self::Interval(value),
            PgValueRef::Float4(value) => Self::Float4(value),
            PgValueRef::Float8(value) => Self::Float8(value),
            PgValueRef::Bytea(bytes) => Self::Bytea(PgBytea::from(bytes.to_vec())),
        }
    }
}

impl PartialEq for PgValue {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for PgValue {}

impl PartialOrd for PgValue {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for PgValue {
    fn cmp(&self, other: &Self) -> Ordering {
        PgValueRef::from(self).cmp(&PgValueRef::from(other))
    }
}

impl Hash for PgValue {
    fn hash<H: Hasher>(&self, state: &mut H) {
        PgValueRef::from(self).hash(state);
    }
}

impl fmt::Display for PgValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        PgValueRef::from(self).fmt(f)
    }
}

/// A [`PgValue`] whose text, bytes, `numeric`, `jsonb`, `char(n)` and array are borrowed, equal,
/// ordered, hashed and printed as the [`PgValue`] holding the same payload.
///
/// ```
/// use sql_values::postgres::{PgBpchar, PgBytea, PgNumeric, PgValue, PgValueRef};
///
/// let four = PgNumeric::parse("4.00").unwrap();
/// assert_eq!(PgValueRef::Integer(4), PgValueRef::Numeric(&four));
/// assert!(PgValueRef::Text("B") < PgValueRef::Text("a"));
/// assert_eq!(
///     PgValueRef::Bpchar(PgBpchar::new("ab  ")),
///     PgValueRef::Bpchar(PgBpchar::new("ab")),
/// );
/// assert!(PgValueRef::Bytea(b"\x00") < PgValueRef::Bytea(b"\x00\x00"));
/// assert!(PgValueRef::Bytea(b"\x00\x00") < PgValueRef::Bytea(b"\x01"));
/// assert_eq!(PgValueRef::Bytea(b"hi").to_string(), r"\x6869");
///
/// let owned = PgValue::Text("a".into());
/// assert!(matches!(PgValueRef::from(&owned), PgValueRef::Text("a")));
/// let bytes = PgValue::from(PgValueRef::Bytea(b"hi"));
/// assert_eq!(bytes, PgValue::Bytea(PgBytea::from(b"hi".to_vec())));
/// ```
#[derive(Debug, Clone)]
pub enum PgValueRef<'a> {
    /// A `boolean`.
    Boolean(bool),
    /// A `smallint`, `integer` or `bigint`.
    Integer(i64),
    /// A `numeric`.
    Numeric(&'a PgNumeric),
    /// A `text` or `varchar`.
    Text(&'a str),
    /// A `date`.
    Date(PgDate),
    /// A `timestamp`.
    Timestamp(PgTimestamp),
    /// An array.
    Array(&'a PgArray),
    /// A `jsonb`.
    Jsonb(&'a PgJsonb),
    /// A `uuid`.
    Uuid(PgUuid),
    /// A `char(n)`.
    Bpchar(PgBpchar<'a>),
    /// A `timestamptz`.
    TimestampTz(PgTimestampTz),
    /// A `time`.
    Time(PgTime),
    /// A `timetz`.
    TimeTz(PgTimeTz),
    /// An `interval`.
    Interval(PgInterval),
    /// A `real`.
    Float4(PgFloat4),
    /// A `double precision`.
    Float8(PgFloat8),
    /// A `bytea`'s bytes.
    Bytea(&'a [u8]),
}

impl PgValueRef<'_> {
    /// The rank of the value's types among the ones PostgreSQL has no operator between.
    const fn family(&self) -> u8 {
        match self {
            Self::Boolean(_) => 0,
            Self::Integer(_) | Self::Numeric(_) => 1,
            Self::Text(_) => 2,
            Self::Date(_) | Self::Timestamp(_) => 3,
            Self::Array(_) => 4,
            Self::Jsonb(_) => 5,
            Self::Uuid(_) => 6,
            Self::Bpchar(_) => 7,
            Self::TimestampTz(_) => 8,
            Self::Time(_) => 9,
            Self::TimeTz(_) => 10,
            Self::Interval(_) => 11,
            Self::Float4(_) | Self::Float8(_) => 12,
            Self::Bytea(_) => 13,
        }
    }

    /// The value borrowing what `self` borrows, or what it owns, without copying a payload.
    pub(super) fn reborrow(&self) -> PgValueRef<'_> {
        match self {
            Self::Bpchar(value) => PgValueRef::Bpchar(PgBpchar::new(value.as_str())),
            Self::Boolean(value) => PgValueRef::Boolean(*value),
            Self::Integer(value) => PgValueRef::Integer(*value),
            Self::Numeric(value) => PgValueRef::Numeric(value),
            Self::Text(text) => PgValueRef::Text(text),
            Self::Date(date) => PgValueRef::Date(*date),
            Self::Timestamp(at) => PgValueRef::Timestamp(*at),
            Self::Array(array) => PgValueRef::Array(array),
            Self::Jsonb(value) => PgValueRef::Jsonb(value),
            Self::Uuid(value) => PgValueRef::Uuid(*value),
            Self::TimestampTz(value) => PgValueRef::TimestampTz(*value),
            Self::Time(value) => PgValueRef::Time(*value),
            Self::TimeTz(value) => PgValueRef::TimeTz(*value),
            Self::Interval(value) => PgValueRef::Interval(*value),
            Self::Float4(value) => PgValueRef::Float4(*value),
            Self::Float8(value) => PgValueRef::Float8(*value),
            Self::Bytea(bytes) => PgValueRef::Bytea(bytes),
        }
    }
}

/// Borrows the payload without copying it.
impl<'a> From<&'a PgValue> for PgValueRef<'a> {
    fn from(value: &'a PgValue) -> Self {
        match value {
            PgValue::Boolean(value) => Self::Boolean(*value),
            PgValue::Integer(value) => Self::Integer(*value),
            PgValue::Numeric(value) => Self::Numeric(value),
            PgValue::Text(text) => Self::Text(text),
            PgValue::Date(date) => Self::Date(*date),
            PgValue::Timestamp(at) => Self::Timestamp(*at),
            PgValue::Array(array) => Self::Array(array),
            PgValue::Jsonb(value) => Self::Jsonb(value),
            PgValue::Uuid(value) => Self::Uuid(*value),
            PgValue::Bpchar(value) => Self::Bpchar(PgBpchar::new(value.as_str())),
            PgValue::TimestampTz(value) => Self::TimestampTz(*value),
            PgValue::Time(value) => Self::Time(*value),
            PgValue::TimeTz(value) => Self::TimeTz(*value),
            PgValue::Interval(value) => Self::Interval(*value),
            PgValue::Float4(value) => Self::Float4(*value),
            PgValue::Float8(value) => Self::Float8(*value),
            PgValue::Bytea(value) => Self::Bytea(value.as_bytes()),
        }
    }
}

impl PartialEq for PgValueRef<'_> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for PgValueRef<'_> {}

impl PartialOrd for PgValueRef<'_> {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for PgValueRef<'_> {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Boolean(left), Self::Boolean(right)) => left.cmp(right),
            (Self::Integer(left), Self::Integer(right)) => left.cmp(right),
            (Self::Integer(left), Self::Numeric(right)) => right.cmp_integer(*left).reverse(),
            (Self::Numeric(left), Self::Integer(right)) => left.cmp_integer(*right),
            (Self::Numeric(left), Self::Numeric(right)) => left.cmp(right),
            (Self::Text(left), Self::Text(right)) => left.cmp(right),
            (Self::Date(left), Self::Date(right)) => left.cmp(right),
            (Self::Date(left), Self::Timestamp(right)) => left.cmp_timestamp(*right),
            (Self::Timestamp(left), Self::Date(right)) => right.cmp_timestamp(*left).reverse(),
            (Self::Timestamp(left), Self::Timestamp(right)) => left.cmp(right),
            (Self::Array(left), Self::Array(right)) => left.cmp(right),
            (Self::Jsonb(left), Self::Jsonb(right)) => left.cmp(right),
            (Self::Uuid(left), Self::Uuid(right)) => left.cmp(right),
            (Self::Bpchar(left), Self::Bpchar(right)) => left.as_text().cmp(right.as_text()),
            (Self::TimestampTz(left), Self::TimestampTz(right)) => left.cmp(right),
            (Self::Time(left), Self::Time(right)) => left.cmp(right),
            (Self::TimeTz(left), Self::TimeTz(right)) => left.cmp(right),
            (Self::Interval(left), Self::Interval(right)) => left.cmp(right),
            (Self::Float4(left), Self::Float4(right)) => left.cmp(right),
            (Self::Float4(left), Self::Float8(right)) => PgFloat8::from(*left).cmp(right),
            (Self::Float8(left), Self::Float4(right)) => left.cmp(&PgFloat8::from(*right)),
            (Self::Float8(left), Self::Float8(right)) => left.cmp(right),
            (Self::Bytea(left), Self::Bytea(right)) => left.cmp(right),
            (left, right) => left.family().cmp(&right.family()),
        }
    }
}

impl Hash for PgValueRef<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.family().hash(state);
        match self {
            Self::Boolean(value) => value.hash(state),
            Self::Integer(value) => PgNumeric::hash_integer(*value, state),
            Self::Numeric(value) => value.hash(state),
            Self::Text(text) => text.hash(state),
            // A date past every timestamp equals none of them.
            Self::Date(date) => match date.to_timestamp() {
                Ok(at) => at.hash(state),
                Err(_) => date.hash(state),
            },
            Self::Timestamp(at) => at.hash(state),
            Self::Array(array) => array.hash(state),
            Self::Jsonb(value) => value.hash(state),
            Self::Uuid(value) => value.hash(state),
            Self::Bpchar(value) => value.hash(state),
            Self::TimestampTz(value) => value.hash(state),
            Self::Time(value) => value.hash(state),
            Self::TimeTz(value) => value.hash(state),
            Self::Interval(value) => value.hash(state),
            Self::Float4(value) => value.hash(state),
            Self::Float8(value) => value.hash(state),
            Self::Bytea(bytes) => bytes.hash(state),
        }
    }
}

impl fmt::Display for PgValueRef<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Boolean(value) => f.write_str(if *value { "t" } else { "f" }),
            Self::Integer(value) => write!(f, "{value}"),
            Self::Numeric(value) => write!(f, "{value}"),
            Self::Text(text) => f.write_str(text),
            Self::Date(date) => write!(f, "{date}"),
            Self::Timestamp(at) => write!(f, "{at}"),
            Self::Array(array) => write!(f, "{array}"),
            Self::Jsonb(value) => write!(f, "{value}"),
            Self::Uuid(value) => write!(f, "{value}"),
            Self::Bpchar(value) => write!(f, "{value}"),
            Self::TimestampTz(value) => write!(f, "{value}"),
            Self::Time(value) => write!(f, "{value}"),
            Self::TimeTz(value) => write!(f, "{value}"),
            Self::Interval(value) => write!(f, "{value}"),
            Self::Float4(value) => write!(f, "{value}"),
            Self::Float8(value) => write!(f, "{value}"),
            Self::Bytea(bytes) => write_hex(f, bytes),
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::{string::ToString, vec, vec::Vec};

    use super::*;
    use crate::postgres::{InputContext, PgBytea, parse_interval};

    /// One value of every variant, a `numeric` with trailing zeros and a `char(n)` with trailing
    /// blanks among them, since equality alone ignores both.
    fn every_variant() -> Vec<PgValue> {
        let context = InputContext::new();
        vec![
            PgValue::Boolean(true),
            PgValue::Integer(-7),
            PgValue::Numeric(PgNumeric::parse("1.50").unwrap()),
            PgValue::Text("a b".into()),
            PgValue::Date(PgDate::from_ymd(2026, 1, 1).unwrap()),
            PgValue::Timestamp(PgTimestamp::parse("2026-01-01 03:00", context).unwrap()),
            PgValue::Array(PgArray::new(vec![Some(PgValue::Integer(1)), None])),
            PgValue::Jsonb(PgJsonb::parse(r#"{"b": 1, "a": [true]}"#).unwrap()),
            PgValue::Uuid(PgUuid::parse("a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11").unwrap()),
            PgValue::Bpchar(PgBpchar::new("ab  ")),
            PgValue::TimestampTz(PgTimestampTz::parse("2026-01-01 03:00+02", context).unwrap()),
            PgValue::Time(PgTime::parse("12:00:00.5", context).unwrap()),
            PgValue::TimeTz(PgTimeTz::parse("12:00+01", context).unwrap()),
            PgValue::Interval(parse_interval("1 mon 2 days").unwrap()),
            PgValue::Float4(PgFloat4::parse("0.1").unwrap()),
            PgValue::Float8(PgFloat8::parse("0.1").unwrap()),
            PgValue::Bytea(PgBytea::parse(r"\x00ff").unwrap()),
        ]
    }

    #[test]
    fn a_borrowed_value_copies_back_to_the_value_it_borrows() {
        for value in every_variant() {
            let copied = PgValue::from(PgValueRef::from(&value));
            assert_eq!(copied, value);
            assert_eq!(copied.to_string(), value.to_string());
        }
    }
}
