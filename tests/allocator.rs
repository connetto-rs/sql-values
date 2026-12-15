use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};

use sql_values::{
    parse_bool, parse_pg_bytea_hex,
    postgres::{
        PgBpchar, PgByteaColumn, PgBytes, PgColumnRef, PgTextColumn, PgTexts, PgValueRef,
        parse_date, parse_time, parse_timestamp, parse_timestamp_tz,
    },
};

// This binary runs one test, so the counter needs atomicity without cross-thread ordering.
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);

struct CountingAlloc;

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        // SAFETY: forwarding unchanged layout to the system allocator.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: forwarding unchanged ptr and layout to the system allocator.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

fn reset() {
    ALLOC_COUNT.store(0, Ordering::Relaxed);
}

fn alloc_count() -> usize {
    ALLOC_COUNT.load(Ordering::Relaxed)
}

#[test]
fn allocation_contract() {
    let timestamps = [
        "2026-01-01 00:00:00",
        "2026-01-01T00:00:00",
        "2026-01-01 00:00:00.5",
        "2026-01-01T00:00:00.5",
    ];
    for &s in &timestamps {
        reset();
        let _ = black_box(parse_timestamp(black_box(s)));
        let n = alloc_count();
        assert_eq!(n, 0, "parse_timestamp({s:?}) allocated {n}");
    }

    let timestamps_tz = [
        "2026-01-01 00:00:00+00",
        "2026-01-01 00:00:00+00:00",
        "2026-01-01 00:00:00+0000",
        "2026-01-01 00:00:00Z",
        "2026-01-01T00:00:00Z",
        "2026-01-01T00:00:00+00:00",
        "2025-12-31 22:00:00-02",
        "2026-01-01 02:30:00+02:30",
        "2026-01-01 00:00:00.5+00",
        "2026-01-01T00:00:00.5Z",
        "1900-01-01 00:19:32+00:19:32",
        "10000-01-01 00:00:00+00",
        "0001-12-31 23:30:00+00 BC",
    ];
    for &s in &timestamps_tz {
        reset();
        let _ = black_box(parse_timestamp_tz(black_box(s)));
        let n = alloc_count();
        assert_eq!(n, 0, "parse_timestamp_tz({s:?}) allocated {n}");
    }

    let dates = ["2026-01-01"];
    for &s in &dates {
        reset();
        let _ = black_box(parse_date(black_box(s)));
        let n = alloc_count();
        assert_eq!(n, 0, "parse_date({s:?}) allocated {n}");
    }

    let times = ["00:00:00", "12:34:56.789"];
    for &s in &times {
        reset();
        let _ = black_box(parse_time(black_box(s)));
        let n = alloc_count();
        assert_eq!(n, 0, "parse_time({s:?}) allocated {n}");
    }

    let bools = ["t", "f", "1", "0"];
    for &s in &bools {
        reset();
        let _ = black_box(parse_bool(black_box(s)));
        let n = alloc_count();
        assert_eq!(n, 0, "parse_bool({s:?}) allocated {n}");
    }

    reset();
    let empty = black_box(parse_pg_bytea_hex(black_box(r"\x")));
    let n = alloc_count();
    assert_eq!(empty, Some(vec![]), "empty bytea wrong value");
    assert_eq!(n, 0, "empty bytea allocated {n}");

    for text in ["2.5", "-2.5", "9223372036854775807.5", "-Infinity", "NaN"] {
        let numeric = sql_values::postgres::PgNumeric::parse(text).expect("numeric parses");
        reset();
        black_box(black_box(&numeric).to_i64_rounded());
        black_box(black_box(&numeric).cmp_integer(black_box(i64::MAX)));
        let allocations = alloc_count();
        assert_eq!(
            allocations, 0,
            "numeric integer queries allocated for {text}"
        );
    }

    let mut names = PgTextColumn::new();
    let mut blobs = PgByteaColumn::new();
    for row in ["ada", "é", "bob"] {
        names.push(row).expect("row fits");
        blobs.push(row.as_bytes()).expect("row fits");
    }
    let integers = [1_i64, 2, 3];
    let values = [
        PgValueRef::Bpchar(PgBpchar::new("x ")),
        PgValueRef::Bpchar(PgBpchar::new("y ".to_owned())),
        PgValueRef::Integer(4),
    ];
    reset();
    let texts = black_box(PgTexts::new(black_box("adaébob"), black_box(&[0, 3, 5, 8])))
        .expect("offsets lay out rows");
    let bytes = black_box(PgBytes::new(black_box(b"\x00\xff"), black_box(&[0, 1, 2])))
        .expect("offsets lay out rows");
    for column in [
        PgColumnRef::Text(texts),
        PgColumnRef::Bpchar(names.as_texts()),
        PgColumnRef::Bytea(bytes),
        PgColumnRef::Bytea(blobs.as_bytes()),
        PgColumnRef::Integer(&integers),
        PgColumnRef::Values(&values),
    ] {
        for index in 0..black_box(column).len() {
            black_box(column.get(index));
        }
        black_box(column.iter().count());
    }
    black_box(texts.iter().count());
    black_box(bytes.iter().count());
    let n = alloc_count();
    assert_eq!(n, 0, "building and reading column views allocated {n}");

    names.clear();
    blobs.clear();
    reset();
    for row in ["ada", "é"] {
        names.push(black_box(row)).expect("row fits");
        blobs.push(black_box(row.as_bytes())).expect("row fits");
    }
    let n = alloc_count();
    assert_eq!(
        n, 0,
        "refilling cleared columns within their capacity allocated {n}"
    );

    let nonempty: &[&str] = &[r"\x00", r"\x0001ff", r"\xABCDEF"];
    for &s in nonempty {
        reset();
        let result = black_box(parse_pg_bytea_hex(black_box(s)));
        let n = alloc_count();
        assert!(result.is_some(), "parse_pg_bytea_hex({s:?}) returned None");
        assert_eq!(n, 1, "parse_pg_bytea_hex({s:?}) allocated {n}");
    }
}
