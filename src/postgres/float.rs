//! C's `double` conversions, rounding and square root as PostgreSQL's `float.c`, `timestamp.c`
//! and `datetime.c` use them, with no `libm`.

/// `rint` in the default rounding mode, ties to even.
pub(crate) fn round_ties_even(value: f64) -> f64 {
    const TWO_POW_52: f64 = 4_503_599_627_370_496.0;
    let magnitude = if value.is_sign_negative() {
        -value
    } else {
        value
    };
    if magnitude >= TWO_POW_52 {
        return value;
    }
    // At 2^52 no fraction bits are left, so the addition rounds ties to even.
    let rounded = (magnitude + TWO_POW_52) - TWO_POW_52;
    if value.is_sign_negative() {
        -rounded
    } else {
        rounded
    }
}

/// `TSROUND`, rounding to the microsecond.
pub(crate) fn ts_round(value: f64) -> f64 {
    const TS_PREC_INV: f64 = 1_000_000.0;
    round_ties_even(value * TS_PREC_INV) / TS_PREC_INV
}

/// `FLOAT8_FITS_IN_INT32`.
pub(crate) fn fits_in_i32(value: f64) -> bool {
    !value.is_nan() && value >= f64::from(i32::MIN) && value < -f64::from(i32::MIN)
}

/// `FLOAT8_FITS_IN_INT64`.
pub(crate) fn fits_in_i64(value: f64) -> bool {
    !value.is_nan() && value >= int_to_f64(i64::MIN) && value < -int_to_f64(i64::MIN)
}

/// C's `(int)` conversion of a double the caller has bounded inside `int`.
pub(crate) fn truncate_to_i32(value: f64) -> i32 {
    debug_assert!(fits_in_i32(value), "{value} does not fit an int");
    // Intended loss, as C's `(int)` cast truncates towards zero.
    value as i32
}

/// C's `(int64)` conversion of a double the caller has bounded inside `int64`.
pub(crate) fn truncate_to_i64(value: f64) -> i64 {
    debug_assert!(fits_in_i64(value), "{value} does not fit an int64");
    // Intended loss, as C's `(int64)` cast truncates towards zero.
    value as i64
}

/// C's conversion of an integer operand to `double`.
pub(crate) fn int_to_f64(value: i64) -> f64 {
    // Intended loss, as C rounds an `int64` beyond 2^53 to the nearest double.
    value as f64
}

/// `trunc`, dropping the fraction towards zero.
pub(crate) fn trunc(value: f64) -> f64 {
    let bits = value.to_bits();
    let exponent = i32::try_from((bits >> 52) & 0x7ff).expect("an 11-bit exponent") - 1023;
    match exponent {
        ..=-1 => f64::from_bits(bits & 1 << 63),
        0..=51 => f64::from_bits(bits & !((1 << (52 - exponent)) - 1)),
        _ => value,
    }
}

/// `floor`, the greatest integer not above the value.
pub(crate) fn floor(value: f64) -> f64 {
    let whole = trunc(value);
    if whole > value { whole - 1.0 } else { whole }
}

/// `ceil`, the least integer not below the value.
pub(crate) fn ceil(value: f64) -> f64 {
    let whole = trunc(value);
    if whole < value { whole + 1.0 } else { whole }
}

/// `sqrt` of a double not below zero, correctly rounded as IEEE 754 requires.
pub(crate) fn sqrt(value: f64) -> f64 {
    debug_assert!(value >= 0.0 || value.is_nan(), "{value} is below zero");
    if value == 0.0 || !value.is_finite() {
        return value;
    }
    let bits = value.to_bits();
    let biased = i32::try_from(bits >> 52).expect("a positive double's exponent has 11 bits");
    let fraction = bits & ((1 << 52) - 1);
    // `value` is `significand * 2^power`.
    let (significand, power) = if biased == 0 {
        (fraction, -1074)
    } else {
        (fraction | 1 << 52, biased - 1075)
    };
    // A radicand of 109 or 110 bits over an even power has a root of 55 bits, two more than a
    // double keeps.
    let length = i32::try_from(u64::BITS - significand.leading_zeros()).expect("at most 64");
    let shift = 110 - length - (power - 110 + length).rem_euclid(2);
    let radicand = u128::from(significand) << shift;
    let root = radicand.isqrt();
    // An inexact root sets its lowest bit, below the rounding bit, so the conversion rounds as
    // it would the exact root.
    let marked = root | u128::from(root * root != radicand);
    let half_power = (power - shift) / 2;
    let scale = f64::from_bits(u64::try_from(half_power + 1023).expect("a normal power") << 52);
    // Intended loss, rounding the 55 bits to the 53 a double keeps.
    (marked as f64) * scale
}
