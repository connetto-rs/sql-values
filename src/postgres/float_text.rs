//! `float4in` and `float8in`, `float4out` and `float8out` under the default `extra_float_digits`
//! of 1, and the `%.*g` text `float4_numeric` and `float8_numeric` read.

use core::fmt;

use super::{cast::is_pg_space, float::Binary, interval::strto, numeric::PgNumeric};

/// Why `float4in` or `float8in` refuses a text.
pub(super) enum InputError<'a> {
    Syntax,
    /// A number beyond the finite values, or a nonzero one that rounds to zero, as written.
    OutOfRange(&'a str),
}

/// `float4in` or `float8in` by `F`, C's `strtof` or `strtod` between blanks, as a double on the
/// grid of `F`.
pub(super) fn read<F: Binary>(text: &str) -> Result<f64, InputError<'_>> {
    let bytes = text.as_bytes();
    let start = bytes.iter().take_while(|&&byte| is_pg_space(byte)).count();
    let sign = usize::from(bytes.get(start) == Some(&b'+'));
    if sign == 1 && bytes.get(start + 1) == Some(&b'-') {
        return Err(InputError::Syntax);
    }
    let (value, end, out_of_range) = strto::<F>(bytes, start + sign).ok_or(InputError::Syntax)?;
    if out_of_range && (value == 0.0 || value.is_infinite()) {
        return Err(InputError::OutOfRange(&text[start..end]));
    }
    if !bytes[end..].iter().all(|&byte| is_pg_space(byte)) {
        return Err(InputError::Syntax);
    }
    Ok(value)
}

/// The text `float4out` or `float8out` prints, the shortest that reads back to the same value,
/// in fixed notation for decimal exponents from -4 below [`Binary::DIG`] and in exponential
/// notation otherwise.
pub(super) fn write_shortest<F: Binary>(f: &mut fmt::Formatter<'_>, value: F) -> fmt::Result {
    let wide = value.widen();
    if wide.is_nan() {
        return f.write_str("NaN");
    }
    if wide.is_sign_negative() {
        f.write_str("-")?;
    }
    if wide.is_infinite() {
        return f.write_str("Infinity");
    }
    if wide == 0.0 {
        return f.write_str("0");
    }
    let (digits, last_power) = shortest(value.abs());
    let mut text = StackText::default();
    fmt::Write::write_fmt(&mut text, format_args!("{digits}"))?;
    let length = i32::try_from(text.length).expect("a u64 has at most 20 digits");
    write_decimal(f, text.as_str(), last_power + length - 1, F::DIG)
}

/// `float4_numeric` or `float8_numeric`, the value rounded to [`Binary::DIG`] significant digits
/// with ties to even, as `%.*g` prints it.
pub(super) fn to_numeric<F: Binary>(value: F) -> PgNumeric {
    let wide = value.widen();
    if wide.is_nan() {
        return PgNumeric::NAN;
    }
    if wide.is_infinite() {
        return if wide < 0.0 {
            PgNumeric::NEG_INFINITY
        } else {
            PgNumeric::INFINITY
        };
    }
    if wide == 0.0 {
        return PgNumeric::from(0_i64);
    }
    let (mut digits, mut last_power) = decimal(value.abs(), Some(F::DIG));
    while digits.is_multiple_of(10) {
        digits /= 10;
        last_power += 1;
    }
    let magnitude = i64::try_from(digits).expect("15 digits fit an i64");
    let signed = if wide < 0.0 { -magnitude } else { magnitude };
    PgNumeric::from_scaled_i64(signed, -i64::from(last_power))
}

/// The decimal Ryu prints for a positive finite nonzero `value`, as digits and the power of ten
/// of the last. PostgreSQL's Ryu takes the fewest digits strictly between the midpoints to the
/// neighbouring values, never a midpoint itself, and among those the one nearest `value` (ties to
/// even). The fewest digits never end in a zero, which a shorter spelling would drop.
fn shortest<F: Binary>(value: F) -> (u64, i32) {
    // Rust's shortest form also accepts a midpoint, so no spelling with fewer digits exists.
    let fewest = decimal(value, None).0.ilog10() + 1;
    let found = (fewest..=F::DIGITS).find_map(|count| {
        let nearest = decimal(value, Some(count));
        [nearest, next(nearest, count), previous(nearest, count)]
            .into_iter()
            .find(|&candidate| strictly_between_midpoints(value, candidate))
    });
    found.expect("the most digits always fit strictly between the midpoints")
}

/// `value` as Rust spells it in exponential notation, the shortest form that reads back when
/// `count` is `None`, else rounded to `count` significant digits with ties to even, as digits
/// and the power of ten of the last.
fn decimal<F: Binary>(value: F, count: Option<u32>) -> (u64, i32) {
    let mut text = StackText::default();
    let written = match count {
        Some(count) => {
            let fraction = usize::try_from(count - 1).expect("at most 16 fraction digits");
            fmt::Write::write_fmt(&mut text, format_args!("{value:.fraction$e}"))
        }
        None => fmt::Write::write_fmt(&mut text, format_args!("{value:e}")),
    };
    written.expect("an exponential form fits 32 bytes");
    let (significand, exponent) = text
        .as_str()
        .split_once('e')
        .expect("an exponent is written");
    let exponent: i32 = exponent.parse().expect("the exponent is an integer");
    let (mut digits, mut fraction_digits) = (0_u64, 0);
    for (index, digit) in significand.bytes().filter(u8::is_ascii_digit).enumerate() {
        digits = digits * 10 + u64::from(digit - b'0');
        fraction_digits = index;
    }
    let fraction_digits = i32::try_from(fraction_digits).expect("at most 16 fraction digits");
    (digits, exponent - fraction_digits)
}

/// The `count`-digit decimal one unit above `(digits, last_power)`.
fn next((digits, last_power): (u64, i32), count: u32) -> (u64, i32) {
    if digits + 1 == 10_u64.pow(count) {
        (10_u64.pow(count - 1), last_power + 1)
    } else {
        (digits + 1, last_power)
    }
}

/// The `count`-digit decimal one unit below `(digits, last_power)`.
fn previous((digits, last_power): (u64, i32), count: u32) -> (u64, i32) {
    if digits == 10_u64.pow(count - 1) {
        (10_u64.pow(count) - 1, last_power - 1)
    } else {
        (digits - 1, last_power)
    }
}

/// Whether the decimal reads back to `value` without lying on a midpoint to a neighbour.
fn strictly_between_midpoints<F: Binary>(value: F, (digits, last_power): (u64, i32)) -> bool {
    let mut text = StackText::default();
    fmt::Write::write_fmt(&mut text, format_args!("{digits}e{last_power}"))
        .expect("a decimal of at most 17 digits fits 32 bytes");
    let reads_back = text.as_str().parse::<F>().ok().map(F::to_bits) == Some(value.to_bits());
    let bits = value.to_bits();
    let fraction = bits & ((1 << F::FRACTION_BITS) - 1);
    let biased = bits >> F::FRACTION_BITS;
    // `value` is `significand * 2^power`, and a midpoint is an odd multiple of a lower power.
    let (significand, power) = if biased == 0 {
        (fraction, F::lowest_power())
    } else {
        let biased = i32::try_from(biased).expect("a positive value's exponent bits");
        (
            fraction | 1 << F::FRACTION_BITS,
            biased + F::lowest_power() - 1,
        )
    };
    let above = (2 * significand + 1, power - 1);
    // The gap below a power of two is half the gap above it.
    let below = if fraction == 0 && biased > 1 {
        (4 * significand - 1, power - 2)
    } else {
        (2 * significand - 1, power - 1)
    };
    reads_back
        && !equals_dyadic((digits, last_power), above)
        && !equals_dyadic((digits, last_power), below)
}

/// Whether `digits * 10^last_power` equals `odd * 2^power`, comparing the parts of each that
/// are prime to ten and their powers of two and of five.
fn equals_dyadic((digits, last_power): (u64, i32), (odd, power): (u64, i32)) -> bool {
    let (digits, twos, digit_fives) = split_two_five(digits);
    let (odd, _, odd_fives) = split_two_five(odd);
    digits == odd && twos + last_power == power && digit_fives + last_power == odd_fives
}

/// `value` as `rest * 2^twos * 5^fives` with `rest` prime to ten.
fn split_two_five(mut value: u64) -> (u64, i32, i32) {
    let (mut twos, mut fives) = (0, 0);
    while value.is_multiple_of(2) {
        value /= 2;
        twos += 1;
    }
    while value.is_multiple_of(5) {
        value /= 5;
        fives += 1;
    }
    (value, twos, fives)
}

/// ASCII text of at most 32 bytes, room for any decimal this module writes.
#[derive(Default)]
struct StackText {
    bytes: [u8; 32],
    length: usize,
}

impl StackText {
    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.length]).expect("only ASCII is written")
    }
}

impl fmt::Write for StackText {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let end = self.length + text.len();
        let slot = self.bytes.get_mut(self.length..end).ok_or(fmt::Error)?;
        slot.copy_from_slice(text.as_bytes());
        self.length = end;
        Ok(())
    }
}

/// `to_chars`, `digits` with the first at power `exponent` of ten, in fixed notation for
/// exponents from -4 below `fixed_below` as `printf` chooses, else as `d.ddde±XX`.
fn write_decimal(
    f: &mut fmt::Formatter<'_>,
    digits: &str,
    exponent: i32,
    fixed_below: u32,
) -> fmt::Result {
    let length = i32::try_from(digits.len()).expect("at most 17 digits");
    let fixed_below = i32::try_from(fixed_below).expect("a digit count");
    if !(-4..fixed_below).contains(&exponent) {
        let (first, rest) = digits.split_at(1);
        f.write_str(first)?;
        if !rest.is_empty() {
            write!(f, ".{rest}")?;
        }
        let sign = if exponent < 0 { '-' } else { '+' };
        return write!(f, "e{sign}{:02}", exponent.unsigned_abs());
    }
    if exponent < 0 {
        f.write_str("0.")?;
        for _ in 0..(-exponent - 1) {
            f.write_str("0")?;
        }
        return f.write_str(digits);
    }
    if exponent >= length - 1 {
        f.write_str(digits)?;
        for _ in 0..(exponent - length + 1) {
            f.write_str("0")?;
        }
        return Ok(());
    }
    let point = usize::try_from(exponent + 1).expect("the exponent is nonnegative here");
    let (whole, fraction) = digits.split_at(point);
    write!(f, "{whole}.{fraction}")
}
