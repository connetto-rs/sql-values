#![no_main]

use libfuzzer_sys::fuzz_target;
use sql_values::postgres::PgFloat4;

/// `float4out`'s text reads back to the same float, bit for bit apart from `NaN`'s payload.
fn assert_round_trips(value: f32) {
    let printed = PgFloat4::from(value).to_string();
    let read = PgFloat4::parse(&printed)
        .unwrap_or_else(|error| panic!("{value:?} printed {printed:?}: {error}"))
        .value();
    if value.is_nan() {
        assert!(read.is_nan(), "{value:?} printed {printed:?}");
    } else {
        assert_eq!(read.to_bits(), value.to_bits(), "{value:?} printed {printed:?}");
    }
}

fuzz_target!(|data: &[u8]| {
    if let Ok(bytes) = <[u8; 4]>::try_from(data) {
        assert_round_trips(f32::from_bits(u32::from_le_bytes(bytes)));
    }
    let Ok(text) = core::str::from_utf8(data) else {
        return;
    };
    if let Ok(value) = PgFloat4::parse(text) {
        assert_round_trips(value.value());
    }
});
