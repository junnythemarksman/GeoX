//! Edge cases of the byte-offset to line/column adapter.

use geox::diagnostics::{LineIndex, Position, Span};

/// Looks up `offset` and returns `(line, column)`.
fn at(source: &str, offset: usize) -> Option<(usize, usize)> {
    LineIndex::new(source)
        .position(offset)
        .map(|Position { line, column }| (line, column))
}

#[test]
fn empty_source_has_one_position() {
    assert_eq!(at("", 0), Some((1, 1)));
    assert_eq!(at("", 1), None);
}

#[test]
fn ascii_lines() {
    let source = "ab\ncd";
    let expected = [(1, 1), (1, 2), (1, 3), (2, 1), (2, 2), (2, 3)];
    for (offset, position) in expected.into_iter().enumerate() {
        assert_eq!(at(source, offset), Some(position), "offset {offset}");
    }
    assert_eq!(at(source, 6), None);
}

#[test]
fn end_of_file_after_a_final_newline_is_on_the_next_line() {
    assert_eq!(at("ab\n", 3), Some((2, 1)));
    assert_eq!(at("ab\r\n", 4), Some((2, 1)));
}

#[test]
fn columns_count_unicode_scalar_values() {
    // Byte lengths: a = 1, é = 2, 東 = 3, 𝄞 = 4, b = 1.
    let source = "aé東𝄞b";
    assert_eq!(at(source, 1), Some((1, 2)));
    assert_eq!(at(source, 3), Some((1, 3)));
    assert_eq!(at(source, 6), Some((1, 4)));
    assert_eq!(at(source, 10), Some((1, 5)));
    assert_eq!(at(source, 11), Some((1, 6)));
}

#[test]
fn offsets_inside_a_character_have_no_position() {
    let source = "é𝄞";
    for offset in [1, 3, 4, 5] {
        assert_eq!(at(source, offset), None, "offset {offset}");
    }
}

#[test]
fn crlf_is_one_line_ending() {
    let source = "é\r\nb\r\n";
    assert_eq!(at(source, 2), Some((1, 2)));
    // The `\n` of a CRLF pair shares the end-of-line position of its `\r`.
    assert_eq!(at(source, 3), Some((1, 2)));
    assert_eq!(at(source, 4), Some((2, 1)));
    assert_eq!(at(source, 7), Some((3, 1)));
}

#[test]
fn lone_carriage_return_does_not_end_a_line() {
    assert_eq!(at("a\rb", 2), Some((1, 3)));
}

#[test]
fn span_is_half_open() {
    let source = "h3(position, resolution: 16)";
    let start = source.find("16").unwrap();
    let span = Span::new(start, start + 2);
    assert_eq!(&source[span.start()..span.end()], "16");
}

#[test]
fn span_may_be_empty_at_end_of_file() {
    let span = Span::new(3, 3);
    assert_eq!((span.start(), span.end()), (3, 3));
}

#[test]
#[should_panic(expected = "span start 4 is after its end 3")]
fn reversed_span_is_rejected() {
    Span::new(4, 3);
}
