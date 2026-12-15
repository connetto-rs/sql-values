//! PostgreSQL 18's `real`, read as `float4in` reads it, printed as `float4out` prints it under the
//! default `extra_float_digits` of 1, ordered as `float4_cmp_internal` orders it, and converted as
//! the casts of `float.c`, `int8.c` and `numeric.c` do.

use alloc::string::{String, ToString};
use core::{
    cmp::Ordering,
    fmt,
    hash::{Hash, Hasher},
};
use sqlstate::{SqlState, pg};

use super::{
    cast::CastError,
    float::{int_to_f32, narrow_to_f32},
    float_text::{self, InputError, write_shortest},
    float8::PgFloat8,
    integer::IntegerType,
    numeric::PgNumeric,
};

/// Why `float4in` refuses a text, or `dtof` a `double precision`, one variant per message
/// PostgreSQL raises.
///
/// ```
/// use sql_values::postgres::{Float4Error, PgFloat4, PgFloat8};
///
/// assert_eq!(PgFloat4::parse("1.5x"), Err(Float4Error::InvalidInputSyntax));
/// assert_eq!(
///     PgFloat4::parse(" 1e39 ").unwrap_err().to_string(),
///     "\"1e39\" is out of range for type real",
/// );
/// assert_eq!(PgFloat4::from_float8(PgFloat8::from(1e39)), Err(Float4Error::Overflow));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash, thiserror::Error)]
pub enum Float4Error {
    /// Text that is not one number between optional blanks.
    #[error("invalid input syntax for type real")]
    InvalidInputSyntax,
    /// A number beyond the finite floats, or a nonzero one that rounds to zero, naming the
    /// number as written.
    #[error("\"{0}\" is out of range for type real")]
    OutOfRange(String),
    /// A finite `double precision` beyond the finite floats.
    #[error("value out of range: overflow")]
    Overflow,
    /// A nonzero `double precision` that rounds to zero.
    #[error("value out of range: underflow")]
    Underflow,
}

impl Float4Error {
    /// The SQLSTATE PostgreSQL 18 reports with this error.
    ///
    /// ```
    /// use sql_values::postgres::{PgFloat4, PgFloat8};
    /// use sqlstate::pg;
    ///
    /// assert_eq!(PgFloat4::parse("1.5x").unwrap_err().sqlstate(), pg::INVALID_TEXT_REPRESENTATION);
    /// let error = PgFloat4::from_float8(PgFloat8::from(1e39)).unwrap_err();
    /// assert_eq!(error.sqlstate(), pg::NUMERIC_VALUE_OUT_OF_RANGE);
    /// ```
    #[must_use]
    pub const fn sqlstate(&self) -> SqlState {
        match self {
            Self::InvalidInputSyntax => pg::INVALID_TEXT_REPRESENTATION,
            Self::OutOfRange(_) | Self::Overflow | Self::Underflow => {
                pg::NUMERIC_VALUE_OUT_OF_RANGE
            }
        }
    }
}

/// A PostgreSQL `real`, equal, ordered and hashed as `float4_cmp_internal` compares it, with
/// `NaN` equal to itself and above `Infinity`, and `-0` equal to `0`. Its [`PgFloat8`], the exact
/// `ftod` widening that `float48eq` and its siblings compare by, hashes alike.
///
/// Its [`Display`](fmt::Display) is `float4out`, the shortest text that reads back to the same
/// float, in fixed notation for decimal exponents from -4 to 5 and in exponential notation
/// otherwise.
///
/// ```
/// use sql_values::postgres::{PgFloat4, PgFloat8};
///
/// let float4 = |text| PgFloat4::parse(text).unwrap();
/// assert_eq!(float4(" 0.1 ").to_string(), "0.1");
/// assert_eq!(float4("123456").to_string(), "123456");
/// assert_eq!(float4("1234567").to_string(), "1.234567e+06");
/// assert_eq!(float4("3.14159265358979").to_string(), "3.1415927");
/// assert_eq!(float4("-inf").to_string(), "-Infinity");
/// assert_eq!(float4("-0"), float4("0"));
/// assert!(float4("NaN") > float4("Infinity"));
///
/// let tenth = PgFloat8::from(float4("0.1"));
/// assert_eq!(tenth.to_string(), "0.10000000149011612");
/// assert_ne!(tenth, PgFloat8::from(0.1));
/// ```
#[derive(Debug, Clone, Copy)]
pub struct PgFloat4(f32);

impl PgFloat4 {
    /// Read `text` as `float4in` reads it, C's `strtof` between blanks, refusing a nonzero number
    /// that rounds to zero and one beyond the finite floats.
    ///
    /// # Errors
    ///
    /// [`Float4Error::InvalidInputSyntax`] or [`Float4Error::OutOfRange`], whichever PostgreSQL
    /// raises for `text`.
    pub fn parse(text: &str) -> Result<Self, Float4Error> {
        float_text::read::<f32>(text)
            .map(|value| Self(narrow_to_f32(value)))
            .map_err(|error| match error {
                InputError::Syntax => Float4Error::InvalidInputSyntax,
                InputError::OutOfRange(number) => Float4Error::OutOfRange(number.into()),
            })
    }

    /// The float.
    #[must_use]
    pub const fn value(self) -> f32 {
        self.0
    }

    /// `dtof`, the nearest float, refusing an infinite one of a finite double and a zero one of
    /// a nonzero double.
    ///
    /// # Errors
    ///
    /// [`Float4Error::Overflow`] and [`Float4Error::Underflow`] for those doubles.
    ///
    /// ```
    /// use sql_values::postgres::{Float4Error, PgFloat4, PgFloat8};
    ///
    /// let narrow = |value: f64| PgFloat4::from_float8(PgFloat8::from(value));
    /// assert_eq!(narrow(0.1).unwrap().to_string(), "0.1");
    /// assert_eq!(narrow(f64::INFINITY).unwrap().to_string(), "Infinity");
    /// assert_eq!(narrow(1e-50), Err(Float4Error::Underflow));
    /// ```
    pub fn from_float8(value: PgFloat8) -> Result<Self, Float4Error> {
        let double = value.value();
        let float = narrow_to_f32(double);
        if float.is_infinite() && !double.is_infinite() {
            Err(Float4Error::Overflow)
        } else if float == 0.0 && double != 0.0 {
            Err(Float4Error::Underflow)
        } else {
            Ok(Self(float))
        }
    }

    /// `numeric_float4`, reading the text `numeric_out` prints as `float4in` reads it.
    ///
    /// # Errors
    ///
    /// [`Float4Error::OutOfRange`] for a number beyond the finite floats or one that rounds to
    /// zero, naming all its digits.
    ///
    /// ```
    /// use sql_values::postgres::{PgFloat4, PgNumeric};
    ///
    /// let numeric = PgNumeric::parse("16777217").unwrap();
    /// assert_eq!(PgFloat4::from_numeric(&numeric).unwrap().to_string(), "1.6777216e+07");
    /// assert!(PgFloat4::from_numeric(&PgNumeric::parse("1e39").unwrap()).is_err());
    /// ```
    pub fn from_numeric(numeric: &PgNumeric) -> Result<Self, Float4Error> {
        if numeric.is_nan() {
            Ok(Self(f32::NAN))
        } else if numeric.is_infinite() {
            Ok(Self(if numeric.is_negative() {
                f32::NEG_INFINITY
            } else {
                f32::INFINITY
            }))
        } else {
            Self::parse(&numeric.to_string())
        }
    }

    /// `float4_numeric`, the value rounded to 6 significant digits with ties to even, as `%.6g`
    /// prints it.
    ///
    /// ```
    /// use sql_values::postgres::PgFloat4;
    ///
    /// let numeric = |text| PgFloat4::parse(text).unwrap().to_numeric().to_string();
    /// assert_eq!(numeric("0.1"), "0.1");
    /// assert_eq!(numeric("3.14159265"), "3.14159");
    /// assert_eq!(numeric("1234567"), "1234570");
    /// ```
    #[must_use]
    pub fn to_numeric(self) -> PgNumeric {
        float_text::to_numeric(self.0)
    }

    /// `i8tof`, `i4tof` or `i2tof`, the nearest float with ties to even.
    #[must_use]
    pub fn from_integer(value: i64) -> Self {
        Self(int_to_f32(value))
    }

    /// `ftoi2`, `ftoi4` or `ftoi8` by `integer`, the value rounded with ties to even.
    ///
    /// # Errors
    ///
    /// [`CastError::OutOfRange`] for a rounded value beyond the type, or `NaN`.
    ///
    /// ```
    /// use sql_values::postgres::{BuiltinType, CastError, IntegerType, PgFloat4};
    ///
    /// assert_eq!(PgFloat4::from(2.5).to_integer(IntegerType::Integer), Ok(2));
    /// assert_eq!(
    ///     PgFloat4::from(f32::NAN).to_integer(IntegerType::Bigint),
    ///     Err(CastError::OutOfRange(BuiltinType::Bigint)),
    /// );
    /// ```
    pub fn to_integer(self, integer: IntegerType) -> Result<i64, CastError> {
        PgFloat8::from(self).to_integer(integer)
    }
}

impl From<f32> for PgFloat4 {
    fn from(value: f32) -> Self {
        Self(value)
    }
}

/// `ftod`, exact.
impl From<PgFloat4> for PgFloat8 {
    fn from(value: PgFloat4) -> Self {
        Self::from(f64::from(value.0))
    }
}

impl fmt::Display for PgFloat4 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_shortest(f, self.0)
    }
}

impl PartialEq for PgFloat4 {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for PgFloat4 {}

impl PartialOrd for PgFloat4 {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for PgFloat4 {
    fn cmp(&self, other: &Self) -> Ordering {
        PgFloat8::from(*self).cmp(&PgFloat8::from(*other))
    }
}

impl Hash for PgFloat4 {
    fn hash<H: Hasher>(&self, state: &mut H) {
        PgFloat8::from(*self).hash(state);
    }
}
