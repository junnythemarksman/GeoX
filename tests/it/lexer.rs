//! Golden tokens, every lexical error of the grammar, and token invariants.

use std::fs;
use std::path::Path;

use geox::diagnostics::{Code, Diagnostic, Severity};
use geox::syntax::lexer::{decode, lex};
use geox::syntax::token::{Lexed, TokenKind};
use TokenKind::{
    And, Asc, Assign, BadLiteral, By, Colon, Comma, Derive, Desc, Eof, EqEq, False, Filter, Float,
    From, Gt, GtEq, Ident, Integer, Invalid, LParen, Lt, LtEq, Minus, Not, NotEq, Null, Or, Pipe,
    Plus, RParen, Select, Slash, Sort, Star, Str, Summarize, True,
};

const FILE: &str = "main.geox";

fn string(value: &str) -> TokenKind {
    Str(value.into())
}

fn error_spans(diagnostics: &[Diagnostic]) -> Vec<(usize, usize)> {
    let spans = diagnostics.iter().map(|diagnostic| {
        assert_eq!(diagnostic.code, Code::ParseSyntax);
        assert_eq!(diagnostic.severity, Severity::Error);
        let location = diagnostic
            .span
            .as_ref()
            .expect("a lexical error has a span");
        assert_eq!(location.file, FILE);
        (location.span.start(), location.span.end())
    });
    spans.collect()
}

/// Checks the invariants of `Lexed` and the relation of tokens to errors.
fn check_invariants(source: &str, lexed: &Lexed) {
    let mut previous_end = 0;
    let mut previous_kind = None;
    let mut errors = error_spans(&lexed.diagnostics).into_iter().peekable();
    let mut previous_error_end = 0;

    for (index, token) in lexed.tokens.iter().enumerate() {
        let (start, end) = (token.span.start(), token.span.end());
        assert!(previous_end <= start, "tokens overlap in {source:?}");
        let gap = source.get(previous_end..start).expect("a gap");
        if !gap.is_empty() {
            let gap = lex(gap, FILE);
            assert_eq!(gap.tokens.len(), 1, "a token was dropped in {source:?}");
            assert_eq!(gap.diagnostics, []);
        } else if previous_kind == Some(&Invalid) {
            assert_ne!(token.kind, Invalid, "a run was split in {source:?}");
        }

        let text = source.get(start..end).expect("a character boundary");
        let is_last = index + 1 == lexed.tokens.len();
        assert_eq!(token.kind == Eof, is_last, "{source:?}");
        if is_last {
            assert_eq!((start, end), (source.len(), source.len()));
        } else {
            assert!(!text.is_empty(), "an empty token in {source:?}");
            let alone = lex(text, FILE);
            assert_eq!(alone.tokens.len(), 2, "{text:?} in {source:?}");
            assert_eq!(alone.tokens[0].kind, token.kind, "{text:?} in {source:?}");
        }

        // Each error lies in exactly one BadLiteral or Invalid token, and each
        // such token holds at least one error.
        let mut count = 0;
        while let Some((error_start, error_end)) = errors.next_if(|error| error.0 < end) {
            assert!(start <= error_start && error_start < error_end && error_end <= end);
            assert!(previous_error_end <= error_start, "errors overlap");
            assert!(source.get(error_start..error_end).is_some());
            previous_error_end = error_end;
            count += 1;
        }
        let is_reported = matches!(token.kind, BadLiteral | Invalid);
        assert_eq!(count > 0, is_reported, "{text:?} in {source:?}");

        previous_end = end;
        previous_kind = Some(&token.kind);
    }
    assert_eq!(errors.next(), None, "an error is outside all tokens");
}

/// Tokens and comments cover everything but whitespace, in order.
fn check_comments(source: &str, lexed: &Lexed) {
    let tokens = lexed.tokens.iter().map(|token| (token.span, false));
    let comments = lexed.comments.iter().map(|span| (*span, true));
    let mut items: Vec<_> = tokens.chain(comments).collect();
    items.sort_by_key(|(span, _)| (span.start(), span.end()));
    let mut previous_end = 0;
    for (span, is_comment) in items {
        let gap = &source[previous_end..span.start()];
        let is_space = |c| matches!(c, ' ' | '\t' | '\r' | '\n');
        assert!(
            gap.chars().all(is_space),
            "{gap:?} was dropped in {source:?}"
        );
        if is_comment {
            let text = &source[span.start()..span.end()];
            assert!(text.starts_with('#') && !text.contains(['\r', '\n']));
            let rest = &source[span.end()..];
            assert!(rest.is_empty() || rest.starts_with(['\r', '\n']));
        }
        previous_end = span.end();
    }
}

fn lex_checked(source: &str) -> Lexed {
    let lexed = lex(source, FILE);
    check_comments(source, &lexed);
    check_invariants(source, &lexed);
    lexed
}

/// Asserts the tokens before `Eof`, as kinds and source texts, and the errors.
#[track_caller]
fn assert_lexes(source: &str, tokens: &[(TokenKind, &str)], errors: &[(usize, usize)]) {
    let lexed = lex_checked(source);
    let actual: Vec<_> = lexed.tokens[..lexed.tokens.len() - 1]
        .iter()
        .map(|token| {
            let text = &source[token.span.start()..token.span.end()];
            (token.kind.clone(), text)
        })
        .collect();
    assert_eq!(actual, tokens, "tokens of {source:?}");
    assert_eq!(error_spans(&lexed.diagnostics), errors, "{source:?}");
}

fn example(path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    let bytes = fs::read(path).expect("the example exists");
    decode(&bytes, FILE).expect("valid UTF-8").to_owned()
}

#[test]
fn golden_first_program() {
    let source = "from pings\r\n|> filter lat >= -1.5 # 緯度\r\n|> sort lon desc";
    let lexed = lex_checked(source);
    let actual: Vec<_> = lexed
        .tokens
        .into_iter()
        .map(|token| (token.kind, token.span.start(), token.span.end()))
        .collect();
    assert_eq!(
        actual,
        [
            (From, 0, 4),
            (Ident, 5, 10),
            (Pipe, 12, 14),
            (Filter, 15, 21),
            (Ident, 22, 25),
            (GtEq, 26, 28),
            (Minus, 29, 30),
            (Float(1.5), 30, 33),
            (Pipe, 44, 46),
            (Sort, 47, 51),
            (Ident, 52, 55),
            (Desc, 56, 60),
            (Eof, 60, 60),
        ]
    );
    assert_eq!(lexed.diagnostics, []);
}

#[test]
fn sources_without_tokens() {
    for source in [
        "",
        " \t\n\r\n",
        "#",
        "# a\tb\u{0}\u{7f}|> \" 緯度",
        "#a\r\n#b\n",
    ] {
        assert_lexes(source, &[], &[]);
    }
}

#[test]
fn keywords_are_whole_lowercase_words() {
    let keywords = [
        ("from", From),
        ("filter", Filter),
        ("derive", Derive),
        ("select", Select),
        ("summarize", Summarize),
        ("by", By),
        ("sort", Sort),
        ("asc", Asc),
        ("desc", Desc),
        ("or", Or),
        ("and", And),
        ("not", Not),
        ("true", True),
        ("false", False),
        ("null", Null),
    ];
    for (word, kind) in keywords {
        assert_lexes(word, &[(kind, word)], &[]);
        for ident in [word.to_uppercase(), format!("{word}_"), format!("{word}1")] {
            assert_lexes(&ident, &[(Ident, &ident)], &[]);
        }
    }
    for ident in ["_", "_9", "h3", "is_present", "Z", "count"] {
        assert_lexes(ident, &[(Ident, ident)], &[]);
    }
}

#[test]
fn symbols_take_the_longest_match() {
    assert_lexes(
        "|>==!=<=>=<>=+-*/(),:",
        &[
            (Pipe, "|>"),
            (EqEq, "=="),
            (NotEq, "!="),
            (LtEq, "<="),
            (GtEq, ">="),
            (Lt, "<"),
            (GtEq, ">="),
            (Plus, "+"),
            (Minus, "-"),
            (Star, "*"),
            (Slash, "/"),
            (LParen, "("),
            (RParen, ")"),
            (Comma, ","),
            (Colon, ":"),
        ],
        &[],
    );
    assert_lexes("===", &[(EqEq, "=="), (Assign, "=")], &[]);
    assert_lexes("> =", &[(Gt, ">"), (Assign, "=")], &[]);
}

#[test]
fn numbers() {
    let floats = [
        ("0.25", 0.25),
        ("0e0", 0.0),
        ("1e5", 1e5),
        ("1E+5", 1e5),
        ("2.5E-03", 0.0025),
        ("1.7976931348623157e308", f64::MAX),
        // Above f64::MAX but nearer to it than to the next power of two.
        ("1.7976931348623158e308", f64::MAX),
        // Halfway between two values, so the even one wins.
        ("9007199254740993.0", 9_007_199_254_740_992.0),
        ("5e-324", 5e-324),
        ("1e-999", 0.0),
        ("0e99999999999999999999", 0.0),
    ];
    for (text, value) in floats {
        assert_lexes(text, &[(Float(value), text)], &[]);
    }
    for (text, value) in [("0", 0), ("10", 10), ("9223372036854775807", i64::MAX)] {
        assert_lexes(text, &[(Integer(value), text)], &[]);
    }
    assert_lexes("-1", &[(Minus, "-"), (Integer(1), "1")], &[]);
}

#[test]
fn long_floats_preserve_their_scale_and_rounding() {
    let zeros = "0".repeat(1_000_000);
    for (text, value) in [
        (format!("0.{zeros}181e1000003"), 181.0),
        (format!("45{zeros}E-1000000"), 45.0),
        (format!("0.{zeros}5e999677"), 5e-324),
    ] {
        let lexed = lex(&text, FILE);
        assert_eq!(lexed.tokens[0].kind, Float(value));
    }

    // Midpoint between adjacent Float64 values, then just above the tie.
    let zeros = &zeros[..65_000];
    let tie = format!("9007199254740993.{zeros}");
    assert_eq!(
        lex(&tie, FILE).tokens[0].kind,
        Float(9_007_199_254_740_992.0)
    );
    let above = format!("{tie}1");
    assert_eq!(
        lex(&above, FILE).tokens[0].kind,
        Float(9_007_199_254_740_994.0)
    );

    let huge = "9".repeat(65_000);
    for text in [format!("0e{huge}"), format!("1e-{huge}")] {
        assert_eq!(lex(&text, FILE).tokens[0].kind, Float(0.0));
    }
    let overflow = format!("1e{huge}");
    assert_lexes(
        &overflow,
        &[(BadLiteral, &overflow)],
        &[(0, overflow.len())],
    );
}

#[test]
fn padding_decimals_preserves_the_float64_value() {
    let zeros = "0".repeat(65_000);
    for short in [
        "0.1",
        "180.00000000000003",
        "9007199254740995.0",
        "1.7976931348623158e308",
        "1.7976931348623159e308",
        "2.2250738585072014e-308",
        "2.2250738585072011e-308",
        "2.4703282292062327e-324",
        "2.4703282292062328e-324",
    ] {
        let (mantissa, exponent) = short.split_once('e').unwrap_or((short, "0"));
        let padded = format!("{mantissa}{zeros}e{exponent}");
        let expected = short.parse::<f64>().unwrap();
        let expected = if expected.is_finite() {
            Float(expected)
        } else {
            BadLiteral
        };
        assert_eq!(lex(&padded, FILE).tokens[0].kind, expected, "{short}");
    }
}

#[test]
fn malformed_numbers_cover_the_word_characters_after_them() {
    for text in [
        "10km",
        "007",
        "1_000",
        "1e",
        "1_",
        "0x1F",
        "1.5m",
        "1e5x",
        "1.5e",
        // Out of range as well, but one number gives one error.
        "9223372036854775808km",
        "1e999km",
    ] {
        assert_lexes(text, &[(BadLiteral, text)], &[(0, text.len())]);
    }
    assert_lexes("1e+", &[(BadLiteral, "1e"), (Plus, "+")], &[(0, 2)]);
    assert_lexes(
        "00.5",
        &[(BadLiteral, "00"), (Invalid, "."), (Integer(5), "5")],
        &[(0, 2), (2, 3)],
    );
}

#[test]
fn a_dot_needs_digits_on_both_sides() {
    assert_lexes("1.", &[(Integer(1), "1"), (Invalid, ".")], &[(1, 2)]);
    assert_lexes(
        "1.e5",
        &[(Integer(1), "1"), (Invalid, "."), (Ident, "e5")],
        &[(1, 2)],
    );
    assert_lexes(
        "1.2.3",
        &[(Float(1.2), "1.2"), (Invalid, "."), (Integer(3), "3")],
        &[(3, 4)],
    );
}

#[test]
fn numbers_out_of_range() {
    let long = "9".repeat(400);
    let long_float = format!("{long}.0");
    for text in [
        "9223372036854775808",
        &long,
        &long_float,
        "1e999",
        "1.7976931348623159e308",
        "1e99999999999999999999",
    ] {
        assert_lexes(text, &[(BadLiteral, text)], &[(0, text.len())]);
    }
}

#[test]
fn strings_resolve_escapes() {
    let cases = [
        (r#""""#, ""),
        (r#""a # |> b""#, "a # |> b"),
        (r#""\"\\\n\r\t""#, "\"\\\n\r\t"),
        (
            "\"é緯𝄞\u{80}\u{2028}\u{feff}\"",
            "é緯𝄞\u{80}\u{2028}\u{feff}",
        ),
    ];
    for (text, value) in cases {
        assert_lexes(text, &[(string(value), text)], &[]);
    }
    assert_lexes(
        r#""a""b""#,
        &[(string("a"), r#""a""#), (string("b"), r#""b""#)],
        &[],
    );
}

#[test]
fn a_closed_string_reports_each_error_in_it() {
    let text = "\"\\q\u{0}\\é\u{7f}\u{1f}\\n\"";
    let errors = [(1, 3), (3, 4), (4, 7), (7, 8), (8, 9)];
    assert_lexes(text, &[(BadLiteral, text)], &errors);
    // The control character belongs to the unknown escape.
    assert_lexes("\"\\\t\"", &[(BadLiteral, "\"\\\t\"")], &[(1, 3)]);
}

#[test]
fn an_unterminated_string_hides_the_errors_in_it() {
    for text in ["\"", "\"緯", "\"a\\", "\"a\\\"", "\"\\q\t"] {
        assert_lexes(text, &[(BadLiteral, text)], &[(0, text.len())]);
        for newline in ["\n", "\r\n"] {
            let source = format!("{text}{newline}x");
            let tokens = [(BadLiteral, text), (Ident, "x")];
            assert_lexes(&source, &tokens, &[(0, text.len())]);
        }
    }
    // Errors before the string stay.
    assert_lexes(
        "\"\\q\" \"\\q",
        &[(BadLiteral, "\"\\q\""), (BadLiteral, "\"\\q")],
        &[(1, 3), (5, 8)],
    );
    // A lone carriage return ends the string and is an error of its own.
    assert_lexes(
        "\"a\rb",
        &[(BadLiteral, "\"a"), (Invalid, "\r"), (Ident, "b")],
        &[(0, 2), (2, 3)],
    );
}

#[test]
fn invalid_characters_form_the_longest_run() {
    let runs = [
        "&&",
        ".",
        "緯度",
        "\u{feff}",
        "\u{0}\u{7f}",
        "|",
        "||",
        "!",
        "\u{a0}\\'",
    ];
    for run in runs {
        assert_lexes(run, &[(Invalid, run)], &[(0, run.len())]);
        // Everything that can start a token, whitespace or a comment ends it.
        for next in [
            "|>", "!=", "x", "_", "1", "\"\"", "(", " ", "\t", "\n", "\r\n", "#",
        ] {
            let source = format!("{run}{next}");
            let lexed = lex_checked(&source);
            assert_eq!(
                error_spans(&lexed.diagnostics),
                [(0, run.len())],
                "{source:?}"
            );
        }
    }
    assert_lexes("é é", &[(Invalid, "é"), (Invalid, "é")], &[(0, 2), (3, 5)]);
}

#[test]
fn a_carriage_return_must_precede_a_line_feed() {
    assert_lexes("\r", &[(Invalid, "\r")], &[(0, 1)]);
    assert_lexes(
        "a\r\r\nb",
        &[(Ident, "a"), (Invalid, "\r"), (Ident, "b")],
        &[(1, 2)],
    );
    assert_lexes("#é\rb", &[(Invalid, "\r"), (Ident, "b")], &[(3, 4)]);
}

/// The lexical errors of `spec/examples/README.md`, with the text at each span.
const LEXICAL_EXAMPLES: [(&str, usize, usize, &str); 12] = [
    ("unit-suffix.geox", 29, 33, "10km"),
    ("leading-zero.geox", 28, 31, "007"),
    ("missing-integer-part.geox", 28, 29, "."),
    ("integer-out-of-range.geox", 27, 46, "9223372036854775808"),
    ("float-out-of-range.geox", 27, 32, "1e999"),
    ("unterminated-string.geox", 28, 33, "\"open"),
    ("unknown-escape.geox", 30, 32, "\\q"),
    ("tab-in-string.geox", 30, 31, "\t"),
    ("invalid-characters.geox", 35, 37, "&&"),
    ("non-ascii-identifier.geox", 21, 27, "緯度"),
    ("lone-carriage-return.geox", 17, 18, "\r"),
    ("byte-order-mark.geox", 0, 3, "\u{feff}"),
];

#[test]
fn invalid_examples_with_a_lexical_error() {
    for (name, start, end, text) in LEXICAL_EXAMPLES {
        let source = example(&format!("spec/examples/invalid/{name}"));
        let lexed = lex_checked(&source);
        assert_eq!(error_spans(&lexed.diagnostics), [(start, end)], "{name}");
        assert_eq!(&source[start..end], text, "{name}");
    }
}

#[test]
fn all_other_examples_have_no_lexical_error() {
    let mut checked = 0;
    for directory in ["spec/examples/valid", "spec/examples/invalid"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(directory);
        for entry in fs::read_dir(path).expect("the directory exists") {
            let name = entry.expect("a directory entry").file_name();
            let name = name.to_str().expect("a UTF-8 name");
            if LEXICAL_EXAMPLES.iter().any(|example| example.0 == name) {
                continue;
            }
            let lexed = lex_checked(&example(&format!("{directory}/{name}")));
            assert_eq!(lexed.diagnostics, [], "{name}");
            checked += 1;
        }
    }
    assert!(checked > 0);
}

#[test]
fn decode_reports_the_first_byte_that_fails() {
    assert_eq!(decode("緯度\r\n".as_bytes(), FILE), Ok("緯度\r\n"));
    assert_eq!(decode(b"", FILE), Ok(""));
    let cases: [(&[u8], usize); 6] = [
        (b"\xff", 0),
        (b"ab\x80\xff", 2),
        // A sequence that the end of the file or another character cuts short.
        (b"\xe7\xb7\xaf\xe5\xba", 3),
        (b"a\xe5\xbab", 1),
        // An overlong form and a surrogate.
        (b"a\xc0\xaf", 1),
        (b"a\xed\xa0\x80", 1),
    ];
    for (bytes, offset) in cases {
        let error = decode(bytes, FILE).expect_err("the bytes are not UTF-8");
        assert_eq!(error_spans(&[error]), [(offset, offset + 1)], "{bytes:?}");
    }
}

/// The SplitMix64 generator, so that every run sees the same inputs.
struct Random(u64);

impl Random {
    /// A value in `[0, bound)` for a small positive `bound`.
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^= mixed >> 31;
        usize::try_from(mixed % bound as u64).expect("below a usize bound")
    }
}

#[test]
fn random_input_keeps_the_invariants() {
    // Pieces that start, end or break tokens when they meet.
    let pieces = [
        "from",
        "by",
        "x",
        "_",
        "e",
        "E",
        "0",
        "1",
        "9",
        ".",
        "+",
        "-",
        "|",
        ">",
        "|>",
        "=",
        "!",
        "<",
        "*",
        "/",
        "(",
        ")",
        ",",
        ":",
        "\"",
        "\"",
        "\\",
        "n",
        "q",
        "#",
        " ",
        "\t",
        "\n",
        "\r",
        "\r\n",
        "\u{0}",
        "\u{7f}",
        "&",
        "é",
        "緯",
        "𝄞",
        "\u{feff}",
        "9223372036854775807",
        "1e308",
    ];
    let mut random = Random(6);
    for _ in 0..20_000 {
        let length = random.below(24);
        let source: String = (0..length)
            .map(|_| pieces[random.below(pieces.len())])
            .collect();
        lex_checked(&source);
    }
}

#[test]
fn random_bytes_never_panic() {
    let mut random = Random(7);
    for _ in 0..20_000 {
        let length = random.below(16);
        let bytes: Vec<u8> = (0..length)
            .map(|_| u8::try_from(random.below(256)).expect("below 256"))
            .collect();
        match decode(&bytes, FILE) {
            Ok(source) => check_invariants(source, &lex(source, FILE)),
            Err(error) => {
                let (start, end) = error_spans(&[error])[0];
                assert!(std::str::from_utf8(&bytes[..start]).is_ok());
                assert!(std::str::from_utf8(&bytes[..end]).is_err());
            }
        }
        lex_checked(&String::from_utf8_lossy(&bytes));
    }
}

/// Quadratic work on any of these inputs would take minutes, not seconds.
#[test]
fn long_repetitive_input_finishes() {
    for piece in [
        "\"", "\"\" ", "\"\\q", "\"\\q\"", "&", "& ", "\r", "|", "#", "1", "1.", "1e", "a", "\\",
        "緯",
    ] {
        let source = piece.repeat(200_000);
        let lexed = lex(&source, FILE);
        assert_eq!(lexed.tokens.last().map(|token| &token.kind), Some(&Eof));
    }
}
