#![no_std]
#![doc = include_str!("../README.md")]

extern crate alloc;

pub mod postgres;

use alloc::vec::Vec;

/// Parse `t`, `f`, `1`, or `0` as a boolean.
///
/// ```
/// assert_eq!(sql_values::parse_bool("0"), Some(false));
/// ```
pub fn parse_bool(text: &str) -> Option<bool> {
    match text {
        "t" | "1" => Some(true),
        "f" | "0" => Some(false),
        _ => None,
    }
}

/// Parse PostgreSQL `\x`-prefixed bytea hex with no intermediate allocation.
///
/// ```
/// assert_eq!(sql_values::parse_pg_bytea_hex(r"\x4869"), Some(vec![0x48, 0x69]));
/// ```
pub fn parse_pg_bytea_hex(text: &str) -> Option<Vec<u8>> {
    decode_hex(text.strip_prefix(r"\x")?.as_bytes()).ok()
}

/// Why strict hexadecimal decoding fails.
///
/// ```
/// use sql_values::{HexError, decode_hex};
///
/// assert_eq!(decode_hex(b"+1"), Err(HexError::InvalidDigit(b'+')));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
pub enum HexError {
    /// Hex digits that end on half a byte.
    #[error("invalid hexadecimal data: odd number of digits")]
    OddDigitCount,
    /// The first byte that is not an ASCII hex digit.
    #[error("invalid hexadecimal digit: \"{}\"", char::from(*.0))]
    InvalidDigit(u8),
}

/// Decode prefixless ASCII hex without whitespace or signs.
///
/// ```
/// assert_eq!(sql_values::decode_hex(b"AbCd"), Ok(vec![0xab, 0xcd]));
/// ```
///
/// # Errors
/// Returns the first invalid digit or an odd digit count.
pub fn decode_hex(digits: &[u8]) -> Result<Vec<u8>, HexError> {
    let mut output = Vec::with_capacity(digits.len() / 2);
    decode_hex_into(digits, &mut output)?;
    Ok(output)
}

/// Append strict prefixless hex bytes, preserving the output's contents on error.
///
/// ```
/// let mut output = vec![0x12];
/// sql_values::decode_hex_into(b"AbCd", &mut output).unwrap();
/// assert_eq!(output, [0x12, 0xab, 0xcd]);
/// ```
///
/// # Errors
/// Returns the first invalid digit or an odd digit count.
pub fn decode_hex_into(digits: &[u8], output: &mut Vec<u8>) -> Result<(), HexError> {
    let original_length = output.len();
    let mut remaining = digits.iter().copied();
    while let Some(high) = remaining.next() {
        let decoded = hex_digit(high)
            .ok_or(HexError::InvalidDigit(high))
            .and_then(|high| {
                let low = remaining.next().ok_or(HexError::OddDigitCount)?;
                let low = hex_digit(low).ok_or(HexError::InvalidDigit(low))?;
                Ok((high << 4) | low)
            });
        match decoded {
            Ok(byte) => output.push(byte),
            Err(error) => {
                output.truncate(original_length);
                return Err(error);
            }
        }
    }
    Ok(())
}

/// Parse integer text with an optional leading sign.
///
/// ```
/// assert_eq!(sql_values::parse_i64("-42"), Some(-42));
/// ```
pub fn parse_i64(text: &str) -> Option<i64> {
    text.parse::<i64>().ok()
}

/// Parse a 64-bit float, including PostgreSQL infinity and `NaN` spellings.
///
/// ```
/// assert_eq!(sql_values::parse_f64("Infinity"), Some(f64::INFINITY));
/// ```
pub fn parse_f64(text: &str) -> Option<f64> {
    match text {
        "Infinity" => Some(f64::INFINITY),
        "-Infinity" => Some(f64::NEG_INFINITY),
        "NaN" => Some(f64::NAN),
        _ => text.parse::<f64>().ok(),
    }
}

/// Parse an arbitrary-precision decimal.
///
/// ```
/// let d = sql_values::parse_decimal("123.450").unwrap();
/// assert_eq!(d.to_string(), "123.450");
/// ```
#[cfg(feature = "decimal")]
pub fn parse_decimal(text: &str) -> Option<bigdecimal::BigDecimal> {
    use core::str::FromStr;
    bigdecimal::BigDecimal::from_str(text).ok()
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}
