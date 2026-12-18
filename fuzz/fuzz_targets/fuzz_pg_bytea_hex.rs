#![no_main]

use libfuzzer_sys::fuzz_target;
use sql_values::{HexError, decode_hex, decode_hex_into, parse_pg_bytea_hex};

/// Decode through `u8::from_str_radix`, independently of the crate's nibble table.
fn reference(text: &str) -> Option<Vec<u8>> {
    let hex = text.strip_prefix(r"\x")?;
    if !hex.len().is_multiple_of(2) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
        .collect()
}

fuzz_target!(|data: &[u8]| {
    let expected_error = data
        .iter()
        .find(|byte| !byte.is_ascii_hexdigit())
        .map(|&byte| HexError::InvalidDigit(byte))
        .or_else(|| (!data.len().is_multiple_of(2)).then_some(HexError::OddDigitCount));
    let decoded = decode_hex(data);
    assert_eq!(decoded.as_ref().err().copied(), expected_error);
    let mut output = vec![0x12, 0x34];
    let appended = decode_hex_into(data, &mut output);
    assert_eq!(appended.as_ref().err().copied(), expected_error);
    match decoded {
        Ok(bytes) => {
            assert_eq!(&output[..2], &[0x12, 0x34]);
            assert_eq!(&output[2..], bytes);
            let text = core::str::from_utf8(data).unwrap();
            assert_eq!(Some(bytes), reference(&format!(r"\x{text}")));
        }
        Err(_) => assert_eq!(output, [0x12, 0x34]),
    }
    let Ok(text) = core::str::from_utf8(data) else {
        return;
    };
    let parsed = parse_pg_bytea_hex(text);
    assert_eq!(parsed, reference(text), "{text:?}");
    let Some(bytes) = parsed else {
        return;
    };
    let lower: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    for spelling in [
        format!(r"\x{lower}"),
        format!(r"\x{}", lower.to_uppercase()),
    ] {
        assert_eq!(
            parse_pg_bytea_hex(&spelling).as_ref(),
            Some(&bytes),
            "{text:?} as {spelling:?}"
        );
    }
});
