//! The canonical layout of spec/grammar.ebnf, section 7.
//!
//! The formatter copies every token and comment in order and chooses only the
//! whitespace between them. The output therefore parses to the same tree, and
//! no code here walks the tree or recurses.

use super::lexer::lex;
use super::parser::parse;
use super::token::{Lexed, TokenKind};
use crate::diagnostics::Diagnostic;

/// Starts every line that continues a stage after a comment.
const INDENT: &str = "    ";

/// Returns `source` in the canonical layout. `file` is the path that
/// diagnostics name.
///
/// Formatting the result again returns it unchanged. Takes O(n) time and space
/// for n bytes of source.
///
/// # Errors
///
/// Returns the errors of [`parse`] when `source` is not a program.
pub fn format(source: &str, file: &str) -> Result<String, Vec<Diagnostic>> {
    parse(source, file)?;
    let Lexed {
        tokens, comments, ..
    } = lex(source, file);

    let mut layout = Layout {
        source,
        output: String::with_capacity(source.len()),
        previous_end: 0,
    };
    let mut comments = comments.into_iter().peekable();
    // What came before the current token.
    let mut previous = &TokenKind::Eof;
    let mut after_unary_minus = false;

    for token in &tokens {
        let kind = &token.kind;
        let starts_line = matches!(kind, TokenKind::From | TokenKind::Pipe | TokenKind::Eof);
        let indent = if starts_line { "" } else { INDENT };

        let mut after_comment = false;
        while let Some(comment) = comments.next_if(|c| c.start() < token.span.start()) {
            if layout.newlines_before(comment.start()) == 0 {
                layout.space();
            } else {
                layout.new_line(comment.start(), indent);
            }
            let text = &source[comment.start()..comment.end()];
            layout.push(text.trim_end_matches([' ', '\t']), comment.end());
            after_comment = true;
        }

        if *kind == TokenKind::Eof {
            break;
        }
        if starts_line || after_comment {
            layout.new_line(token.span.start(), indent);
        } else if !after_unary_minus && has_space_between(previous, kind) {
            layout.space();
        }
        layout.push(
            &source[token.span.start()..token.span.end()],
            token.span.end(),
        );
        after_unary_minus = *kind == TokenKind::Minus && !ends_operand(previous);
        previous = kind;
    }
    layout.output.push('\n');
    Ok(layout.output)
}

struct Layout<'a> {
    source: &'a str,
    output: String,
    /// The end in `source` of the last token or comment that was copied.
    previous_end: usize,
}

impl Layout<'_> {
    /// Counts the line breaks between the last copied item and `start`, where
    /// the next item starts. Only whitespace lies between the two.
    fn newlines_before(&self, start: usize) -> usize {
        self.source[self.previous_end..start].matches('\n').count()
    }

    /// Adds a space, except at the start of the file.
    fn space(&mut self) {
        if !self.output.is_empty() {
            self.output.push(' ');
        }
    }

    /// Starts the line of the item at `start`, except at the start of the
    /// file. A blank line in the source is kept where there is no indent.
    fn new_line(&mut self, start: usize, indent: &str) {
        if self.output.is_empty() {
            return;
        }
        self.output.push('\n');
        if indent.is_empty() && self.newlines_before(start) > 1 {
            self.output.push('\n');
        }
        self.output.push_str(indent);
    }

    /// Copies an item that ends at `end` in the source.
    fn push(&mut self, text: &str, end: usize) {
        self.output.push_str(text);
        self.previous_end = end;
    }
}

/// Whether a space separates two tokens on one line. The caller handles a
/// unary minus.
fn has_space_between(previous: &TokenKind, next: &TokenKind) -> bool {
    match (previous, next) {
        (TokenKind::LParen, _)
        | (_, TokenKind::RParen | TokenKind::Comma | TokenKind::Colon)
        // In a program, only a function name comes directly before a `(`.
        | (TokenKind::Ident, TokenKind::LParen) => false,
        _ => true,
    }
}

/// Whether an operand can end with this token. A minus after it is binary, and
/// any other minus is unary.
fn ends_operand(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Ident
            | TokenKind::Integer(_)
            | TokenKind::Float(_)
            | TokenKind::Str(_)
            | TokenKind::True
            | TokenKind::False
            | TokenKind::RParen
    )
}
