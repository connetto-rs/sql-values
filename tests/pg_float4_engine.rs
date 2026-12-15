//! `real` read as `float4in` reads it, printed as `float4out` prints it, ordered as
//! `float4_cmp_internal` and `float48lt` order it, and converted as the casts between `real` and
//! the integers, `numeric` and `double precision` convert it, every answer and every refusal's
//! message measured on PostgreSQL 18.

#[path = "support/answers.rs"]
mod answers;
#[path = "support/containers.rs"]
mod containers;
#[path = "support/exit_slot.rs"]
mod exit_slot;
#[path = "support/postgres.rs"]
mod postgres;

use core::hash::BuildHasher;
use std::hash::RandomState;

use answers::{Answer, compare, quoted};
use sql_values::postgres::{Float4Error, IntegerType, PgFloat4, PgFloat8, PgNumeric, PgValue};

static PG18: postgres::Slot = exit_slot::ExitSlot::new();

const PG18_TAG: &str = "18.6";

/// Spellings across both notations, both output forms and the boundary between them, the
/// subnormal and overflow edges with their rounding ties, every special value, hexadecimal and
/// the refusals.
const INPUTS: &[&str] = &[
    "0",
    "-0",
    "+0.0",
    "1",
    "-1.5",
    "  3.25  ",
    "\t4\n",
    "0.1",
    "0.3",
    ".5",
    "5.",
    "1e10",
    "1E-10",
    "0.0001",
    "0.00001",
    "0.000123",
    "123456",
    "999999",
    "999999.9",
    "1234567",
    "1e6",
    "16777216",
    "16777217",
    "16777219",
    "3.14159265358979",
    "1e38",
    "3.4028235e38",
    "3.40282356e38",
    "3.40282357e38",
    "3.4028236e38",
    "1e39",
    "-1e39",
    "1e300",
    "1.17549435e-38",
    "1.1754942e-38",
    "1e-40",
    "1.4e-45",
    "1e-45",
    "7.1e-46",
    "7e-46",
    "1e-46",
    "-1e-46",
    "1e-300",
    "0e-400",
    "NaN",
    "nan",
    "-nan",
    "Infinity",
    "-Infinity",
    "+Infinity",
    "inf",
    "-INF",
    "infin",
    "0x1p3",
    "0x1.8p1",
    "-0x10",
    "0x",
    "0x1p99999",
    "0x1p-149",
    "0x1p-150",
    "0x1.000002p-150",
    "0x1.8p-150",
    "0x1.fffffcp-127",
    "0x1.fffffep-127",
    "0x1.fffffep127",
    "0x1.ffffffp127",
    "0x1.fffffefffp127",
    "0x1p128",
    "0x1.000001p0",
    "0x1.0000010000001p0",
    "0x1.000003p0",
    "0x1p-2000",
    "+5",
    "+-5",
    "--5",
    "",
    "   ",
    "abc",
    "1.2.3",
    "1e",
    "1_000",
    "1 2",
];

/// The crate's answer in PostgreSQL's words, the syntax refusal naming the input as PostgreSQL's
/// message does.
fn crate_answer(input: &str) -> Answer {
    let read = PgFloat4::parse(input);
    if let Err(error @ Float4Error::InvalidInputSyntax) = &read {
        return Answer::Error(format!("{error}: \"{input}\""), Some(error.sqlstate()));
    }
    Answer::of(read)
}

#[test]
fn float4_reads_and_prints_as_postgresql_does() {
    let mut conn = answers::connect(&PG18, PG18_TAG);
    let cases = INPUTS
        .iter()
        .map(|input| {
            let query = format!("SELECT ({}::float4)::text", quoted(input));
            (query, crate_answer(input))
        })
        .collect();
    compare(&mut conn, cases);
}

/// The floats PostgreSQL's own `float4` regression test prints.
const BITS: &[u32] = &[
    0x00000001, 0x00000002, 0x00000003, 0x00000010, 0x00000011, 0x00000100, 0x00000101, 0x00004000,
    0x00004001, 0x00080000, 0x00080001, 0x0053c4f4, 0x006c85c4, 0x0041ca76, 0x004b7678, 0x00000007,
    0x00424fe2, 0x007ffff0, 0x007ffff1, 0x007ffffe, 0x007fffff, 0x00000000, 0x00800000, 0x00800001,
    0x00800004, 0x00800005, 0x00800006, 0x008002f1, 0x008002f2, 0x008002f3, 0x00800e17, 0x00800e18,
    0x00800e19, 0x01000001, 0x01102843, 0x01a52c98, 0x0219c229, 0x02e4464d, 0x037343c1, 0x03a91b36,
    0x047ada65, 0x0496fe87, 0x0550844f, 0x05999da3, 0x060ea5e2, 0x06e63c45, 0x07f1e548, 0x0fc5282b,
    0x1f850283, 0x2874a9d6, 0x3356bf94, 0x3356bf95, 0x3356bf96, 0x33d6bf94, 0x33d6bf95, 0x33d6bf96,
    0x34a10faf, 0x34a10fb0, 0x34a10fb1, 0x350637bc, 0x350637bd, 0x350637be, 0x35719786, 0x35719787,
    0x35719788, 0x358637bc, 0x358637bd, 0x358637be, 0x36a7c5ab, 0x36a7c5ac, 0x36a7c5ad, 0x3727c5ab,
    0x3727c5ac, 0x3727c5ad, 0x38d1b714, 0x38d1b715, 0x38d1b716, 0x38d1b717, 0x38d1b718, 0x38d1b719,
    0x38d1b71a, 0x38d1b71b, 0x38d1b71c, 0x38d1b71d, 0x38dffffe, 0x38dfffff, 0x38e00000, 0x38efffff,
    0x38f00000, 0x38f00001, 0x3a83126e, 0x3a83126f, 0x3a831270, 0x3c23d709, 0x3c23d70a, 0x3c23d70b,
    0x3dcccccc, 0x3dcccccd, 0x3dccccce, 0x3dcccd6f, 0x3dcccd70, 0x3dcccd71, 0x3effffff, 0x3f000000,
    0x3f000001, 0x3f333332, 0x3f333333, 0x3f333334, 0x3f666665, 0x3f666666, 0x3f666667, 0x3f7d70a3,
    0x3f7d70a4, 0x3f7d70a5, 0x3f7fbe76, 0x3f7fbe77, 0x3f7fbe78, 0x3f7ff971, 0x3f7ff972, 0x3f7ff973,
    0x3f7fff57, 0x3f7fff58, 0x3f7fff59, 0x3f7fffee, 0x3f7fffef, 0x3f7ffff0, 0x3f7ffff1, 0x3f7ffff2,
    0x3f7ffff3, 0x3f7ffff4, 0x3f7ffff5, 0x3f7ffff6, 0x3f7ffff7, 0x3f7ffff8, 0x3f7ffff9, 0x3f7ffffa,
    0x3f7ffffb, 0x3f7ffffc, 0x3f7ffffd, 0x3f7ffffe, 0x3f7fffff, 0x3f800000, 0x3f800001, 0x3f800002,
    0x3f800003, 0x3f800004, 0x3f800005, 0x3f800006, 0x3f800007, 0x3f800008, 0x3f800009, 0x3f80000f,
    0x3f800010, 0x3f800011, 0x3f800012, 0x3f800013, 0x3f800014, 0x3f800017, 0x3f800018, 0x3f800019,
    0x3f80001a, 0x3f80001b, 0x3f80001c, 0x3f800029, 0x3f80002a, 0x3f80002b, 0x3f800053, 0x3f800054,
    0x3f800055, 0x3f800346, 0x3f800347, 0x3f800348, 0x3f8020c4, 0x3f8020c5, 0x3f8020c6, 0x3f8147ad,
    0x3f8147ae, 0x3f8147af, 0x3f8ccccc, 0x3f8ccccd, 0x3f8cccce, 0x3fc90fdb, 0x402df854, 0x40490fdb,
    0x409fffff, 0x40a00000, 0x40a00001, 0x40afffff, 0x40b00000, 0x40b00001, 0x411fffff, 0x41200000,
    0x41200001, 0x42c7ffff, 0x42c80000, 0x42c80001, 0x4479ffff, 0x447a0000, 0x447a0001, 0x461c3fff,
    0x461c4000, 0x461c4001, 0x47c34fff, 0x47c35000, 0x47c35001, 0x497423ff, 0x49742400, 0x49742401,
    0x4b18967f, 0x4b189680, 0x4b189681, 0x4cbebc1f, 0x4cbebc20, 0x4cbebc21, 0x4e6e6b27, 0x4e6e6b28,
    0x4e6e6b29, 0x501502f8, 0x501502f9, 0x501502fa, 0x51ba43b6, 0x51ba43b7, 0x51ba43b8, 0x1f6c1e4a,
    0x59be6cea, 0x5d5ab6c4, 0x2cc4a9bd, 0x15ae43fd, 0x2cf757ca, 0x665ba998, 0x743c3324, 0x47f1205a,
    0x4640e6ae, 0x449a5225, 0x42f6e9d5, 0x414587dd, 0x3f9e064b, 0x4c000004, 0x50061c46, 0x510006a8,
    0x48951f84, 0x45fd1840, 0x39800000, 0x3b200000, 0x3b900000, 0x3bd00000, 0x63800000, 0x4b000000,
    0x4b800000, 0x4c000001, 0x4c800b0d, 0x00d24584, 0x00d90b88, 0x45803f34, 0x4f9f24f7, 0x3a8722c3,
    0x5c800041, 0x15ae43fd, 0x5d4cccfb, 0x4c800001, 0x57800ed8, 0x5f000000, 0x700000f0, 0x5f23e9ac,
    0x5e9502f9, 0x5e8012b1, 0x3c000028, 0x60cde861, 0x03aa2a50, 0x43480000, 0x4c000000, 0x7f7fffff,
    0x80000001, 0xff7fffff,
];

/// `bits` as a hexadecimal `strtof` reads exactly, so PostgreSQL holds the very same float.
fn hex_spelling(bits: u32) -> String {
    let sign = if bits >> 31 == 1 { "-" } else { "" };
    let exponent = (bits >> 23) & 0xff;
    let fraction = (bits & ((1 << 23) - 1)) << 1;
    if exponent == 0 {
        format!("{sign}0x0.{fraction:06x}p-126")
    } else {
        format!("{sign}0x1.{fraction:06x}p{}", i64::from(exponent) - 127)
    }
}

/// PostgreSQL's spelling of each float against the crate's, every one handed over in a
/// hexadecimal spelling `strtof` reads exactly.
fn compare_floats(floats: impl Iterator<Item = u32>) {
    let mut conn = answers::connect(&PG18, PG18_TAG);
    let cases = floats
        .map(|bits| {
            let spelling = hex_spelling(bits);
            let read = PgFloat4::parse(&spelling).unwrap().value().to_bits();
            assert_eq!(read, bits, "{spelling} reads back to {bits:#010x}");
            let query = format!("SELECT ({}::float4)::text", quoted(&spelling));
            let printed = PgFloat4::from(f32::from_bits(bits)).to_string();
            (query, Answer::Value(printed))
        })
        .collect();
    compare(&mut conn, cases);
}

#[test]
fn float4_prints_postgresql_regression_floats_as_postgresql_does() {
    compare_floats(BITS.iter().copied());
}

/// Finite floats spread over every exponent, the floats beside each power of ten, where a
/// midpoint is most often the shortest spelling, and every power of two.
#[test]
fn float4_prints_spread_floats_as_postgresql_does() {
    let random = random_floats().take(8000);
    let near_powers = (-45..=38).flat_map(|exponent| {
        let power = format!("1e{exponent}").parse::<f32>().unwrap().to_bits();
        [power - 1, power, power + 1]
    });
    let powers_of_two = (-149..=127).map(|exponent: i32| {
        if exponent < -126 {
            1 << (exponent + 149)
        } else {
            u32::try_from(exponent + 127).unwrap() << 23
        }
    });
    compare_floats(random.chain(near_powers).chain(powers_of_two));
}

/// Finite floats from a fixed xorshift sequence, every bit pattern but the infinities' and the
/// `NaN`s' equally likely.
fn random_floats() -> impl Iterator<Item = u32> {
    let mut state = 0x9e37_79b9_u32;
    core::iter::from_fn(move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        Some(state)
    })
    .filter(|&bits| (bits >> 23) & 0xff != 0xff)
}

/// Each `real` against each `real` and each `double precision`, as `<` and `=` order them, and
/// equal pairs hash alike.
#[test]
fn float4_orders_as_postgresql_does_against_both_float_types() {
    let reals = [
        "-Infinity",
        "-3.4028235e38",
        "-1",
        "-0",
        "0",
        "1.4e-45",
        "0.1",
        "1",
        "16777217",
        "3.4028235e38",
        "Infinity",
        "NaN",
    ];
    let doubles = [
        "-Infinity",
        "-1",
        "-0",
        "4.9e-324",
        "1.401298464324817e-45",
        "0.1",
        "0.10000000149011612",
        "1",
        "16777217",
        "3.4028234663852886e38",
        "1e300",
        "Infinity",
        "NaN",
    ];
    let real = |text: &str| {
        (
            format!("{}::float4", quoted(text)),
            PgValue::Float4(PgFloat4::parse(text).unwrap()),
        )
    };
    let double = |text: &str| {
        (
            format!("{}::float8", quoted(text)),
            PgValue::Float8(PgFloat8::parse(text).unwrap()),
        )
    };
    let lefts: Vec<_> = reals.iter().map(|text| real(text)).collect();
    let doubles: Vec<_> = doubles.iter().map(|text| double(text)).collect();
    let hasher = RandomState::new();
    let mut cases = Vec::new();
    for (left_sql, left) in &lefts {
        for (right_sql, right) in lefts.iter().chain(&doubles) {
            for (first_sql, first, second_sql, second) in [
                (left_sql, left, right_sql, right),
                (right_sql, right, left_sql, left),
            ] {
                let query = format!(
                    "SELECT ({first_sql} < {second_sql})::text || '|' || ({first_sql} = {second_sql})::text"
                );
                let answer = format!("{}|{}", first < second, first == second);
                cases.push((query, Answer::Value(answer)));
                if first == second {
                    assert_eq!(
                        hasher.hash_one(first),
                        hasher.hash_one(second),
                        "{first_sql} and {second_sql} are equal but hash apart"
                    );
                }
            }
        }
    }
    let mut conn = answers::connect(&PG18, PG18_TAG);
    compare(&mut conn, cases);
}

const OPERANDS: &[&str] = &[
    "0",
    "-0",
    "1",
    "-1",
    "0.1",
    "0.5",
    "-0.5",
    "1.5",
    "2.5",
    "-2.5",
    "3.5",
    "-1.7",
    "3.14159265",
    "1234567",
    "8388607.5",
    "16777217",
    "32767.5",
    "32768",
    "-32768.5",
    "-32769",
    "2147483520",
    "2147483648",
    "-2147483648",
    "-2147483904",
    "9.223372e18",
    "9.2233725e18",
    "-9.223372e18",
    "-9.2233725e18",
    "3.4028235e38",
    "-3.4028235e38",
    "1e-30",
    "1.17549435e-38",
    "1.4e-45",
    "Infinity",
    "-Infinity",
    "NaN",
];

/// The float PostgreSQL reads from `text`.
fn float4(text: &str) -> PgFloat4 {
    PgFloat4::parse(text).unwrap_or_else(|error| panic!("{text:?}: {error}"))
}

#[test]
fn float4_converts_to_numeric_integers_and_double_precision_as_postgresql_does() {
    let integers = [
        ("smallint", IntegerType::Smallint),
        ("integer", IntegerType::Integer),
        ("bigint", IntegerType::Bigint),
    ];
    let operands: Vec<String> = OPERANDS
        .iter()
        .map(|&text| text.to_owned())
        .chain(random_floats().take(4000).map(hex_spelling))
        .collect();
    let cases = operands
        .iter()
        .flat_map(|operand| {
            let value = float4(operand);
            let numeric = (
                format!("SELECT ({}::float4::numeric)::text", quoted(operand)),
                Answer::Value(value.to_numeric().to_string()),
            );
            let double = (
                format!("SELECT ({}::float4::float8)::text", quoted(operand)),
                Answer::Value(PgFloat8::from(value).to_string()),
            );
            let integers = integers.map(|(type_name, integer)| {
                let query = format!("SELECT ({}::float4::{type_name})::text", quoted(operand));
                (query, Answer::of(value.to_integer(integer)))
            });
            [numeric, double].into_iter().chain(integers)
        })
        .collect();
    let mut conn = answers::connect(&PG18, PG18_TAG);
    compare(&mut conn, cases);
}

const NUMERICS: &[&str] = &[
    "0",
    "-0.000",
    "0.1",
    "0.10000000149011612",
    "2.5",
    "-1.75",
    "16777217",
    "123456789012345678901234567890",
    "3.4028235e38",
    "3.40282356779733661637539395458142568447e38",
    "3.40282356779733661637539395458142568448e38",
    "1e39",
    "-1e39",
    "1.4e-45",
    "7.006492321624085354618647916449580656401e-46",
    "7.006492321624085354618647916449580656402e-46",
    "1e-46",
    "-1e-46",
    "NaN",
    "Infinity",
    "-Infinity",
];

const INTEGERS: &[i64] = &[
    0,
    -1,
    16_777_216,
    16_777_217,
    16_777_219,
    -16_777_217,
    2_147_483_647,
    -2_147_483_648,
    9_007_199_254_740_993,
    i64::MAX,
    i64::MIN,
];

/// The doubles beside the finite floats' edges, where `dtof` overflows, underflows or rounds to
/// the last float.
const DOUBLES: &[&str] = &[
    "0",
    "-0",
    "0.1",
    "1.0000000596046448",
    "1.0000001788139343",
    "3.4028234663852886e38",
    "3.4028235677973366e38",
    "3.402823567797337e38",
    "1e39",
    "-1e39",
    "1e300",
    "1.401298464324817e-45",
    "7.006492321624085e-46",
    "7.006492321624087e-46",
    "1e-46",
    "-1e-300",
    "4.9e-324",
    "Infinity",
    "-Infinity",
    "NaN",
];

#[test]
fn float4_converts_from_numeric_integers_and_double_precision_as_postgresql_does() {
    let numerics = NUMERICS.iter().map(|&text| {
        let numeric = PgNumeric::parse(text).unwrap();
        let query = format!("SELECT ({}::numeric::float4)::text", quoted(text));
        (query, Answer::of(PgFloat4::from_numeric(&numeric)))
    });
    let random_integers = random_floats()
        .take(1000)
        .map(|bits| i64::from(bits.cast_signed()) << (bits % 33));
    let integers = INTEGERS
        .iter()
        .copied()
        .chain(random_integers)
        .flat_map(|value| {
            let printed = PgFloat4::from_integer(value).to_string();
            let bigint = format!("SELECT (({value})::bigint::float4)::text");
            let integer = i32::try_from(value)
                .ok()
                .map(|_| format!("SELECT (({value})::integer::float4)::text"));
            core::iter::once(bigint)
                .chain(integer)
                .map(move |query| (query, Answer::Value(printed.clone())))
        });
    let doubles =
        DOUBLES
            .iter()
            .map(|&text| text.to_owned())
            .chain(random_floats().take(1000).map(|bits| {
                PgFloat8::from(f64::from(f32::from_bits(bits)) * 1.000_000_01).to_string()
            }))
            .map(|text| {
                let double = PgFloat8::parse(&text).unwrap();
                let query = format!("SELECT ({}::float8::float4)::text", quoted(&text));
                (query, Answer::of(PgFloat4::from_float8(double)))
            });
    let mut conn = answers::connect(&PG18, PG18_TAG);
    compare(&mut conn, numerics.chain(integers).chain(doubles).collect());
}
