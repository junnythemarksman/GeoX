//! A recursive descent parser for spec/grammar.ebnf, sections 2 to 5.
//!
//! Each rule of the grammar is one method. Recursion happens only through
//! parentheses, so [`MAX_NESTING`] bounds the stack use for every input.
//! Parsing n tokens takes O(n) time and space.

use std::collections::HashMap;

use serde_json::json;

use super::ast::{
    Assignment, Call, ChainOp, CompareOp, Expr, ExprKind, Ident, NamedArg, Operation, Program,
    SortDirection, SortKey, Stage,
};
use super::lexer::lex;
use super::token::{Lexed, Token, TokenKind};
use crate::diagnostics::{Code, Diagnostic, Location, Span};

/// How deep the parentheses of groups and calls may nest.
pub const MAX_NESTING: usize = 128;

const OR: &[(TokenKind, ChainOp)] = &[(TokenKind::Or, ChainOp::Or)];
const AND: &[(TokenKind, ChainOp)] = &[(TokenKind::And, ChainOp::And)];
const ADDITIVE: &[(TokenKind, ChainOp)] = &[
    (TokenKind::Plus, ChainOp::Add),
    (TokenKind::Minus, ChainOp::Sub),
];
const MULTIPLY: &[(TokenKind, ChainOp)] = &[
    (TokenKind::Star, ChainOp::Mul),
    (TokenKind::Slash, ChainOp::Div),
];
const COMPARE: &[(TokenKind, CompareOp)] = &[
    (TokenKind::EqEq, CompareOp::Eq),
    (TokenKind::NotEq, CompareOp::NotEq),
    (TokenKind::Lt, CompareOp::Lt),
    (TokenKind::LtEq, CompareOp::LtEq),
    (TokenKind::Gt, CompareOp::Gt),
    (TokenKind::GtEq, CompareOp::GtEq),
];
const DIRECTION: &[(TokenKind, SortDirection)] = &[
    (TokenKind::Asc, SortDirection::Asc),
    (TokenKind::Desc, SortDirection::Desc),
];

/// Lexes and parses a whole program. `file` is the path that diagnostics name.
///
/// # Errors
///
/// Returns every lexical and syntactic error, ordered by start offset.
pub fn parse(source: &str, file: &str) -> Result<Program, Vec<Diagnostic>> {
    parse_tokens(source, lex(source, file), file)
}

/// Parses the tokens of `source`. They must keep the promises of [`Lexed`] and
/// [`TokenKind`], so `lexed.diagnostics` covers each `BadLiteral` and `Invalid`.
///
/// # Errors
///
/// Returns the errors of `lexed` and every syntactic error, ordered by start
/// offset.
pub fn parse_tokens(source: &str, lexed: Lexed, file: &str) -> Result<Program, Vec<Diagnostic>> {
    let mut parser = Parser {
        source,
        file,
        tokens: lexed.tokens,
        next: 0,
        depth: 0,
        expected: Vec::new(),
        colon_at: None,
        diagnostics: lexed.diagnostics,
    };
    let program = parser.program();
    let mut diagnostics = parser.diagnostics;
    match program {
        Some(program) if diagnostics.is_empty() => Ok(program),
        _ => {
            // The sort is stable, so a lexical error precedes a syntactic one
            // at the same offset.
            diagnostics.sort_by_key(|d| d.span.as_ref().map(|location| location.span.start()));
            Err(diagnostics)
        }
    }
}

/// The current stage cannot continue. The error is already reported, and the
/// parser must skip to the next `|>`.
struct Abandon;

type Parsed<T> = Result<T, Abandon>;

struct Parser<'a> {
    source: &'a str,
    file: &'a str,
    /// Ends with `Eof`, which is never consumed.
    tokens: Vec<Token>,
    /// The index of the next token.
    next: usize,
    /// The number of open parentheses, in `[0, MAX_NESTING]`.
    depth: usize,
    /// The names of all tokens that were tried at `next` without a match.
    expected: Vec<&'static str>,
    /// The index after an argument that is a single `IDENT` so far. A `:` there
    /// would have made it a named argument.
    colon_at: Option<usize>,
    diagnostics: Vec<Diagnostic>,
}

impl Parser<'_> {
    // Token access.

    fn peek(&self) -> &Token {
        &self.tokens[self.next]
    }

    fn advance(&mut self) {
        self.next += 1;
        self.expected.clear();
    }

    /// Whether the next token is `kind`. A miss is noted for the error message.
    fn at(&mut self, kind: &TokenKind) -> bool {
        let found = self.peek().kind == *kind;
        if !found {
            self.expected.push(name(kind));
        }
        found
    }

    fn eat(&mut self, kind: &TokenKind) -> bool {
        let found = self.at(kind);
        if found {
            self.advance();
        }
        found
    }

    fn eat_one_of<T: Copy>(&mut self, choices: &[(TokenKind, T)]) -> Option<T> {
        choices
            .iter()
            .find_map(|(kind, value)| self.eat(kind).then_some(*value))
    }

    fn expect(&mut self, kind: &TokenKind) -> Parsed<()> {
        if self.eat(kind) {
            Ok(())
        } else {
            Err(self.unexpected())
        }
    }

    fn start(&self) -> usize {
        self.peek().span.start()
    }

    /// The span from `start` to the end of the last consumed token.
    fn span_from(&self, start: usize) -> Span {
        Span::new(start, self.tokens[self.next - 1].span.end())
    }

    // Errors.

    fn report(&mut self, span: Span, diagnostic: Diagnostic) {
        self.diagnostics.push(Diagnostic {
            span: Some(Location {
                file: self.file.to_owned(),
                span,
            }),
            ..diagnostic
        });
    }

    /// Reports the next token, unless the lexer already did.
    fn unexpected(&mut self) -> Abandon {
        if self.colon_at == Some(self.next) {
            self.expected.push(name(&TokenKind::Colon));
        }
        let expected = std::mem::take(&mut self.expected);
        let Token { kind, span } = self.peek();
        if *kind != TokenKind::Invalid {
            let (found, span) = (name(kind), *span);
            let wanted: Vec<String> = expected.iter().map(|name| describe(name)).collect();
            let one_of = if wanted.len() > 1 { "one of " } else { "" };
            let message = format!(
                "Expected {one_of}{}, found {}.",
                wanted.join(", "),
                describe(found)
            );
            self.report(
                span,
                Diagnostic {
                    expected: Some(json!({ "tokens": expected })),
                    actual: Some(json!({ "token": found })),
                    ..Diagnostic::error(Code::ParseSyntax, message)
                },
            );
        }
        Abandon
    }

    /// Moves to the next `|>` or the end, staying put when already there.
    fn skip_stage(&mut self) {
        while !matches!(self.peek().kind, TokenKind::Pipe | TokenKind::Eof) {
            self.advance();
        }
    }

    // Program and operations.

    /// Returns `None` when the part before the first `|>` is malformed.
    fn program(&mut self) -> Option<Program> {
        let start = self.start();
        let source = self.source_clause();
        if source.is_err() {
            self.skip_stage();
        }
        let mut stages = Vec::new();
        loop {
            if self.eat(&TokenKind::Pipe) {
                self.depth = 0;
                match self.stage() {
                    Ok(stage) => stages.push(stage),
                    Err(Abandon) => self.skip_stage(),
                }
            } else if self.at(&TokenKind::Eof) {
                break;
            } else {
                self.unexpected();
                self.skip_stage();
            }
        }
        let source = source.ok()?;
        Some(Program {
            source,
            stages,
            span: self.span_from(start),
        })
    }

    fn source_clause(&mut self) -> Parsed<Ident> {
        self.expect(&TokenKind::From)?;
        self.ident()
    }

    fn stage(&mut self) -> Parsed<Stage> {
        let start = self.start();
        let operation = if self.eat(&TokenKind::Filter) {
            Operation::Filter(self.expression()?)
        } else if self.eat(&TokenKind::Derive) {
            Operation::Derive(self.assignment()?)
        } else if self.peek().kind == TokenKind::Ident
            && &self.source[start..self.peek().span.end()] == "spatial_join"
        {
            self.advance();
            Operation::SpatialJoin(self.assignment()?)
        } else if self.eat(&TokenKind::Select) {
            Operation::Select(self.comma_separated(Self::ident)?)
        } else if self.eat(&TokenKind::Summarize) {
            let aggregates = self.comma_separated(Self::assignment)?;
            self.expect(&TokenKind::By)?;
            let by = self.comma_separated(Self::ident)?;
            Operation::Summarize { aggregates, by }
        } else if self.eat(&TokenKind::Sort) {
            Operation::Sort(self.comma_separated(Self::sort_key)?)
        } else {
            return Err(self.unexpected());
        };
        Ok(Stage {
            operation,
            span: self.span_from(start),
        })
    }

    fn comma_separated<T>(&mut self, item: fn(&mut Self) -> Parsed<T>) -> Parsed<Vec<T>> {
        let mut items = vec![item(self)?];
        while self.eat(&TokenKind::Comma) {
            items.push(item(self)?);
        }
        Ok(items)
    }

    fn ident(&mut self) -> Parsed<Ident> {
        let span = self.peek().span;
        self.expect(&TokenKind::Ident)?;
        Ok(Ident {
            name: self.source[span.start()..span.end()].to_owned(),
            span,
        })
    }

    fn assignment(&mut self) -> Parsed<Assignment> {
        let start = self.start();
        let name = self.ident()?;
        self.expect(&TokenKind::Assign)?;
        let value = self.expression()?;
        Ok(Assignment {
            name,
            value,
            span: self.span_from(start),
        })
    }

    fn sort_key(&mut self) -> Parsed<SortKey> {
        let start = self.start();
        let field = self.ident()?;
        let direction = self.eat_one_of(DIRECTION);
        Ok(SortKey {
            field,
            direction,
            span: self.span_from(start),
        })
    }

    // Expressions, from the loosest to the tightest binding.

    fn expression(&mut self) -> Parsed<Expr> {
        self.chain(OR, Self::and_expr)
    }

    fn and_expr(&mut self) -> Parsed<Expr> {
        self.chain(AND, Self::not_expr)
    }

    fn not_expr(&mut self) -> Parsed<Expr> {
        self.prefix(&TokenKind::Not, ExprKind::Not, Self::compare_expr)
    }

    fn compare_expr(&mut self) -> Parsed<Expr> {
        let start = self.start();
        let left = self.additive()?;
        let Some(op) = self.eat_one_of(COMPARE) else {
            return Ok(left);
        };
        let right = self.additive()?;
        Ok(Expr {
            kind: ExprKind::Compare {
                left: Box::new(left),
                op,
                right: Box::new(right),
            },
            span: self.span_from(start),
        })
    }

    fn additive(&mut self) -> Parsed<Expr> {
        self.chain(ADDITIVE, Self::multiply)
    }

    fn multiply(&mut self) -> Parsed<Expr> {
        self.chain(MULTIPLY, Self::unary)
    }

    fn unary(&mut self) -> Parsed<Expr> {
        self.prefix(&TokenKind::Minus, ExprKind::Neg, Self::primary)
    }

    /// `operand, { operator, operand }`
    fn chain(
        &mut self,
        operators: &[(TokenKind, ChainOp)],
        operand: fn(&mut Self) -> Parsed<Expr>,
    ) -> Parsed<Expr> {
        let start = self.start();
        let first = operand(self)?;
        let mut rest = Vec::new();
        while let Some(op) = self.eat_one_of(operators) {
            rest.push((op, operand(self)?));
        }
        if rest.is_empty() {
            return Ok(first);
        }
        Ok(Expr {
            kind: ExprKind::Chain {
                first: Box::new(first),
                rest,
            },
            span: self.span_from(start),
        })
    }

    /// `[ operator ], operand`
    fn prefix(
        &mut self,
        operator: &TokenKind,
        node: fn(Box<Expr>) -> ExprKind,
        operand: fn(&mut Self) -> Parsed<Expr>,
    ) -> Parsed<Expr> {
        let start = self.start();
        if !self.eat(operator) {
            return operand(self);
        }
        let inner = operand(self)?;
        Ok(Expr {
            kind: node(Box::new(inner)),
            span: self.span_from(start),
        })
    }

    fn primary(&mut self) -> Parsed<Expr> {
        let start = self.start();
        let kind = match &mut self.tokens[self.next].kind {
            TokenKind::Integer(value) => ExprKind::Integer(*value),
            TokenKind::Float(value) => ExprKind::Float(*value),
            TokenKind::Str(value) => ExprKind::Str(std::mem::take(value)),
            TokenKind::True => ExprKind::Bool(true),
            TokenKind::False => ExprKind::Bool(false),
            // The value is never seen, because the lexical error already
            // prevents a program from being returned.
            TokenKind::BadLiteral => ExprKind::Integer(0),
            TokenKind::Ident => return self.reference(),
            TokenKind::LParen => {
                self.open_paren()?;
                let inner = self.expression()?;
                self.close_paren()?;
                return Ok(Expr {
                    kind: ExprKind::Group(Box::new(inner)),
                    span: self.span_from(start),
                });
            }
            _ => {
                self.expected
                    .extend(["IDENT", "INTEGER", "FLOAT", "STRING", "true", "false", "("]);
                return Err(self.unexpected());
            }
        };
        self.advance();
        Ok(Expr {
            kind,
            span: self.span_from(start),
        })
    }

    fn reference(&mut self) -> Parsed<Expr> {
        let name = self.ident()?;
        let start = name.span.start();
        let kind = if self.at(&TokenKind::LParen) {
            ExprKind::Call(Box::new(self.call(name)?))
        } else {
            ExprKind::Field(name.name)
        };
        Ok(Expr {
            kind,
            span: self.span_from(start),
        })
    }

    fn open_paren(&mut self) -> Parsed<()> {
        if self.depth == MAX_NESTING {
            let span = self.peek().span;
            let message = format!("Parentheses nest more than {MAX_NESTING} deep.");
            self.report(
                span,
                Diagnostic {
                    expected: Some(json!({ "max_nesting": MAX_NESTING })),
                    ..Diagnostic::error(Code::ParseSyntax, message)
                },
            );
            return Err(Abandon);
        }
        self.depth += 1;
        self.advance();
        Ok(())
    }

    fn close_paren(&mut self) -> Parsed<()> {
        self.expect(&TokenKind::RParen)?;
        self.depth -= 1;
        Ok(())
    }

    // Calls.

    /// Parses from the `(` on.
    fn call(&mut self, function: Ident) -> Parsed<Call> {
        self.open_paren()?;
        let mut call = Call {
            function,
            positional: Vec::new(),
            named: Vec::new(),
        };
        if !self.at(&TokenKind::RParen) {
            // How often each argument name has occurred in this call.
            let mut uses = HashMap::new();
            self.argument(&mut call, &mut uses)?;
            while self.eat(&TokenKind::Comma) {
                self.argument(&mut call, &mut uses)?;
            }
        }
        self.close_paren()?;
        Ok(call)
    }

    fn argument(&mut self, call: &mut Call, uses: &mut HashMap<String, usize>) -> Parsed<()> {
        let is_ident = self.peek().kind == TokenKind::Ident;
        // `Eof` follows every `Ident`, so the second token exists.
        if is_ident && self.tokens[self.next + 1].kind == TokenKind::Colon {
            let argument = self.named_arg(uses)?;
            call.named.push(argument);
            return Ok(());
        }
        if !call.named.is_empty() {
            if !starts_expression(&self.peek().kind) {
                // This is no positional argument, only an unexpected token.
                self.expect(&TokenKind::Ident)?;
            }
            let span = self.peek().span;
            self.report(
                span,
                Diagnostic::error(
                    Code::ParseSyntax,
                    "A positional argument must come before the named arguments.",
                ),
            );
        }
        if is_ident {
            self.colon_at = Some(self.next + 1);
        }
        let argument = self.expression()?;
        call.positional.push(argument);
        Ok(())
    }

    fn named_arg(&mut self, uses: &mut HashMap<String, usize>) -> Parsed<NamedArg> {
        let name = self.ident()?;
        let count = uses.entry(name.name.clone()).or_insert(0);
        *count += 1;
        // The grammar puts the error at the second use, so later uses of the
        // same name add no more errors.
        if *count == 2 {
            let message = format!("The argument `{}` is already given.", name.name);
            self.report(name.span, Diagnostic::error(Code::ParseSyntax, message));
        }
        self.expect(&TokenKind::Colon)?;
        let value = self.expression()?;
        let span = self.span_from(name.span.start());
        Ok(NamedArg { name, value, span })
    }
}

fn starts_expression(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Not
            | TokenKind::Minus
            | TokenKind::LParen
            | TokenKind::Ident
            | TokenKind::Integer(_)
            | TokenKind::Float(_)
            | TokenKind::Str(_)
            | TokenKind::True
            | TokenKind::False
            | TokenKind::BadLiteral
    )
}

/// The name of a token in structured diagnostics. It is the source text of a
/// keyword or symbol and the grammar name of any other token.
fn name(kind: &TokenKind) -> &'static str {
    match kind {
        TokenKind::From => "from",
        TokenKind::Filter => "filter",
        TokenKind::Derive => "derive",
        TokenKind::Select => "select",
        TokenKind::Summarize => "summarize",
        TokenKind::By => "by",
        TokenKind::Sort => "sort",
        TokenKind::Asc => "asc",
        TokenKind::Desc => "desc",
        TokenKind::Or => "or",
        TokenKind::And => "and",
        TokenKind::Not => "not",
        TokenKind::True => "true",
        TokenKind::False => "false",
        TokenKind::Null => "null",
        TokenKind::Ident => "IDENT",
        TokenKind::Integer(_) => "INTEGER",
        TokenKind::Float(_) => "FLOAT",
        TokenKind::Str(_) => "STRING",
        TokenKind::Pipe => "|>",
        TokenKind::EqEq => "==",
        TokenKind::NotEq => "!=",
        TokenKind::LtEq => "<=",
        TokenKind::GtEq => ">=",
        TokenKind::Lt => "<",
        TokenKind::Gt => ">",
        TokenKind::Assign => "=",
        TokenKind::Plus => "+",
        TokenKind::Minus => "-",
        TokenKind::Star => "*",
        TokenKind::Slash => "/",
        TokenKind::LParen => "(",
        TokenKind::RParen => ")",
        TokenKind::Comma => ",",
        TokenKind::Colon => ":",
        TokenKind::BadLiteral => "literal",
        TokenKind::Invalid => "invalid characters",
        TokenKind::Eof => "EOF",
    }
}

/// The wording of a token [`name`] for people.
fn describe(name: &str) -> String {
    match name {
        "IDENT" => "an identifier".into(),
        "INTEGER" => "an integer".into(),
        "FLOAT" => "a float".into(),
        "STRING" => "a string".into(),
        "literal" => "a malformed literal".into(),
        "EOF" => "the end of the file".into(),
        text => format!("`{text}`"),
    }
}
