//! Byte spans, and the adapter from byte offsets to lines and columns.

use serde::Serialize;

/// A half-open range `[start, end)` of UTF-8 byte offsets in one source file.
///
/// `start <= end` always holds. For a source of `len` bytes the producer also
/// keeps `end <= len` and puts both ends on character boundaries, except that
/// a span reporting invalid UTF-8 covers the bytes that do not decode. An empty
/// span marks a point, such as the end of the file at `len`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Span {
    start: usize,
    end: usize,
}

impl Span {
    /// # Panics
    ///
    /// Panics when `start > end`.
    pub fn new(start: usize, end: usize) -> Self {
        assert!(start <= end, "span start {start} is after its end {end}");
        Self { start, end }
    }

    pub fn start(self) -> usize {
        self.start
    }

    pub fn end(self) -> usize {
        self.end
    }
}

/// A place in a source file for people and editors. Both parts are at least 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub line: usize,
    /// Counts Unicode scalar values, not bytes, UTF-16 units or display cells.
    pub column: usize,
}

/// Converts byte offsets of one source text to positions.
///
/// A line ends at LF or CR LF. A lone CR does not end a line.
pub struct LineIndex<'a> {
    source: &'a str,
    /// The offset where each line starts, strictly increasing from 0.
    line_starts: Vec<usize>,
}

impl<'a> LineIndex<'a> {
    /// Takes O(n) time for n bytes and O(lines) space.
    pub fn new(source: &'a str) -> Self {
        let after_newlines = source.match_indices('\n').map(|(offset, _)| offset + 1);
        Self {
            source,
            line_starts: std::iter::once(0).chain(after_newlines).collect(),
        }
    }

    /// The position of `offset`, for offsets in `[0, source.len()]` on a
    /// character boundary. Any other offset gives `None`.
    ///
    /// The result never decreases as `offset` grows. Both bytes of a CR LF
    /// pair map to the end of their line. The end of a source that ends in a
    /// newline is column 1 of the next line. Takes O(log lines + line length).
    pub fn position(&self, offset: usize) -> Option<Position> {
        let before = self.source.get(..offset)?;
        // The first line starts at 0, so at least one start is <= offset.
        let line = self.line_starts.partition_point(|&start| start <= offset);
        let line_text = &before[self.line_starts[line - 1]..];
        let in_crlf = line_text.ends_with('\r') && self.source[offset..].starts_with('\n');
        Some(Position {
            line,
            column: line_text.chars().count() + usize::from(!in_crlf),
        })
    }
}
