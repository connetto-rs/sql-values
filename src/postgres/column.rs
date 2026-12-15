//! Borrowed columns of PostgreSQL values, each a slice of one payload type, for code that reads a
//! batch of rows one type at a time.

use alloc::{string::String, vec, vec::Vec};

use super::{
    PgArray, PgBpchar, PgDate, PgFloat4, PgFloat8, PgInterval, PgJsonb, PgNumeric, PgTime,
    PgTimeTz, PgTimestamp, PgTimestampTz, PgUuid, PgValueRef,
};

/// A borrowed column of PostgreSQL values, one variant per [`PgValueRef`] variant over a slice of
/// that variant's payload, and [`PgColumnRef::Values`] for rows of mixed variants.
///
/// The column marks no `NULL`. A reader keeps the validity beside it, and the payload at a `NULL`
/// row is any value of the variant.
///
/// ```
/// use sql_values::postgres::{PgColumnRef, PgTextColumn, PgValueRef};
///
/// let ids = PgColumnRef::Integer(&[3, 5]);
/// assert_eq!(ids.len(), 2);
/// assert_eq!(ids.get(1), Some(PgValueRef::Integer(5)));
/// assert_eq!(ids.get(2), None);
/// let rows = PgColumnRef::Integer(&[3, 5]).iter();
/// assert!(rows.eq([PgValueRef::Integer(3), PgValueRef::Integer(5)]));
///
/// let mut names = PgTextColumn::new();
/// names.push("ada").unwrap();
/// let names = PgColumnRef::Text(names.as_texts());
/// assert_eq!(names.get(0), Some(PgValueRef::Text("ada")));
/// ```
#[derive(Debug, Clone, Copy)]
pub enum PgColumnRef<'a> {
    /// `boolean` rows.
    Boolean(&'a [bool]),
    /// `smallint`, `integer` or `bigint` rows.
    Integer(&'a [i64]),
    /// `numeric` rows.
    Numeric(&'a [PgNumeric]),
    /// `text` or `varchar` rows.
    Text(PgTexts<'a>),
    /// `date` rows.
    Date(&'a [PgDate]),
    /// `timestamp` rows.
    Timestamp(&'a [PgTimestamp]),
    /// Array rows.
    Array(&'a [PgArray]),
    /// `jsonb` rows.
    Jsonb(&'a [PgJsonb]),
    /// `uuid` rows.
    Uuid(&'a [PgUuid]),
    /// `char(n)` rows, each read as [`PgBpchar::new`] reads it.
    Bpchar(PgTexts<'a>),
    /// `timestamptz` rows.
    TimestampTz(&'a [PgTimestampTz]),
    /// `time` rows.
    Time(&'a [PgTime]),
    /// `timetz` rows.
    TimeTz(&'a [PgTimeTz]),
    /// `interval` rows.
    Interval(&'a [PgInterval]),
    /// `real` rows.
    Float4(&'a [PgFloat4]),
    /// `double precision` rows.
    Float8(&'a [PgFloat8]),
    /// `bytea` rows.
    Bytea(PgBytes<'a>),
    /// Rows whose values differ in variant.
    Values(&'a [PgValueRef<'a>]),
}

impl<'a> PgColumnRef<'a> {
    /// The number of rows.
    #[must_use]
    pub const fn len(&self) -> usize {
        match self {
            Self::Boolean(rows) => rows.len(),
            Self::Integer(rows) => rows.len(),
            Self::Numeric(rows) => rows.len(),
            Self::Text(rows) | Self::Bpchar(rows) => rows.len(),
            Self::Date(rows) => rows.len(),
            Self::Timestamp(rows) => rows.len(),
            Self::Array(rows) => rows.len(),
            Self::Jsonb(rows) => rows.len(),
            Self::Uuid(rows) => rows.len(),
            Self::TimestampTz(rows) => rows.len(),
            Self::Time(rows) => rows.len(),
            Self::TimeTz(rows) => rows.len(),
            Self::Interval(rows) => rows.len(),
            Self::Float4(rows) => rows.len(),
            Self::Float8(rows) => rows.len(),
            Self::Bytea(rows) => rows.len(),
            Self::Values(rows) => rows.len(),
        }
    }

    /// Whether the column has no rows.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The value at row `index`, or `None` past the last row.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<PgValueRef<'a>> {
        Some(match *self {
            Self::Boolean(rows) => PgValueRef::Boolean(*rows.get(index)?),
            Self::Integer(rows) => PgValueRef::Integer(*rows.get(index)?),
            Self::Numeric(rows) => PgValueRef::Numeric(rows.get(index)?),
            Self::Text(rows) => PgValueRef::Text(rows.get(index)?),
            Self::Date(rows) => PgValueRef::Date(*rows.get(index)?),
            Self::Timestamp(rows) => PgValueRef::Timestamp(*rows.get(index)?),
            Self::Array(rows) => PgValueRef::Array(rows.get(index)?),
            Self::Jsonb(rows) => PgValueRef::Jsonb(rows.get(index)?),
            Self::Uuid(rows) => PgValueRef::Uuid(*rows.get(index)?),
            Self::Bpchar(rows) => PgValueRef::Bpchar(PgBpchar::new(rows.get(index)?)),
            Self::TimestampTz(rows) => PgValueRef::TimestampTz(*rows.get(index)?),
            Self::Time(rows) => PgValueRef::Time(*rows.get(index)?),
            Self::TimeTz(rows) => PgValueRef::TimeTz(*rows.get(index)?),
            Self::Interval(rows) => PgValueRef::Interval(*rows.get(index)?),
            Self::Float4(rows) => PgValueRef::Float4(*rows.get(index)?),
            Self::Float8(rows) => PgValueRef::Float8(*rows.get(index)?),
            Self::Bytea(rows) => PgValueRef::Bytea(rows.get(index)?),
            Self::Values(rows) => rows.get(index)?.reborrow(),
        })
    }

    /// The value of every row, in order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = PgValueRef<'a>> + use<'a> {
        Rows {
            column: *self,
            index: 0,
        }
    }
}

/// The rows of a [`PgColumnRef`] from `index` on.
struct Rows<'a> {
    column: PgColumnRef<'a>,
    index: usize,
}

impl<'a> Iterator for Rows<'a> {
    type Item = PgValueRef<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let value = self.column.get(self.index)?;
        self.index += 1;
        Some(value)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.column.len() - self.index;
        (remaining, Some(remaining))
    }
}

impl ExactSizeIterator for Rows<'_> {}

/// Why offsets do not lay out rows over a buffer, naming the first offset at fault.
///
/// ```
/// use sql_values::postgres::{OffsetsError, PgBytes, PgTexts};
///
/// assert_eq!(PgTexts::new("ab", &[]).unwrap_err(), OffsetsError::Empty);
/// assert_eq!(
///     PgBytes::new(b"ab", &[0, 2, 1]).unwrap_err(),
///     OffsetsError::Decreasing { index: 2 },
/// );
/// assert_eq!(
///     PgTexts::new("ab", &[0, 3]).unwrap_err(),
///     OffsetsError::PastBuffer { index: 1 },
/// );
/// assert_eq!(
///     PgTexts::new("é", &[0, 1]).unwrap_err(),
///     OffsetsError::InsideCharacter { index: 1 },
/// );
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
pub enum OffsetsError {
    /// No offsets, where `n` rows have `n + 1`.
    #[error("no offsets, where n rows have n + 1")]
    Empty,
    /// An offset below the one before it.
    #[error("offset {index} is below the offset before it")]
    Decreasing {
        /// The position of the offset in the offsets.
        index: usize,
    },
    /// An offset past the end of the buffer.
    #[error("offset {index} lies past the end of the buffer")]
    PastBuffer {
        /// The position of the offset in the offsets.
        index: usize,
    },
    /// An offset inside a character of a text buffer.
    #[error("offset {index} lies inside a character")]
    InsideCharacter {
        /// The position of the offset in the offsets.
        index: usize,
    },
}

/// Why a row does not fit a column, whose `u32` offsets address at most `u32::MAX` bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
#[error("a column buffer holds at most u32::MAX bytes")]
pub struct ColumnOverflow;

/// Rows of text borrowed from one buffer, row `i` running from offset `i` to offset `i + 1`, as
/// Arrow's `Utf8` layout holds them.
///
/// ```
/// use sql_values::postgres::PgTexts;
///
/// let texts = PgTexts::new("xadaé", &[1, 4, 4, 6]).unwrap();
/// assert_eq!(texts.len(), 3);
/// assert_eq!(texts.get(0), Some("ada"));
/// assert_eq!(texts.get(1), Some(""));
/// assert_eq!(texts.get(2), Some("é"));
/// assert_eq!(texts.get(3), None);
/// assert!(texts.iter().eq(["ada", "", "é"]));
/// ```
#[derive(Debug, Clone, Copy)]
pub struct PgTexts<'a> {
    text: &'a str,
    offsets: &'a [u32],
}

impl<'a> PgTexts<'a> {
    /// The rows `offsets` lay out over `text`.
    ///
    /// # Errors
    ///
    /// Returns [`OffsetsError`] for no offsets, or for the first offset below the one before it,
    /// past the end of `text` or inside one of its characters.
    pub fn new(text: &'a str, offsets: &'a [u32]) -> Result<Self, OffsetsError> {
        check_offsets(offsets, text.len(), |at| text.is_char_boundary(at))?;
        Ok(Self { text, offsets })
    }

    /// The number of rows.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.offsets.len() - 1
    }

    /// Whether there are no rows.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The text of row `index`, or `None` past the last row.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<&'a str> {
        let &[start, end] = self.offsets.get(index..)?.first_chunk()?;
        Some(&self.text[widen(start)..widen(end)])
    }

    /// The text of every row, in order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &'a str> + DoubleEndedIterator + use<'a> {
        let text = self.text;
        self.offsets
            .windows(2)
            .map(move |bounds| &text[widen(bounds[0])..widen(bounds[1])])
    }
}

/// Rows of bytes borrowed from one buffer, row `i` running from offset `i` to offset `i + 1`, as
/// Arrow's `Binary` layout holds them.
///
/// ```
/// use sql_values::postgres::PgBytes;
///
/// let bytes = PgBytes::new(b"\x00\xff\x01", &[0, 2, 3]).unwrap();
/// assert_eq!(bytes.len(), 2);
/// assert_eq!(bytes.get(0), Some(&b"\x00\xff"[..]));
/// assert_eq!(bytes.get(1), Some(&b"\x01"[..]));
/// assert_eq!(bytes.get(2), None);
/// assert!(bytes.iter().eq([&b"\x00\xff"[..], b"\x01"]));
/// ```
#[derive(Debug, Clone, Copy)]
pub struct PgBytes<'a> {
    bytes: &'a [u8],
    offsets: &'a [u32],
}

impl<'a> PgBytes<'a> {
    /// The rows `offsets` lay out over `bytes`.
    ///
    /// # Errors
    ///
    /// Returns [`OffsetsError`] for no offsets, or for the first offset below the one before it
    /// or past the end of `bytes`.
    pub fn new(bytes: &'a [u8], offsets: &'a [u32]) -> Result<Self, OffsetsError> {
        check_offsets(offsets, bytes.len(), |_| true)?;
        Ok(Self { bytes, offsets })
    }

    /// The number of rows.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.offsets.len() - 1
    }

    /// Whether there are no rows.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The bytes of row `index`, or `None` past the last row.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<&'a [u8]> {
        let &[start, end] = self.offsets.get(index..)?.first_chunk()?;
        Some(&self.bytes[widen(start)..widen(end)])
    }

    /// The bytes of every row, in order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &'a [u8]> + DoubleEndedIterator + use<'a> {
        let bytes = self.bytes;
        self.offsets
            .windows(2)
            .map(move |bounds| &bytes[widen(bounds[0])..widen(bounds[1])])
    }
}

/// An owned buffer of text rows and their offsets, lending them as [`PgTexts`].
///
/// [`PgTextColumn::clear`] keeps the capacity, so a column refilled per batch allocates only
/// while it grows.
///
/// ```
/// use sql_values::postgres::PgTextColumn;
///
/// let mut column = PgTextColumn::new();
/// column.push("ada").unwrap();
/// column.push("é").unwrap();
/// assert_eq!(column.as_texts().get(1), Some("é"));
/// let rows = column.as_texts().iter();
/// assert!(rows.eq(["ada", "é"]));
///
/// column.clear();
/// assert!(column.as_texts().is_empty());
/// column.push("bob").unwrap();
/// assert_eq!(column.as_texts().get(0), Some("bob"));
/// ```
#[derive(Debug, Clone)]
pub struct PgTextColumn {
    text: String,
    offsets: Vec<u32>,
}

impl PgTextColumn {
    /// A column of no rows.
    #[must_use]
    pub fn new() -> Self {
        Self {
            text: String::new(),
            offsets: vec![0],
        }
    }

    /// Appends `row` as the last row.
    ///
    /// # Errors
    ///
    /// Returns [`ColumnOverflow`], leaving the column unchanged, when the buffer would pass
    /// `u32::MAX` bytes.
    pub fn push(&mut self, row: &str) -> Result<(), ColumnOverflow> {
        let end = next_offset(self.text.len(), row.len())?;
        self.text.push_str(row);
        self.offsets.push(end);
        Ok(())
    }

    /// Removes every row, keeping the capacity.
    pub fn clear(&mut self) {
        self.text.clear();
        self.offsets.truncate(1);
    }

    /// The rows.
    #[must_use]
    pub fn as_texts(&self) -> PgTexts<'_> {
        PgTexts {
            text: &self.text,
            offsets: &self.offsets,
        }
    }
}

impl Default for PgTextColumn {
    fn default() -> Self {
        Self::new()
    }
}

/// An owned buffer of `bytea` rows and their offsets, lending them as [`PgBytes`].
///
/// [`PgByteaColumn::clear`] keeps the capacity, so a column refilled per batch allocates only
/// while it grows.
///
/// ```
/// use sql_values::postgres::PgByteaColumn;
///
/// let mut column = PgByteaColumn::new();
/// column.push(b"\x00").unwrap();
/// column.push(b"").unwrap();
/// assert_eq!(column.as_bytes().get(0), Some(&b"\x00"[..]));
/// assert_eq!(column.as_bytes().get(1), Some(&b""[..]));
/// let rows = column.as_bytes().iter();
/// assert!(rows.eq([&b"\x00"[..], b""]));
///
/// column.clear();
/// assert!(column.as_bytes().is_empty());
/// ```
#[derive(Debug, Clone)]
pub struct PgByteaColumn {
    bytes: Vec<u8>,
    offsets: Vec<u32>,
}

impl PgByteaColumn {
    /// A column of no rows.
    #[must_use]
    pub fn new() -> Self {
        Self {
            bytes: Vec::new(),
            offsets: vec![0],
        }
    }

    /// Appends `row` as the last row.
    ///
    /// # Errors
    ///
    /// Returns [`ColumnOverflow`], leaving the column unchanged, when the buffer would pass
    /// `u32::MAX` bytes.
    pub fn push(&mut self, row: &[u8]) -> Result<(), ColumnOverflow> {
        let end = next_offset(self.bytes.len(), row.len())?;
        self.bytes.extend_from_slice(row);
        self.offsets.push(end);
        Ok(())
    }

    /// Removes every row, keeping the capacity.
    pub fn clear(&mut self) {
        self.bytes.clear();
        self.offsets.truncate(1);
    }

    /// The rows.
    #[must_use]
    pub fn as_bytes(&self) -> PgBytes<'_> {
        PgBytes {
            bytes: &self.bytes,
            offsets: &self.offsets,
        }
    }
}

impl Default for PgByteaColumn {
    fn default() -> Self {
        Self::new()
    }
}

/// Checks that `offsets` hold at least one offset, never decrease, and each lie at most at `len`
/// and pass `is_boundary`.
fn check_offsets(
    offsets: &[u32],
    len: usize,
    is_boundary: impl Fn(usize) -> bool,
) -> Result<(), OffsetsError> {
    if offsets.is_empty() {
        return Err(OffsetsError::Empty);
    }
    let mut previous = 0;
    for (index, &offset) in offsets.iter().enumerate() {
        let at = usize::try_from(offset)
            .ok()
            .filter(|&at| at <= len)
            .ok_or(OffsetsError::PastBuffer { index })?;
        if !is_boundary(at) {
            return Err(OffsetsError::InsideCharacter { index });
        }
        if offset < previous {
            return Err(OffsetsError::Decreasing { index });
        }
        previous = offset;
    }
    Ok(())
}

/// The offset of the end of a buffer of `len` bytes after appending `added` more.
fn next_offset(len: usize, added: usize) -> Result<u32, ColumnOverflow> {
    len.checked_add(added)
        .and_then(|end| u32::try_from(end).ok())
        .ok_or(ColumnOverflow)
}

/// The offset as an index into the buffer [`check_offsets`] found it within.
fn widen(offset: u32) -> usize {
    debug_assert!(
        usize::try_from(offset).is_ok(),
        "check_offsets admits only offsets within a buffer, whose length is a usize"
    );
    // Lossless, since the offset is at most the length of its buffer.
    offset as usize
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;
    use crate::postgres::{InputContext, PgValue, parse_interval};

    #[test]
    fn a_column_row_reads_as_the_value_of_its_payload() {
        let context = InputContext::new();
        let numeric = [
            PgNumeric::parse("1.50").unwrap(),
            PgNumeric::parse("-3").unwrap(),
        ];
        let date = [
            PgDate::from_ymd(2026, 1, 1).unwrap(),
            PgDate::from_ymd(1999, 12, 31).unwrap(),
        ];
        let timestamp = [
            PgTimestamp::parse("2026-01-01 03:00", context).unwrap(),
            PgTimestamp::parse("1999-12-31 23:59:59.5", context).unwrap(),
        ];
        let array = [
            PgArray::new(vec![Some(PgValue::Integer(1)), None]),
            PgArray::new(vec![Some(PgValue::Text("a".into()))]),
        ];
        let jsonb = [
            PgJsonb::parse(r#"{"b": 1, "a": [true]}"#).unwrap(),
            PgJsonb::parse("null").unwrap(),
        ];
        let uuid = [
            PgUuid::parse("a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11").unwrap(),
            PgUuid::parse("00000000-0000-0000-0000-0000000000ff").unwrap(),
        ];
        let timestamptz = [
            PgTimestampTz::parse("2026-01-01 03:00+02", context).unwrap(),
            PgTimestampTz::parse("1999-12-31 23:00Z", context).unwrap(),
        ];
        let time = [
            PgTime::parse("12:00:00.5", context).unwrap(),
            PgTime::parse("00:00", context).unwrap(),
        ];
        let timetz = [
            PgTimeTz::parse("12:00+01", context).unwrap(),
            PgTimeTz::parse("11:00+00", context).unwrap(),
        ];
        let interval = [
            parse_interval("1 mon 2 days").unwrap(),
            parse_interval("-3 hours").unwrap(),
        ];
        let float4 = [
            PgFloat4::parse("0.1").unwrap(),
            PgFloat4::parse("-inf").unwrap(),
        ];
        let float8 = [
            PgFloat8::parse("0.1").unwrap(),
            PgFloat8::parse("NaN").unwrap(),
        ];
        let mut text = PgTextColumn::new();
        text.push("a b").unwrap();
        text.push("é").unwrap();
        let mut bpchar = PgTextColumn::new();
        bpchar.push("ab  ").unwrap();
        bpchar.push(" c").unwrap();
        let mut bytea = PgByteaColumn::new();
        bytea.push(b"\x00\xff").unwrap();
        bytea.push(b"").unwrap();
        let owned_bpchar = PgValue::Bpchar(PgBpchar::new("x "));
        let values = [PgValueRef::from(&owned_bpchar), PgValueRef::Integer(4)];

        let cases = [
            (
                PgColumnRef::Boolean(&[true, false]),
                [PgValueRef::Boolean(true), PgValueRef::Boolean(false)],
            ),
            (
                PgColumnRef::Integer(&[-7, 9]),
                [PgValueRef::Integer(-7), PgValueRef::Integer(9)],
            ),
            (
                PgColumnRef::Numeric(&numeric),
                [
                    PgValueRef::Numeric(&numeric[0]),
                    PgValueRef::Numeric(&numeric[1]),
                ],
            ),
            (
                PgColumnRef::Text(text.as_texts()),
                [PgValueRef::Text("a b"), PgValueRef::Text("é")],
            ),
            (
                PgColumnRef::Date(&date),
                [PgValueRef::Date(date[0]), PgValueRef::Date(date[1])],
            ),
            (
                PgColumnRef::Timestamp(&timestamp),
                [
                    PgValueRef::Timestamp(timestamp[0]),
                    PgValueRef::Timestamp(timestamp[1]),
                ],
            ),
            (
                PgColumnRef::Array(&array),
                [PgValueRef::Array(&array[0]), PgValueRef::Array(&array[1])],
            ),
            (
                PgColumnRef::Jsonb(&jsonb),
                [PgValueRef::Jsonb(&jsonb[0]), PgValueRef::Jsonb(&jsonb[1])],
            ),
            (
                PgColumnRef::Uuid(&uuid),
                [PgValueRef::Uuid(uuid[0]), PgValueRef::Uuid(uuid[1])],
            ),
            (
                PgColumnRef::Bpchar(bpchar.as_texts()),
                [
                    PgValueRef::Bpchar(PgBpchar::new("ab  ")),
                    PgValueRef::Bpchar(PgBpchar::new(" c")),
                ],
            ),
            (
                PgColumnRef::TimestampTz(&timestamptz),
                [
                    PgValueRef::TimestampTz(timestamptz[0]),
                    PgValueRef::TimestampTz(timestamptz[1]),
                ],
            ),
            (
                PgColumnRef::Time(&time),
                [PgValueRef::Time(time[0]), PgValueRef::Time(time[1])],
            ),
            (
                PgColumnRef::TimeTz(&timetz),
                [PgValueRef::TimeTz(timetz[0]), PgValueRef::TimeTz(timetz[1])],
            ),
            (
                PgColumnRef::Interval(&interval),
                [
                    PgValueRef::Interval(interval[0]),
                    PgValueRef::Interval(interval[1]),
                ],
            ),
            (
                PgColumnRef::Float4(&float4),
                [PgValueRef::Float4(float4[0]), PgValueRef::Float4(float4[1])],
            ),
            (
                PgColumnRef::Float8(&float8),
                [PgValueRef::Float8(float8[0]), PgValueRef::Float8(float8[1])],
            ),
            (
                PgColumnRef::Bytea(bytea.as_bytes()),
                [PgValueRef::Bytea(b"\x00\xff"), PgValueRef::Bytea(b"")],
            ),
            (
                PgColumnRef::Values(&values),
                [
                    PgValueRef::Bpchar(PgBpchar::new("x ")),
                    PgValueRef::Integer(4),
                ],
            ),
        ];
        for (column, expected) in cases {
            assert_eq!(column.len(), 2, "{column:?}");
            assert!(!column.is_empty(), "{column:?}");
            assert_eq!(column.iter().len(), 2, "{column:?}");
            assert!(
                column.iter().eq(expected.iter().map(PgValueRef::reborrow)),
                "{column:?}"
            );
            for (index, value) in expected.iter().enumerate() {
                let row = column.get(index).unwrap();
                assert_eq!(&row, value, "{column:?} row {index}");
                assert_eq!(row.to_string(), value.to_string(), "{column:?} row {index}");
            }
            assert!(column.get(2).is_none(), "{column:?}");
            assert!(column.get(usize::MAX).is_none(), "{column:?}");
        }
        assert!(PgColumnRef::Integer(&[]).is_empty());
        assert!(PgColumnRef::Text(PgTextColumn::new().as_texts()).is_empty());
    }

    #[test]
    fn offsets_laying_out_no_rows_are_refused() {
        assert_eq!(PgTexts::new("", &[]).unwrap_err(), OffsetsError::Empty);
        assert_eq!(PgBytes::new(b"", &[]).unwrap_err(), OffsetsError::Empty);
        for (offsets, error) in [
            (&[0, 2, 1][..], OffsetsError::Decreasing { index: 2 }),
            (&[2, 1], OffsetsError::Decreasing { index: 1 }),
            (&[0, 4], OffsetsError::PastBuffer { index: 1 }),
            (&[4, 4], OffsetsError::PastBuffer { index: 0 }),
            (&[0, u32::MAX], OffsetsError::PastBuffer { index: 1 }),
        ] {
            assert_eq!(PgTexts::new("abc", offsets).unwrap_err(), error);
            assert_eq!(PgBytes::new(b"abc", offsets).unwrap_err(), error);
        }
        assert_eq!(
            PgTexts::new("aé", &[0, 2, 3]).unwrap_err(),
            OffsetsError::InsideCharacter { index: 1 },
        );
        assert_eq!(
            PgTexts::new("aé", &[2, 3]).unwrap_err(),
            OffsetsError::InsideCharacter { index: 0 },
        );
        assert_eq!(
            PgBytes::new("aé".as_bytes(), &[0, 2, 3]).unwrap().get(0),
            Some(&b"a\xc3"[..])
        );
        assert_eq!(PgTexts::new("abc", &[3]).unwrap().len(), 0);
        assert_eq!(PgTexts::new("abc", &[1, 1, 3]).unwrap().get(1), Some("bc"));
    }

    #[test]
    fn a_default_column_lends_no_rows() {
        let texts = PgTextColumn::default();
        assert!(texts.as_texts().is_empty());
        assert_eq!(texts.as_texts().iter().len(), 0);
        let bytes = PgByteaColumn::default();
        assert!(bytes.as_bytes().is_empty());
        assert_eq!(bytes.as_bytes().iter().len(), 0);
        assert!(!PgTexts::new("a", &[0, 1]).unwrap().is_empty());
        assert!(!PgBytes::new(b"a", &[0, 1]).unwrap().is_empty());
    }

    #[test]
    fn a_buffer_ends_at_most_at_u32_max() {
        assert_eq!(next_offset(0, 0), Ok(0));
        assert_eq!(
            next_offset(1, usize::try_from(u32::MAX).unwrap() - 1),
            Ok(u32::MAX)
        );
        assert_eq!(
            next_offset(1, usize::try_from(u32::MAX).unwrap()),
            Err(ColumnOverflow),
        );
        assert_eq!(next_offset(usize::MAX, 1), Err(ColumnOverflow));
    }
}
