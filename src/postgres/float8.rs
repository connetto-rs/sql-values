//! PostgreSQL 18's `double precision`, read as `float8in` reads it, printed as `float8out` prints
//! it under the default `extra_float_digits` of 1, ordered as `float8_cmp_internal` orders it, and
//! computed and converted as the operators, functions and casts of `float.c` and `numeric.c` do.

use alloc::string::{String, ToString};
use core::{
    cmp::Ordering,
    fmt,
    hash::{Hash, Hasher},
    ops::Neg,
};
use sqlstate::{SqlState, pg};

use super::{
    cast::CastError,
    float::{ceil, floor, int_to_f64, round_ties_even, sqrt, trunc, truncate_to_i64},
    float_text::{self, InputError, write_shortest},
    integer::IntegerType,
    numeric::PgNumeric,
};

/// Why `float8in` refuses a text, or an operator or function its operands, one variant per
/// message PostgreSQL raises.
///
/// ```
/// use sql_values::postgres::{Float8Error, PgFloat8};
///
/// assert_eq!(PgFloat8::parse("1.5x"), Err(Float8Error::InvalidInputSyntax));
/// assert_eq!(
///     PgFloat8::parse(" 1e400 ").unwrap_err().to_string(),
///     "\"1e400\" is out of range for type double precision",
/// );
/// let one = PgFloat8::from(1.0);
/// assert_eq!(one.checked_div(PgFloat8::from(0.0)), Err(Float8Error::DivisionByZero));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash, thiserror::Error)]
pub enum Float8Error {
    /// Text that is not one number between optional blanks.
    #[error("invalid input syntax for type double precision")]
    InvalidInputSyntax,
    /// A number beyond the finite doubles, or a nonzero one that rounds to zero, naming the
    /// number as written.
    #[error("\"{0}\" is out of range for type double precision")]
    OutOfRange(String),
    /// An infinite result of finite operands.
    #[error("value out of range: overflow")]
    Overflow,
    /// A zero result of a product or quotient whose operands give none.
    #[error("value out of range: underflow")]
    Underflow,
    /// A division by zero of a dividend other than `NaN`.
    #[error("division by zero")]
    DivisionByZero,
    /// The square root of a number below zero.
    #[error("cannot take square root of a negative number")]
    NegativeSquareRoot,
}

impl Float8Error {
    /// The SQLSTATE PostgreSQL 18 reports with this error.
    ///
    /// ```
    /// use sql_values::postgres::PgFloat8;
    /// use sqlstate::pg;
    ///
    /// let root = PgFloat8::from(-1.0).checked_sqrt().unwrap_err();
    /// assert_eq!(root.sqlstate(), pg::INVALID_ARGUMENT_FOR_POWER_FUNCTION);
    /// let product = PgFloat8::from(1e308).checked_mul(PgFloat8::from(10.0)).unwrap_err();
    /// assert_eq!(product.sqlstate(), pg::NUMERIC_VALUE_OUT_OF_RANGE);
    /// ```
    #[must_use]
    pub const fn sqlstate(&self) -> SqlState {
        match self {
            Self::InvalidInputSyntax => pg::INVALID_TEXT_REPRESENTATION,
            Self::OutOfRange(_) | Self::Overflow | Self::Underflow => {
                pg::NUMERIC_VALUE_OUT_OF_RANGE
            }
            Self::DivisionByZero => pg::DIVISION_BY_ZERO,
            Self::NegativeSquareRoot => pg::INVALID_ARGUMENT_FOR_POWER_FUNCTION,
        }
    }
}

/// A PostgreSQL `double precision`, equal, ordered and hashed as `float8_cmp_internal` compares
/// it, with `NaN` equal to itself and above `Infinity`, and `-0` equal to `0`.
///
/// Its [`Display`](fmt::Display) is `float8out`, the shortest text that reads back to the same
/// double, in fixed notation for decimal exponents from -4 to 14 and in exponential notation
/// otherwise.
///
/// ```
/// use sql_values::postgres::PgFloat8;
///
/// let float8 = |text| PgFloat8::parse(text).unwrap();
/// assert_eq!(float8(" 0.1 ").to_string(), "0.1");
/// assert_eq!(float8("1e15").to_string(), "1e+15");
/// assert_eq!(float8("0.00001").to_string(), "1e-05");
/// assert_eq!(float8("-inf").to_string(), "-Infinity");
/// assert_eq!(float8("0x1.8p1").value(), 3.0);
/// assert_eq!(float8("-0"), float8("0"));
/// assert!(float8("NaN") > float8("Infinity"));
/// assert_eq!(PgFloat8::from(2.5).to_string(), "2.5");
///
/// let distinct: std::collections::HashSet<_> =
///     ["0", "-0", "1", "1.0", "NaN", "-nan"].map(|text| float8(text)).into_iter().collect();
/// assert_eq!(distinct.len(), 3);
/// ```
#[derive(Debug, Clone, Copy)]
pub struct PgFloat8(f64);

impl PgFloat8 {
    /// Read `text` as `float8in` reads it, C's `strtod` between blanks, refusing a nonzero number
    /// that rounds to zero and one beyond the finite doubles.
    ///
    /// # Errors
    ///
    /// The [`Float8Error`] whose message PostgreSQL raises for `text`.
    pub fn parse(text: &str) -> Result<Self, Float8Error> {
        float_text::read::<f64>(text)
            .map(Self)
            .map_err(|error| match error {
                InputError::Syntax => Float8Error::InvalidInputSyntax,
                InputError::OutOfRange(number) => Float8Error::OutOfRange(number.into()),
            })
    }

    /// The double.
    #[must_use]
    pub const fn value(self) -> f64 {
        self.0
    }

    /// `float8_pl`, refusing an infinite sum of finite operands.
    ///
    /// # Errors
    ///
    /// [`Float8Error::Overflow`] for an infinite sum of finite operands.
    ///
    /// ```
    /// use sql_values::postgres::{Float8Error, PgFloat8};
    ///
    /// let sum = PgFloat8::from(0.1).checked_add(PgFloat8::from(0.2));
    /// assert_eq!(sum.unwrap().to_string(), "0.30000000000000004");
    /// let huge = PgFloat8::from(1e308);
    /// assert_eq!(huge.checked_add(huge), Err(Float8Error::Overflow));
    /// ```
    pub fn checked_add(self, other: Self) -> Result<Self, Float8Error> {
        Self::checked(self.0 + other.0, self.has_infinite(other), true)
    }

    /// `float8_mi`, refusing an infinite difference of finite operands.
    ///
    /// # Errors
    ///
    /// [`Float8Error::Overflow`] for an infinite difference of finite operands.
    pub fn checked_sub(self, other: Self) -> Result<Self, Float8Error> {
        Self::checked(self.0 - other.0, self.has_infinite(other), true)
    }

    /// `float8_mul`, refusing an infinite product of finite operands and a zero product of
    /// nonzero operands.
    ///
    /// # Errors
    ///
    /// [`Float8Error::Overflow`] for an infinite product of finite operands, and
    /// [`Float8Error::Underflow`] for a zero product of nonzero operands.
    ///
    /// ```
    /// use sql_values::postgres::{Float8Error, PgFloat8};
    ///
    /// let tiny = PgFloat8::from(1e-308);
    /// assert_eq!(tiny.checked_mul(tiny), Err(Float8Error::Underflow));
    /// let product = PgFloat8::from(0.0).checked_mul(PgFloat8::from(-1.0));
    /// assert_eq!(product.unwrap().to_string(), "-0");
    /// ```
    pub fn checked_mul(self, other: Self) -> Result<Self, Float8Error> {
        let zero_operand = self.0 == 0.0 || other.0 == 0.0;
        Self::checked(self.0 * other.0, self.has_infinite(other), zero_operand)
    }

    /// `float8_div`, refusing a zero divisor unless the dividend is `NaN`, an infinite quotient
    /// of a finite dividend, and a zero quotient of a nonzero dividend by a finite divisor.
    ///
    /// # Errors
    ///
    /// [`Float8Error::DivisionByZero`], [`Float8Error::Overflow`] and
    /// [`Float8Error::Underflow`] for those operands.
    ///
    /// ```
    /// use sql_values::postgres::{Float8Error, PgFloat8};
    ///
    /// let nan = PgFloat8::from(f64::NAN);
    /// assert_eq!(nan.checked_div(PgFloat8::from(0.0)).unwrap().to_string(), "NaN");
    /// let tiny = PgFloat8::from(1e-308);
    /// assert_eq!(tiny.checked_div(PgFloat8::from(1e308)), Err(Float8Error::Underflow));
    /// ```
    pub fn checked_div(self, other: Self) -> Result<Self, Float8Error> {
        if other.0 == 0.0 && !self.0.is_nan() {
            return Err(Float8Error::DivisionByZero);
        }
        let zero_expected = self.0 == 0.0 || other.0.is_infinite();
        Self::checked(self.0 / other.0, self.0.is_infinite(), zero_expected)
    }

    /// Whether either operand is infinite.
    const fn has_infinite(self, other: Self) -> bool {
        self.0.is_infinite() || other.0.is_infinite()
    }

    /// `result` with the checks of `float_overflow_error` and `float_underflow_error`, refusing
    /// an infinite result unless `infinite_operand` is set and a zero one unless `zero_expected`
    /// is.
    fn checked(
        result: f64,
        infinite_operand: bool,
        zero_expected: bool,
    ) -> Result<Self, Float8Error> {
        if result.is_infinite() && !infinite_operand {
            Err(Float8Error::Overflow)
        } else if result == 0.0 && !zero_expected {
            Err(Float8Error::Underflow)
        } else {
            Ok(Self(result))
        }
    }

    /// `float8abs`.
    #[must_use]
    pub const fn abs(self) -> Self {
        Self(self.0.abs())
    }

    /// `dround`, `rint` rounding a half to the even neighbour.
    ///
    /// ```
    /// use sql_values::postgres::PgFloat8;
    ///
    /// let round = |value: f64| PgFloat8::from(value).round().to_string();
    /// assert_eq!([round(2.5), round(3.5), round(-0.5)], ["2", "4", "-0"]);
    /// ```
    #[must_use]
    pub fn round(self) -> Self {
        Self(round_ties_even(self.0))
    }

    /// `dceil`, the least integer not below the value.
    #[must_use]
    pub fn ceil(self) -> Self {
        Self(ceil(self.0))
    }

    /// `dfloor`, the greatest integer not above the value.
    #[must_use]
    pub fn floor(self) -> Self {
        Self(floor(self.0))
    }

    /// `dtrunc`, the value without its fraction.
    #[must_use]
    pub fn trunc(self) -> Self {
        Self(trunc(self.0))
    }

    /// `dsign`, `1` above zero, `-1` below it, and `0` for a zero or `NaN`.
    #[must_use]
    pub fn sign(self) -> Self {
        Self(if self.0 > 0.0 {
            1.0
        } else if self.0 < 0.0 {
            -1.0
        } else {
            0.0
        })
    }

    /// `dsqrt`, correctly rounded, refusing a value below zero.
    ///
    /// # Errors
    ///
    /// [`Float8Error::NegativeSquareRoot`] for a value below zero.
    ///
    /// ```
    /// use sql_values::postgres::{Float8Error, PgFloat8};
    ///
    /// assert_eq!(PgFloat8::from(2.0).checked_sqrt().unwrap().to_string(), "1.4142135623730951");
    /// assert_eq!(PgFloat8::from(-1.0).checked_sqrt(), Err(Float8Error::NegativeSquareRoot));
    /// ```
    pub fn checked_sqrt(self) -> Result<Self, Float8Error> {
        sqrt(self.0)
            .map(Self)
            .ok_or(Float8Error::NegativeSquareRoot)
    }

    /// `numeric_float8`, reading the text `numeric_out` prints as `float8in` reads it.
    ///
    /// # Errors
    ///
    /// [`Float8Error::OutOfRange`] for a number beyond the finite doubles or one that rounds to
    /// zero, naming all its digits.
    ///
    /// ```
    /// use sql_values::postgres::{PgFloat8, PgNumeric};
    ///
    /// let numeric = PgNumeric::parse("0.1000000000000000055511151231257827").unwrap();
    /// assert_eq!(PgFloat8::from_numeric(&numeric), Ok(PgFloat8::from(0.1)));
    /// let huge = PgNumeric::parse("1e400").unwrap();
    /// assert!(PgFloat8::from_numeric(&huge).is_err());
    /// ```
    pub fn from_numeric(numeric: &PgNumeric) -> Result<Self, Float8Error> {
        if numeric.is_nan() {
            Ok(Self(f64::NAN))
        } else if numeric.is_infinite() {
            Ok(Self(if numeric.is_negative() {
                f64::NEG_INFINITY
            } else {
                f64::INFINITY
            }))
        } else {
            Self::parse(&numeric.to_string())
        }
    }

    /// `float8_numeric`, the value rounded to 15 significant digits with ties to even, as
    /// `%.15g` prints it.
    ///
    /// ```
    /// use sql_values::postgres::PgFloat8;
    ///
    /// let numeric = |value: f64| PgFloat8::from(value).to_numeric().to_string();
    /// assert_eq!(numeric(0.1), "0.1");
    /// assert_eq!(numeric(0.123_456_789_012_345_68), "0.123456789012346");
    /// assert_eq!(numeric(f64::NAN), "NaN");
    /// ```
    #[must_use]
    pub fn to_numeric(self) -> PgNumeric {
        float_text::to_numeric(self.0)
    }

    /// `i8tod`, `i4tod` or `i2tod`, the nearest double with ties to even.
    #[must_use]
    pub fn from_integer(value: i64) -> Self {
        Self(int_to_f64(value))
    }

    /// `dtoi2`, `dtoi4` or `dtoi8` by `integer`, the value rounded with ties to even.
    ///
    /// # Errors
    ///
    /// [`CastError::OutOfRange`] for a rounded value beyond the type, or `NaN`.
    ///
    /// ```
    /// use sql_values::postgres::{BuiltinType, CastError, IntegerType, PgFloat8};
    ///
    /// assert_eq!(PgFloat8::from(2.5).to_integer(IntegerType::Integer), Ok(2));
    /// assert_eq!(
    ///     PgFloat8::from(1e20).to_integer(IntegerType::Bigint),
    ///     Err(CastError::OutOfRange(BuiltinType::Bigint)),
    /// );
    /// ```
    pub fn to_integer(self, integer: IntegerType) -> Result<i64, CastError> {
        let rounded = round_ties_even(self.0);
        let minimum = int_to_f64(*integer.range().start());
        if (minimum..-minimum).contains(&rounded) {
            Ok(truncate_to_i64(rounded))
        } else {
            Err(CastError::OutOfRange(integer.into()))
        }
    }
}

/// `float8um`.
impl Neg for PgFloat8 {
    type Output = Self;

    fn neg(self) -> Self {
        Self(-self.0)
    }
}

impl From<f64> for PgFloat8 {
    fn from(value: f64) -> Self {
        Self(value)
    }
}

impl fmt::Display for PgFloat8 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_shortest(f, self.0)
    }
}

impl PartialEq for PgFloat8 {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for PgFloat8 {}

impl PartialOrd for PgFloat8 {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for PgFloat8 {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self.0.is_nan(), other.0.is_nan()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => self
                .0
                .partial_cmp(&other.0)
                .expect("two doubles that are not NaN are ordered"),
        }
    }
}

impl Hash for PgFloat8 {
    fn hash<H: Hasher>(&self, state: &mut H) {
        // Equal values hash alike: every NaN as one, and `-0` as `0`.
        let canonical = if self.0.is_nan() {
            f64::NAN
        } else if self.0 == 0.0 {
            0.0
        } else {
            self.0
        };
        canonical.to_bits().hash(state);
    }
}
