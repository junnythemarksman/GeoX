//! The lexer of spec/grammar.ebnf, sections 1, 4 and 5.

use super::token::{Lexed, Token, TokenKind};
use crate::diagnostics::{Code, Diagnostic, Location, Span};

/// Checks that the bytes of a source file are UTF-8.
///
/// Accepts any bytes. The error is the only one reported for the file, and its
/// span is the one byte where the first malformed sequence starts. Takes O(n)
/// time for n bytes and copies nothing.
#[expect(
    clippy::result_large_err,
    reason = "runs once per file, so the size of the error does not matter"
)]
pub fn decode<'a>(bytes: &'a [u8], file: &str) -> Result<&'a str, Diagnostic> {
    std::str::from_utf8(bytes).map_err(|error| {
        // An error means that a byte follows the valid ones.
        let start = error.valid_up_to();
        syntax_error(
            file,
            start,
            start + 1,
            "The source is not valid UTF-8.",
            Some("Save the file as UTF-8."),
        )
    })
}

/// Splits `source` into tokens. `file` is the path that diagnostics name.
///
/// Accepts any string and never panics. Errors do not stop the lexer, so the
/// result covers the whole file. Every error lies inside one `BadLiteral` or
/// `Invalid` token, and every such token holds at least one error. All other
/// tokens are free of errors. Only whitespace lies between tokens and comments.
///
/// Takes O(n) time and space for n bytes of source, with `file` of constant
/// length because each diagnostic holds a copy of it.
pub fn lex(source: &str, file: &str) -> Lexed {
    let mut lexer = Lexer {
        source,
        file,
        diagnostics: Vec::new(),
    };
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut comments = Vec::new();
    let mut start = 0;
    // Every step below consumes at least one whole character, so `start` stays
    // on a character boundary and the loop ends.
    while start < bytes.len() {
        let (kind, end) = match &bytes[start..] {
            [b' ' | b'\t' | b'\n', ..] => {
                start += 1;
                continue;
            }
            [b'\r', b'\n', ..] => {
                start += 2;
                continue;
            }
            [b'#', ..] => {
                let length = source[start..].find(['\r', '\n']);
                let end = length.map_or(bytes.len(), |length| start + length);
                comments.push(Span::new(start, end));
                start = end;
                continue;
            }
            [b'A'..=b'Z' | b'a'..=b'z' | b'_', ..] => lexer.word(start),
            [b'0'..=b'9', ..] => lexer.number(start),
            [b'"', ..] => lexer.string(start),
            rest => match symbol(rest) {
                Some((kind, length)) => (kind, start + length),
                None => lexer.invalid(start),
            },
        };
        tokens.push(Token {
            kind,
            span: Span::new(start, end),
        });
        start = end;
    }
    tokens.push(Token {
        kind: TokenKind::Eof,
        span: Span::new(start, start),
    });
    Lexed {
        tokens,
        comments,
        diagnostics: lexer.diagnostics,
    }
}

struct Lexer<'a> {
    source: &'a str,
    file: &'a str,
    diagnostics: Vec<Diagnostic>,
}

/// Each method reads one token from its first byte at `start` and returns the
/// kind and the end offset, which is greater than `start`. The time is linear
/// in the length of the token.
impl Lexer<'_> {
    fn error(&mut self, start: usize, end: usize, message: impl Into<String>, hint: Option<&str>) {
        let error = syntax_error(self.file, start, end, message, hint);
        self.diagnostics.push(error);
    }

    fn word(&self, start: usize) -> (TokenKind, usize) {
        let end = skip_while(self.source.as_bytes(), start, is_word_char);
        let kind = match &self.source[start..end] {
            "from" => TokenKind::From,
            "filter" => TokenKind::Filter,
            "derive" => TokenKind::Derive,
            "select" => TokenKind::Select,
            "summarize" => TokenKind::Summarize,
            "by" => TokenKind::By,
            "sort" => TokenKind::Sort,
            "asc" => TokenKind::Asc,
            "desc" => TokenKind::Desc,
            "or" => TokenKind::Or,
            "and" => TokenKind::And,
            "not" => TokenKind::Not,
            "true" => TokenKind::True,
            "false" => TokenKind::False,
            "null" => TokenKind::Null,
            _ => TokenKind::Ident,
        };
        (kind, end)
    }

    /// An `Integer` is in `[0, i64::MAX]` and a `Float` in `[0, f64::MAX]`, so
    /// neither is ever negative, infinite or NaN. A small float may round to 0.
    fn number(&mut self, start: usize) -> (TokenKind, usize) {
        let bytes = self.source.as_bytes();
        let is_digit_at = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_digit);
        let skip_digits = |at: usize| skip_while(bytes, at, |byte| byte.is_ascii_digit());

        let mut end = if bytes[start] == b'0' {
            start + 1
        } else {
            skip_digits(start)
        };
        let mut is_float = false;
        if bytes.get(end) == Some(&b'.') && is_digit_at(end + 1) {
            end = skip_digits(end + 1);
            is_float = true;
        }
        if matches!(bytes.get(end), Some(b'e' | b'E')) {
            let has_sign = matches!(bytes.get(end + 1), Some(b'+' | b'-'));
            let exponent = end + 1 + usize::from(has_sign);
            if is_digit_at(exponent) {
                end = skip_digits(exponent);
                is_float = true;
            }
        }

        let word_end = skip_while(bytes, end, is_word_char);
        if word_end > end {
            self.error(
                start,
                word_end,
                "The number is malformed.",
                Some("A number has no leading zeros, separators or suffix, and an exponent needs digits."),
            );
            return (TokenKind::BadLiteral, word_end);
        }

        // The text is well formed, so parsing fails only on overflow.
        let text = &self.source[start..end];
        let kind = if is_float {
            let value = float(text).filter(|value| value.is_finite());
            value.map(TokenKind::Float)
        } else {
            text.parse().ok().map(TokenKind::Integer)
        };
        let kind = kind.unwrap_or_else(|| {
            let message = if is_float {
                "The number is too large for a Float64."
            } else {
                "The integer is larger than 9223372036854775807."
            };
            self.error(start, end, message, None);
            TokenKind::BadLiteral
        });
        (kind, end)
    }

    fn string(&mut self, start: usize) -> (TokenKind, usize) {
        let source = self.source;
        let errors_before = self.diagnostics.len();
        let content = start + 1;
        let mut chars = source[content..]
            .char_indices()
            .map(|(offset, char)| (content + offset, char));
        let mut value = String::new();

        // Leaves the loop where the line or the file ends before the string.
        let end = loop {
            match chars.next() {
                None => break source.len(),
                Some((at, '\r' | '\n')) => break at,
                Some((at, '"')) => {
                    let kind = if self.diagnostics.len() == errors_before {
                        TokenKind::Str(value)
                    } else {
                        TokenKind::BadLiteral
                    };
                    return (kind, at + 1);
                }
                Some((backslash, '\\')) => match chars.next() {
                    None => break source.len(),
                    Some((at, '\r' | '\n')) => break at,
                    Some((_, escaped @ ('"' | '\\'))) => value.push(escaped),
                    Some((_, 'n')) => value.push('\n'),
                    Some((_, 'r')) => value.push('\r'),
                    Some((_, 't')) => value.push('\t'),
                    Some((at, unknown)) => self.error(
                        backslash,
                        at + unknown.len_utf8(),
                        "The escape is unknown.",
                        Some(r#"The escapes are \", \\, \n, \r and \t."#),
                    ),
                },
                Some((at, control)) if control.is_ascii_control() => self.error(
                    at,
                    at + 1,
                    format!(
                        "A string cannot contain the control character U+{:04X}.",
                        u32::from(control)
                    ),
                    Some(r"Write a tab as \t."),
                ),
                Some((_, char)) => value.push(char),
            }
        };
        self.diagnostics.truncate(errors_before);
        self.error(
            start,
            end,
            "The string has no closing quote on its line.",
            Some(r"Write a line break in a string as \n."),
        );
        (TokenKind::BadLiteral, end)
    }

    /// Reads the longest run of characters where nothing valid can start.
    fn invalid(&mut self, start: usize) -> (TokenKind, usize) {
        let rest = &self.source[start..];
        let mut length = 0;
        for (offset, char) in rest.char_indices() {
            if offset > 0 && can_start(&rest.as_bytes()[offset..]) {
                break;
            }
            length = offset + char.len_utf8();
        }
        // The code point makes a character visible that an editor may hide.
        let first = rest.chars().next().map_or(0, u32::from);
        self.error(
            start,
            start + length,
            format!("No token can start here. The first invalid character is U+{first:04X}."),
            None,
        );
        (TokenKind::Invalid, start + length)
    }
}

/// Rust can cap a very large exponent before it cancels the length of the
/// mantissa. For long literals, combine the scales before asking Rust to round.
fn float(text: &str) -> Option<f64> {
    if text.len() < 65_000 {
        return text.parse().ok();
    }
    let (mantissa, exponent) = text.split_once(['e', 'E']).unwrap_or((text, "0"));
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = whole.bytes().chain(fraction.bytes());
    let zeros = digits.clone().take_while(|&digit| digit == b'0').count();
    let mut significant = digits.skip(zeros);

    // Every Float64 rounding midpoint has fewer than 800 significant decimal
    // digits. For a fractional midpoint the numerator is below 2^54 and
    // clearing its denominator multiplies by at most 5^1075. Beyond that
    // prefix only a nonzero tail matters, because it breaks an exact tie.
    let mut prefix: String = significant.by_ref().take(800).map(char::from).collect();
    if prefix.is_empty() {
        return Some(0.0);
    }
    if significant.any(|digit| digit != b'0') {
        prefix.push('1');
    }
    // An exponent too large for i128 dominates any possible source length.
    let scale = whole.len() as i128 - zeros as i128 - prefix.len() as i128;
    let exponent = match exponent.parse::<i128>() {
        Ok(value) => value.saturating_add(scale),
        Err(_) if exponent.starts_with('-') => return Some(0.0),
        Err(_) => return None,
    };
    format!("{prefix}e{exponent}").parse().ok()
}

/// Whether a token, whitespace or a comment starts at the first byte of `rest`.
/// Takes O(1) time.
fn can_start(rest: &[u8]) -> bool {
    match rest {
        [b' ' | b'\t' | b'\n' | b'#' | b'"', ..] | [b'\r', b'\n', ..] => true,
        [byte, ..] if is_word_char(*byte) => true,
        _ => symbol(rest).is_some(),
    }
}

/// The longest symbol at the start of `rest`, with its length in bytes.
fn symbol(rest: &[u8]) -> Option<(TokenKind, usize)> {
    let found = match rest {
        [b'|', b'>', ..] => (TokenKind::Pipe, 2),
        [b'=', b'=', ..] => (TokenKind::EqEq, 2),
        [b'!', b'=', ..] => (TokenKind::NotEq, 2),
        [b'<', b'=', ..] => (TokenKind::LtEq, 2),
        [b'>', b'=', ..] => (TokenKind::GtEq, 2),
        [b'<', ..] => (TokenKind::Lt, 1),
        [b'>', ..] => (TokenKind::Gt, 1),
        [b'=', ..] => (TokenKind::Assign, 1),
        [b'+', ..] => (TokenKind::Plus, 1),
        [b'-', ..] => (TokenKind::Minus, 1),
        [b'*', ..] => (TokenKind::Star, 1),
        [b'/', ..] => (TokenKind::Slash, 1),
        [b'(', ..] => (TokenKind::LParen, 1),
        [b')', ..] => (TokenKind::RParen, 1),
        [b',', ..] => (TokenKind::Comma, 1),
        [b':', ..] => (TokenKind::Colon, 1),
        _ => return None,
    };
    Some(found)
}

/// The `word_char` of the grammar.
fn is_word_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// The first offset at or after `start` whose byte fails `accept`, or the
/// length of `bytes`. Needs `start <= bytes.len()`.
fn skip_while(bytes: &[u8], start: usize, accept: impl Fn(u8) -> bool) -> usize {
    let rest = bytes[start..].iter();
    start + rest.take_while(|&&byte| accept(byte)).count()
}

fn syntax_error(
    file: &str,
    start: usize,
    end: usize,
    message: impl Into<String>,
    hint: Option<&str>,
) -> Diagnostic {
    Diagnostic {
        span: Some(Location {
            file: file.into(),
            span: Span::new(start, end),
        }),
        hint: hint.map(Into::into),
        ..Diagnostic::error(Code::ParseSyntax, message)
    }
}
