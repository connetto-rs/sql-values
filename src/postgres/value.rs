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
    cast::{CastError, CastValue},
    datetime::{PgDate, PgTime, PgTimeTz, PgTimestamp, PgTimestampTz},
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
/// its bytes, as `uuid_cmp` does. Each remaining variant has a separate comparison family,
/// ordered after `uuid` in the order `bpchar`, `timestamptz`, `time`, `timetz`, `interval`,
/// `double precision`. A `double precision` stands apart from the integers and `numeric`, since
/// PostgreSQL compares them by casting the other side to `double precision`, which equates two
/// different `numeric` values with one double. Cross-family comparisons require the caller's
/// coercion and session settings.
///
/// Its [`Display`](fmt::Display) uses `DateStyle` `ISO`, `TimeZone` `UTC`, `IntervalStyle`
/// `postgres` and `extra_float_digits` `1`, as [`CastValue`]'s does.
///
/// ```
/// extern crate alloc;
///
/// use alloc::collections::BTreeSet;
///
/// use sql_values::postgres::{InputContext, PgDate, PgFloat8, PgNumeric, PgTimestamp, PgValue};
///
/// let four = PgValue::Numeric(PgNumeric::parse("4.00").unwrap());
/// assert_eq!(PgValue::Integer(4), four);
/// assert!(PgValue::Integer(5) > four);
/// assert_eq!(BTreeSet::from([PgValue::Integer(4), four]).len(), 1);
///
/// let tenth = PgValue::Float8(PgFloat8::from(0.1));
/// let exact_tenth = PgValue::Numeric(PgNumeric::parse("0.1").unwrap());
/// assert_ne!(tenth, exact_tenth);
/// assert_eq!(BTreeSet::from([tenth, exact_tenth]).len(), 2);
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
    /// A `double precision`, compared as `float8_cmp_internal` does, with `NaN` above every
    /// other value and `-0` equal to `0`.
    Float8(PgFloat8),
}

impl PgValue {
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
            Self::Float8(_) => 12,
        }
    }

    /// The value as a [`CastValue`], an integer held as `integer`.
    ///
    /// # Errors
    ///
    /// [`CastError::OutOfRange`] for an integer outside [`IntegerType::range`].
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
            Self::Float8(value) => CastValue::Float8(value),
            Self::Array(_) => return Err(CastError::Unsupported),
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
            | Self::Float8(_) => false,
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
            CastValue::Float8(value) => Self::Float8(value),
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
            (Self::Float8(left), Self::Float8(right)) => left.cmp(right),
            (left, right) => left.family().cmp(&right.family()),
        }
    }
}

impl Hash for PgValue {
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
            Self::Float8(value) => value.hash(state),
        }
    }
}

impl fmt::Display for PgValue {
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
            Self::Float8(value) => write!(f, "{value}"),
        }
    }
}
