//! The parser on hand-built tokens: tree shape, spans, errors and recovery.

use geox::diagnostics::{Code, Diagnostic, Location, Span};
use geox::syntax::ast::{Expr, ExprKind, Operation, Program, SortDirection};
use geox::syntax::parser::{parse_tokens, MAX_NESTING};
use geox::syntax::token::{Lexed, Token, TokenKind};
use serde_json::json;

const FILE: &str = "test.geox";

fn kind(word: &str) -> TokenKind {
    use TokenKind::*;
    match word {
        "from" => From,
        "filter" => Filter,
        "derive" => Derive,
        "select" => Select,
        "summarize" => Summarize,
        "by" => By,
        "sort" => Sort,
        "asc" => Asc,
        "desc" => Desc,
        "or" => Or,
        "and" => And,
        "not" => Not,
        "true" => True,
        "false" => False,
        "null" => Null,
        "|>" => Pipe,
        "==" => EqEq,
        "!=" => NotEq,
        "<=" => LtEq,
        ">=" => GtEq,
        "<" => Lt,
        ">" => Gt,
        "=" => Assign,
        "+" => Plus,
        "-" => Minus,
        "*" => Star,
        "/" => Slash,
        "(" => LParen,
        ")" => RParen,
        "," => Comma,
        ":" => Colon,
        "10km" => BadLiteral,
        "&&" => Invalid,
        _ if word.starts_with('"') => Str(word.trim_matches('"').to_owned()),
        _ if word.starts_with(|c: char| c.is_ascii_digit()) => match word.parse() {
            Ok(value) => Integer(value),
            Err(_) => Float(word.parse().unwrap()),
        },
        _ => Ident,
    }
}

/// Makes one token of each word between spaces. `10km` stands for any bad
/// literal and `&&` for any run of invalid characters.
fn tokens(source: &str) -> Lexed {
    let mut lexed = Lexed {
        tokens: Vec::new(),
        comments: Vec::new(),
        diagnostics: Vec::new(),
    };
    let mut offset = 0;
    for word in source.split(' ') {
        let span = Span::new(offset, offset + word.len());
        offset = span.end() + 1;
        if word.is_empty() {
            continue;
        }
        let kind = kind(word);
        if matches!(kind, TokenKind::BadLiteral | TokenKind::Invalid) {
            lexed.diagnostics.push(Diagnostic {
                span: Some(Location {
                    file: FILE.into(),
                    span,
                }),
                ..Diagnostic::error(Code::ParseSyntax, "lexical")
            });
        }
        lexed.tokens.push(Token { kind, span });
    }
    lexed.tokens.push(Token {
        kind: TokenKind::Eof,
        span: Span::new(source.len(), source.len()),
    });
    lexed
}

fn parse(source: &str) -> Result<Program, Vec<Diagnostic>> {
    parse_tokens(source, tokens(source), FILE)
}

fn span(diagnostic: &Diagnostic) -> Span {
    diagnostic.span.as_ref().unwrap().span
}

/// The start offset and the text of each error.
fn errors(source: &str) -> Vec<(usize, &str)> {
    let diagnostics = parse(source).expect_err(source);
    assert!(!diagnostics.is_empty(), "{source}");
    diagnostics
        .iter()
        .map(|d| {
            assert_eq!(d.code, Code::ParseSyntax);
            assert_eq!(d.span.as_ref().unwrap().file, FILE);
            (span(d).start(), &source[span(d).start()..span(d).end()])
        })
        .collect()
}

fn error_texts(source: &str) -> Vec<&str> {
    errors(source).into_iter().map(|(_, text)| text).collect()
}

/// Writes the grouping of an expression. Brackets mark groups of the source and
/// parentheses mark every other compound node.
fn show(expr: &Expr) -> String {
    match &expr.kind {
        ExprKind::Integer(value) => value.to_string(),
        ExprKind::Float(value) => format!("{value:?}"),
        ExprKind::Str(value) => format!("{value:?}"),
        ExprKind::Bool(value) => value.to_string(),
        ExprKind::Field(name) => name.clone(),
        ExprKind::Group(inner) => format!("[{}]", show(inner)),
        ExprKind::Neg(inner) => format!("(- {})", show(inner)),
        ExprKind::Not(inner) => format!("(not {})", show(inner)),
        ExprKind::Compare { left, op, right } => {
            format!("({} {op:?} {})", show(left), show(right))
        }
        ExprKind::Chain { first, rest } => rest.iter().fold(show(first), |left, (op, right)| {
            format!("({left} {op:?} {})", show(right))
        }),
        ExprKind::Call(call) => {
            let positional = call.positional.iter().map(show);
            let named = call.named.iter();
            let named = named.map(|a| format!("{}: {}", a.name.name, show(&a.value)));
            let arguments: Vec<String> = positional.chain(named).collect();
            format!("{}({})", call.function.name, arguments.join(", "))
        }
    }
}

fn filter(source: &str) -> Expr {
    let program = parse(&format!("from t |> filter {source}")).expect(source);
    match program.stages.into_iter().next().unwrap().operation {
        Operation::Filter(expr) => expr,
        other => panic!("{other:?}"),
    }
}

#[track_caller]
fn assert_shape(source: &str, shape: &str) {
    assert_eq!(show(&filter(source)), shape, "{source}");
}

#[test]
fn precedence_rises_from_or_to_unary_minus() {
    assert_shape(
        "not a == b or a < 1 + 2 * - b and b > 0",
        "((not (a Eq b)) Or ((a Lt (1 Add (2 Mul (- b)))) And (b Gt 0)))",
    );
    assert_shape("a * b + c / d", "((a Mul b) Add (c Div d))");
    assert_shape("- a * b", "((- a) Mul b)");
    assert_shape("not a and not b", "((not a) And (not b))");
    assert_shape("a + b >= c - d", "((a Add b) GtEq (c Sub d))");
}

#[test]
fn chains_group_to_the_left() {
    assert_shape("a - b + c - d", "(((a Sub b) Add c) Sub d)");
    assert_shape("a / b * c", "((a Div b) Mul c)");
    assert_shape("a or b or c", "((a Or b) Or c)");
    assert_shape("a and b and c", "((a And b) And c)");
}

#[test]
fn parentheses_override_precedence_and_stay_in_the_tree() {
    assert_shape("a - ( b - c )", "(a Sub [(b Sub c)])");
    assert_shape("not ( a or b )", "(not [(a Or b)])");
    assert_shape("( a == b ) == ( not c )", "([(a Eq b)] Eq [(not c)])");
    assert_shape("- ( - a )", "(- [(- a)])");
}

#[test]
fn literals_references_and_calls() {
    assert_shape("7", "7");
    assert_shape("2.5", "2.5");
    assert_shape("\"x\"", "\"x\"");
    assert_shape("true != false", "(true NotEq false)");
    assert_shape("f ( )", "f()");
    assert_shape("f ( a )", "f(a)");
    assert_shape(
        "f ( g ( x : a ) , b , y : not c , z : 1 + 1 )",
        "f(g(x: a), b, y: (not c), z: (1 Add 1))",
    );
    // The same name may occur in different calls.
    assert_shape("f ( x : g ( x : 1 ) )", "f(x: g(x: 1))");
}

#[test]
fn every_operation() {
    let source =
        "from t |> derive x = a |> select a , b |> summarize n = f ( ) , m = f ( a ) by a , b \
         |> sort a , b asc , n desc";
    let program = parse(source).unwrap();
    assert_eq!(program.source.name, "t");
    let [derive, select, summarize, sort] = &program.stages[..] else {
        panic!("{program:?}");
    };

    let Operation::Derive(assignment) = &derive.operation else {
        panic!("{derive:?}");
    };
    assert_eq!(assignment.name.name, "x");
    assert_eq!(show(&assignment.value), "a");

    let names = |idents: &[geox::syntax::ast::Ident]| -> Vec<String> {
        idents.iter().map(|i| i.name.clone()).collect()
    };
    let Operation::Select(fields) = &select.operation else {
        panic!("{select:?}");
    };
    assert_eq!(names(fields), ["a", "b"]);

    let Operation::Summarize { aggregates, by } = &summarize.operation else {
        panic!("{summarize:?}");
    };
    assert_eq!(aggregates[0].name.name, "n");
    assert_eq!(show(&aggregates[1].value), "f(a)");
    assert_eq!(names(by), ["a", "b"]);

    let Operation::Sort(keys) = &sort.operation else {
        panic!("{sort:?}");
    };
    let keys: Vec<_> = keys
        .iter()
        .map(|k| (k.field.name.as_str(), k.direction))
        .collect();
    assert_eq!(
        keys,
        [
            ("a", None),
            ("b", Some(SortDirection::Asc)),
            ("n", Some(SortDirection::Desc)),
        ]
    );
}

#[test]
fn spans_run_from_the_first_to_the_last_token() {
    let source = "  from t |> filter ( a ) + f ( x : - 1 ) < 2  |> sort a desc , b  ";
    let program = parse(source).unwrap();
    let text = |span: Span| &source[span.start()..span.end()];
    assert_eq!(text(program.span), source.trim());
    assert_eq!(text(program.source.span), "t");
    assert_eq!(
        text(program.stages[0].span),
        "filter ( a ) + f ( x : - 1 ) < 2"
    );
    assert_eq!(text(program.stages[1].span), "sort a desc , b");

    let Operation::Filter(condition) = &program.stages[0].operation else {
        panic!();
    };
    assert_eq!(text(condition.span), "( a ) + f ( x : - 1 ) < 2");
    let ExprKind::Compare { left, right, .. } = &condition.kind else {
        panic!();
    };
    assert_eq!(text(left.span), "( a ) + f ( x : - 1 )");
    assert_eq!(text(right.span), "2");
    let ExprKind::Chain { first, rest } = &left.kind else {
        panic!();
    };
    assert_eq!(text(first.span), "( a )");
    let ExprKind::Group(inner) = &first.kind else {
        panic!();
    };
    assert_eq!(text(inner.span), "a");
    assert_eq!(text(rest[0].1.span), "f ( x : - 1 )");
    let ExprKind::Call(call) = &rest[0].1.kind else {
        panic!();
    };
    assert_eq!(text(call.function.span), "f");
    assert_eq!(text(call.named[0].name.span), "x");
    assert_eq!(text(call.named[0].span), "x : - 1");
    assert_eq!(text(call.named[0].value.span), "- 1");

    let Operation::Sort(keys) = &program.stages[1].operation else {
        panic!();
    };
    assert_eq!(text(keys[0].span), "a desc");
    assert_eq!(text(keys[1].span), "b");
}

#[test]
fn unexpected_tokens() {
    for (source, offset, text) in [
        ("", 0, ""),
        ("t", 0, "t"),
        ("from", 4, ""),
        ("from filter", 5, "filter"),
        ("from t t", 7, "t"),
        ("from t |>", 9, ""),
        ("from t |> Filter a", 10, "Filter"),
        ("from t |> filter", 16, ""),
        ("from t |> filter null", 17, "null"),
        ("from t |> filter a = 0", 19, "="),
        ("from t |> filter 0 < a < 1", 23, "<"),
        ("from t |> filter a == not b", 22, "not"),
        ("from t |> filter not not a", 21, "not"),
        ("from t |> filter - - a", 19, "-"),
        ("from t |> filter ( )", 19, ")"),
        ("from t |> filter a )", 19, ")"),
        ("from t |> filter ( a ) ( b )", 23, "("),
        ("from t |> filter 1 ( a )", 19, "("),
        ("from t |> filter a : b", 19, ":"),
        ("from t |> filter ( a : b )", 21, ":"),
        ("from t |> filter f ( a b )", 23, "b"),
        ("from t |> filter f ( a , )", 25, ")"),
        ("from t |> filter f ( , a )", 21, ","),
        ("from t |> filter f ( x : 1 , )", 29, ")"),
        ("from t |> filter f ( x : )", 25, ")"),
        ("from t |> filter f ( by : 1 )", 21, "by"),
        ("from t |> filter f ( a", 22, ""),
        ("from t |> derive a = 1 , b = 2", 23, ","),
        ("from t |> derive by = a", 17, "by"),
        ("from t |> select f ( a )", 19, "("),
        ("from t |> select a ,", 20, ""),
        ("from t |> summarize by a", 20, "by"),
        ("from t |> summarize n = f ( )", 29, ""),
        ("from t |> summarize n = f ( ) , by a", 32, "by"),
        ("from t |> sort a asc desc", 21, "desc"),
        ("from t |> sort - a", 15, "-"),
    ] {
        assert_eq!(errors(source), [(offset, text)], "{source}");
    }
}

#[test]
fn an_unexpected_token_lists_what_was_expected() {
    let error = |source: &str| parse(source).unwrap_err().remove(0);

    let e = error("from t |> summarize n = 1 |> sort n");
    let continuations =
        json!(["*", "/", "+", "-", "==", "!=", "<", "<=", ">", ">=", "and", "or", ",", "by"]);
    assert_eq!(e.expected, Some(json!({ "tokens": continuations })));
    assert_eq!(e.actual, Some(json!({ "token": "|>" })));

    let e = error("from 1");
    assert_eq!(e.message, "Expected an identifier, found an integer.");
    let e = error("from t t");
    assert_eq!(
        e.message,
        "Expected one of `|>`, the end of the file, found an identifier."
    );

    let e = error("from t |> filter f ( x : 1 , )");
    assert_eq!(e.message, "Expected an identifier, found `)`.");

    // A single identifier could still have become an argument name.
    let lists_colon = |source: &str| {
        let expected = error(source).expected.unwrap();
        expected["tokens"].as_array().unwrap().contains(&json!(":"))
    };
    assert!(lists_colon("from t |> filter f ( a = 1 )"));
    assert!(!lists_colon("from t |> filter f ( ( a = 1 ) )"));
    assert!(!lists_colon("from t |> filter f ( a + b = 1 )"));
}

#[test]
fn argument_order_and_duplicate_names_do_not_stop_the_stage() {
    // Every positional argument after a named one is an error.
    assert_eq!(
        errors("from t |> filter f ( x : 1 , - a , y : 2 , ( b ) )"),
        [(29, "-"), (43, "(")]
    );
    assert_eq!(
        errors("from t |> filter f ( x : 1 , x : 2 , y : 3 , y : 4 )"),
        [(29, "x"), (45, "y")]
    );
    // The grammar names only the second use.
    assert_eq!(
        errors("from t |> filter f ( x : 1 , x : 2 , x : 3 )"),
        [(29, "x")]
    );
    // The parser goes on to the unexpected token in the same stage.
    assert_eq!(
        errors("from t |> filter f ( x : 1 , x : 2 , a b ) |> sort"),
        [(29, "x"), (37, "a"), (39, "b"), (50, "")]
    );
}

#[test]
fn recovery_resumes_at_the_next_pipe() {
    assert_eq!(
        error_texts("t t t |> sort 1 2 3 |> select a |> |> filter a b ) |> sort a"),
        ["t", "1", "|>", "b"]
    );
    // The pipe that is itself unexpected is the recovery point.
    assert_eq!(error_texts("from t |> filter f ( a |> sort 1"), ["|>", "1"]);
    assert_eq!(error_texts("|> sort 1"), ["|>", "1"]);
}

#[test]
fn lexical_errors_are_merged_in_order() {
    // A bad literal is a literal and causes no error of its own.
    assert_eq!(
        error_texts("from t |> filter 10km + 1 |> sort 1"),
        ["10km", "1"]
    );
    // Invalid characters end the stage without a second report.
    assert_eq!(
        errors("from t |> filter a && b c |> sort 1"),
        [(19, "&&"), (34, "1")]
    );
    assert_eq!(error_texts("&& from t"), ["&&"]);
    // Lexical errors in the skipped part are kept.
    assert_eq!(
        error_texts("from t |> sort 1 && 10km |> sort 2"),
        ["1", "&&", "10km", "2"]
    );
    // A bad literal where no literal may stand is both errors.
    let source = "from t |> select 10km";
    assert_eq!(errors(source), [(17, "10km"), (17, "10km")]);
    assert_eq!(parse(source).unwrap_err()[0].message, "lexical");
}

/// `opens` and `closes` around `a`, both nested `depth` deep.
fn nested(open: &str, depth: usize) -> String {
    format!("{}a{}", open.repeat(depth), " )".repeat(depth))
}

#[test]
fn nesting_is_limited_to_128_parentheses() {
    // Groups and calls count together.
    for (open, parentheses) in [("( ", 1), ("f ( ", 1), ("f ( x : ", 1), ("( f ( ", 2)] {
        let depth = MAX_NESTING / parentheses;
        let inner = |depth| {
            let source = nested(open, depth);
            source + &" )".repeat(depth * (parentheses - 1))
        };
        filter(&inner(depth));

        let source = format!("from t |> filter {} |> sort 1", inner(depth + 1));
        let (offset, _) = source.match_indices('(').nth(MAX_NESTING).unwrap();
        assert_eq!(
            errors(&source),
            [(offset, "("), (source.len() - 1, "1")],
            "{open}"
        );
    }
    // Closed parentheses do not count, and neither do those of other stages.
    filter(&format!("{0} + {0}", nested("( ", MAX_NESTING)));
    let unclosed = "( ".repeat(MAX_NESTING);
    let source = format!(
        "from t |> filter {unclosed}|> filter {}",
        nested("( ", MAX_NESTING)
    );
    assert_eq!(error_texts(&source), ["|>"]);
}

/// Runs `check` on a stack of 1.5 MiB. Spawned threads get 2 MiB by default.
fn on_small_stack(check: fn()) {
    let thread = std::thread::Builder::new().stack_size(3 << 19);
    thread.spawn(check).unwrap().join().unwrap();
}

/// Uses the derived traits, which recurse over the tree.
fn exercise(source: &str) {
    let program = parse(source).unwrap();
    assert!(program == program.clone());
    assert!(!format!("{program:?}").is_empty());
}

#[test]
fn long_chains_do_not_overflow_the_stack() {
    on_small_stack(|| {
        for operator in ["or", "and", "+", "-", "*", "/"] {
            let chain = format!("a {operator} ").repeat(100_000);
            exercise(&format!("from t |> filter {chain}a"));
        }
        let arguments = "a , ".repeat(100_000);
        exercise(&format!("from t |> filter f ( {arguments}a )"));
        exercise(&format!("from t{}", " |> sort a".repeat(100_000)));
        let source = format!("from t |> filter {}", "( ".repeat(100_000));
        assert_eq!(errors(&source).len(), 1);
        for prefix in ["not ", "- "] {
            let source = format!("from t |> filter {}a", prefix.repeat(100_000));
            assert_eq!(errors(&source).len(), 1);
        }
    });
}

#[test]
fn the_deepest_tree_does_not_overflow_the_stack() {
    on_small_stack(|| {
        // Every precedence level adds a node at every nesting level.
        for paren in ["(", "f (", "f ( x :"] {
            let level = format!("a or a and not a < a + a * - {paren} ");
            exercise(&format!("from t |> filter {}", nested(&level, MAX_NESTING)));
        }
    });
}

/// Checks random token streams. Each error must list exactly the tokens that
/// would have moved the error past that point.
#[test]
fn random_streams_keep_the_invariants() {
    const WORDS: [&str; 38] = [
        "from",
        "filter",
        "derive",
        "select",
        "summarize",
        "by",
        "sort",
        "asc",
        "desc",
        "or",
        "and",
        "not",
        "true",
        "false",
        "null",
        "|>",
        "==",
        "!=",
        "<=",
        ">=",
        "<",
        ">",
        "=",
        "+",
        "-",
        "*",
        "/",
        "(",
        ")",
        ",",
        ":",
        "a",
        "b",
        "1",
        "2.5",
        "\"s\"",
        "10km",
        "&&",
    ];
    let word_of = |name: &str| match name {
        "IDENT" => "c".to_owned(),
        "INTEGER" => "1".to_owned(),
        "FLOAT" => "2.5".to_owned(),
        "STRING" => "\"s\"".to_owned(),
        text => text.to_owned(),
    };
    let mut state = 1_u64;
    let mut random = |bound: usize| {
        // A linear congruential generator with Knuth's MMIX constants.
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as usize % bound
    };
    // Repairs streams from left to right, which reaches deep parser states.
    for _ in 0..60 {
        let mut words = vec!["from".to_owned(), "t".to_owned(), "|>".to_owned()];
        for _ in 0..40 {
            words.push(WORDS[random(36)].to_owned());
            let source = words.join(" ");
            let Err(diagnostics) = parse(&source) else {
                continue;
            };
            assert!(diagnostics.is_sorted_by_key(|d| span(d).start()));
            let last = words.len() - 1;
            let last_start = source.len() - words[last].len();
            let error = &diagnostics[0];
            let Some(expected) = error.expected.as_ref().and_then(|e| e["tokens"].as_array())
            else {
                words.pop();
                continue;
            };
            if span(error).start() != last_start {
                // Only the end of the file is unexpected, or an earlier
                // argument error was left in place.
                if span(error).start() < last_start {
                    words.pop();
                }
                continue;
            }
            let expected: Vec<&str> = expected.iter().map(|e| e.as_str().unwrap()).collect();
            let names = WORDS[..31].iter().copied();
            for name in names.chain(["IDENT", "INTEGER", "FLOAT", "STRING"]) {
                words[last] = word_of(name);
                let source = words.join(" ");
                let accepts = |source: &str| match parse(source) {
                    Ok(_) => true,
                    Err(diagnostics) => span(&diagnostics[0]).start() > last_start,
                };
                // After a named argument an identifier needs its colon.
                let accepted =
                    accepts(&source) || name == "IDENT" && accepts(&format!("{source} :"));
                assert_eq!(accepted, expected.contains(&name), "{name} in {source}");
            }
            // Favors calls with several arguments, which are rare otherwise.
            let favorite = [":", ",", "("][random(3)];
            let choice = if expected.contains(&favorite) {
                favorite
            } else {
                expected[random(expected.len())]
            };
            if choice == "EOF" {
                words.pop();
            } else {
                words[last] = word_of(choice);
            }
        }
    }
    // Arbitrary streams must neither panic nor lose an error.
    for _ in 0..20_000 {
        let length = random(25);
        let words: Vec<&str> = (0..length).map(|_| WORDS[random(WORDS.len())]).collect();
        let source = words.join(" ");
        let lexical = tokens(&source).diagnostics;
        match parse(&source) {
            Ok(_) => assert!(lexical.is_empty(), "{source}"),
            Err(diagnostics) => {
                assert!(diagnostics.is_sorted_by_key(|d| span(d).start()));
                assert!(lexical.iter().all(|d| diagnostics.contains(d)), "{source}");
                assert!(!diagnostics.is_empty(), "{source}");
            }
        }
    }
}
