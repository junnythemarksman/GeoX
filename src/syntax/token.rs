//! Tokens of spec/grammar.ebnf, section 1.

use crate::diagnostics::{Diagnostic, Span};

#[derive(Clone, Debug, PartialEq)]
pub enum TokenKind {
    // Keywords.
    From,
    Filter,
    Derive,
    Select,
    Summarize,
    By,
    Sort,
    Asc,
    Desc,
    Or,
    And,
    Not,
    True,
    False,
    Null,
    /// An identifier. Its text is the source under the token span.
    Ident,
    Integer(i64),
    Float(f64),
    /// The value of a string, with escapes resolved.
    Str(String),
    // Symbols.
    Pipe,
    EqEq,
    NotEq,
    LtEq,
    GtEq,
    Lt,
    Gt,
    Assign,
    Plus,
    Minus,
    Star,
    Slash,
    LParen,
    RParen,
    Comma,
    Colon,
    /// A malformed number or string that the lexer has reported. The parser
    /// treats it as a literal.
    BadLiteral,
    /// A run of invalid characters that the lexer has reported. The parser
    /// treats it as an unexpected token and does not report it again.
    Invalid,
    /// The end of the file, with the empty span at the source length.
    Eof,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

/// The result of lexing a whole file.
#[derive(Clone, Debug, PartialEq)]
pub struct Lexed {
    /// Ordered by span, never overlapping, and always ending with one `Eof`.
    pub tokens: Vec<Token>,
    /// The span of each comment, ordered and never overlapping a token. It runs
    /// from the `#` up to the line ending or the end of the file.
    pub comments: Vec<Span>,
    /// Lexical errors, ordered by start offset.
    pub diagnostics: Vec<Diagnostic>,
}
