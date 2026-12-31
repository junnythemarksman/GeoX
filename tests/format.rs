//! The canonical layout, and the properties that keep formatting safe.

use std::fmt::Write;
use std::fs;
use std::path::Path;

use geox::syntax::format::format;
use geox::syntax::lexer::lex;
use geox::syntax::parser::{parse, MAX_NESTING};

const FILE: &str = "test.geox";

/// The tree in debug form without its spans.
fn tree(source: &str) -> String {
    let program = parse(source, FILE).unwrap_or_else(|errors| panic!("{source:?}: {errors:?}"));
    let debug = format!("{program:?}");
    let mut parts = debug.split("Span { start: ");
    let mut shape = parts.next().unwrap().to_owned();
    for part in parts {
        shape.push_str(part.split_once('}').unwrap().1);
    }
    shape
}

/// The text of every token and comment in order, without the spaces and tabs
/// at the end of a comment.
fn items(source: &str) -> Vec<&str> {
    let lexed = lex(source, FILE);
    let mut spans: Vec<_> = lexed.tokens.iter().map(|token| token.span).collect();
    spans.extend(&lexed.comments);
    spans.sort_by_key(|span| (span.start(), span.end()));
    spans
        .iter()
        .map(|span| {
            let text = &source[span.start()..span.end()];
            if text.starts_with('#') {
                text.trim_end_matches([' ', '\t'])
            } else {
                text
            }
        })
        .collect()
}

/// Formats a valid program and checks every property of the result.
fn format_checked(source: &str) -> String {
    let output = format(source, FILE).unwrap_or_else(|errors| panic!("{source:?}: {errors:?}"));
    assert_eq!(format(&output, FILE).as_ref(), Ok(&output), "{source:?}");
    assert_eq!(tree(&output), tree(source), "{source:?}");
    // This also shows that each comment stays between the same two tokens.
    assert_eq!(items(&output), items(source), "{source:?}");

    assert!(output.ends_with('\n') && !output.ends_with("\n\n"));
    assert!(!output.starts_with('\n') && !output.contains("\n\n\n"));
    assert!(!output.contains('\r'));
    let mut previous = "";
    for line in output.lines() {
        assert_eq!(line.trim_end_matches([' ', '\t']), line, "{source:?}");
        let starts_item = ["from", "|>", "#"].iter().any(|s| line.starts_with(s));
        // Only a comment makes a stage continue on another line.
        let continues = line.starts_with("    ") && (previous.contains('#') || line.contains('#'));
        assert!(line.is_empty() || starts_item || continues, "{output}");
        previous = line;
    }
    output
}

#[test]
fn layouts() {
    for (source, expected) in [
        ("from a", "from a\n"),
        ("\r\n\n from\ta \n\n\n", "from a\n"),
        (
            "from a|>filter b(c)and(d)|>sort c asc,d desc,e",
            "from a\n|> filter b(c) and (d)\n|> sort c asc, d desc, e\n",
        ),
        (
            "from a |> summarize\n n = count ( ) ,\n m=count( b )\nby c ,d",
            "from a\n|> summarize n = count(), m = count(b) by c, d\n",
        ),
        // Unary and binary minus.
        (
            "from a|>derive x=- 1- - b*(- c)-f( -1,k:-2)-\"s\"-true-1.5",
            "from a\n|> derive x = -1 - -b * (-c) - f(-1, k: -2) - \"s\" - true - 1.5\n",
        ),
        (
            "from a|>filter not(-a==-b)or not-a<=b",
            "from a\n|> filter not (-a == -b) or not -a <= b\n",
        ),
        // Parentheses, `asc` and number spellings are part of the source.
        (
            "from a|>derive x=((1E+05))+2.50 |>sort b asc",
            "from a\n|> derive x = ((1E+05)) + 2.50\n|> sort b asc\n",
        ),
        // Layout characters inside a string are not layout.
        (
            "from a|>derive x=\"  a|>b # (c)  \"",
            "from a\n|> derive x = \"  a|>b # (c)  \"\n",
        ),
    ] {
        assert_eq!(format_checked(source), expected);
    }
}

#[test]
fn comments_and_blank_lines() {
    for (source, expected) in [
        (
            "\n # top \t\n\n\n#  next\nfrom a",
            "# top\n\n#  next\nfrom a\n",
        ),
        (
            "from a   #one\n   # two\n\n\n|>select b\n\n\n# end\n\n",
            "from a #one\n# two\n\n|> select b\n\n# end\n",
        ),
        // Between two stages, a comment on its own line loses its indent.
        (
            "from a\n|> select b # b\n     #c\n\n     |> sort b#",
            "from a\n|> select b # b\n#c\n\n|> sort b #\n",
        ),
        // Inside a stage, a comment stays between the same two tokens.
        (
            "from a|> select b, # one\n\n# two\n\nc,d\n|> # three\nsort b",
            "from a\n|> select b, # one\n    # two\n    c, d\n|> # three\n    sort b\n",
        ),
        (
            "from # x\na |>\n# y\nderive b=-#z\n1",
            "from # x\n    a\n|>\n    # y\n    derive b = - #z\n    1\n",
        ),
    ] {
        assert_eq!(format_checked(source), expected);
    }
}

#[test]
fn canonical_fixtures_are_unchanged_and_examples_keep_the_properties() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut formatted = 0;
    for directory in [
        "spec/examples/valid",
        "spec/examples/invalid",
        "fixtures/first-run",
    ] {
        for entry in fs::read_dir(root.join(directory)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|extension| extension != "geox") {
                continue;
            }
            let source = fs::read_to_string(&path).unwrap();
            if let Err(errors) = parse(&source, FILE) {
                assert_eq!(format(&source, FILE), Err(errors));
                continue;
            }
            let output = format_checked(&source);
            if directory == "fixtures/first-run" {
                assert_eq!(output, source, "{}", path.display());
            }
            formatted += 1;
        }
    }
    assert!(formatted >= 11);
}

/// Writes random programs. The numbers come from SplitMix64, so that every run
/// sees the same ones.
struct Generator {
    state: u64,
    output: String,
}

impl Generator {
    fn below(&mut self, bound: usize) -> usize {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.state;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^= mixed >> 31;
        usize::try_from(mixed % bound as u64).unwrap()
    }

    fn pick(&mut self, choices: &[&'static str]) -> &'static str {
        choices[self.below(choices.len())]
    }

    /// Writes one token after random whitespace and comments.
    fn token(&mut self, text: &str) {
        let before = self.output.chars().next_back();
        for _ in 0..self.below(3) {
            let gap = self.pick(&[
                " ",
                " ",
                "  ",
                "\t",
                "\n",
                "\r\n",
                "\n\n\n",
                "#\n",
                "# 緯 |> \"(\t \r\n",
                " #x\n",
                "\n  # own line\n",
            ]);
            self.output.push_str(gap);
        }
        // Two words or numbers would merge, and so would `<` and `=`, but no
        // program holds `<` directly before `=`.
        let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let after = self.output.chars().next_back();
        if before == after && after.is_some_and(is_word) && text.starts_with(is_word) {
            self.output.push(' ');
        }
        self.output.push_str(text);
    }

    fn name(&mut self) {
        let name = self.pick(&["a", "lon", "_x1", "count", "From"]);
        self.token(name);
    }

    fn list(&mut self, item: fn(&mut Self)) {
        item(self);
        for _ in 0..self.below(3) {
            self.token(",");
            item(self);
        }
    }

    fn assignment(&mut self) {
        self.name();
        self.token("=");
        self.expression(2);
    }

    fn sort_key(&mut self) {
        self.name();
        match self.below(3) {
            0 => self.token("asc"),
            1 => self.token("desc"),
            _ => {}
        }
    }

    fn expression(&mut self, depth: usize) {
        self.comparison(depth);
        for _ in 0..self.below(3) {
            let operator = self.pick(&["and", "or"]);
            self.token(operator);
            self.comparison(depth);
        }
    }

    fn comparison(&mut self, depth: usize) {
        if self.below(4) == 0 {
            self.token("not");
        }
        self.arithmetic(depth);
        if self.below(3) == 0 {
            let operator = self.pick(&["==", "!=", "<", "<=", ">", ">="]);
            self.token(operator);
            self.arithmetic(depth);
        }
    }

    fn arithmetic(&mut self, depth: usize) {
        self.unary(depth);
        for _ in 0..self.below(3) {
            let operator = self.pick(&["+", "-", "*", "/"]);
            self.token(operator);
            self.unary(depth);
        }
    }

    fn unary(&mut self, depth: usize) {
        if self.below(3) == 0 {
            self.token("-");
        }
        match self.below(if depth == 0 { 2 } else { 4 }) {
            0 => self.name(),
            1 => {
                let literal = self.pick(&[
                    "0",
                    "12",
                    "0.50",
                    "2E-03",
                    "1e+5",
                    "true",
                    "false",
                    "\"\"",
                    "\" # \\\" |> \"",
                ]);
                self.token(literal);
            }
            2 => {
                self.token("(");
                self.expression(depth - 1);
                self.token(")");
            }
            _ => self.call(depth - 1),
        }
    }

    fn call(&mut self, depth: usize) {
        self.name();
        self.token("(");
        let positional = self.below(3);
        let named = self.below(3);
        for index in 0..positional + named {
            if index > 0 {
                self.token(",");
            }
            if index >= positional {
                self.token(["p", "q"][index - positional]);
                self.token(":");
            }
            self.expression(depth);
        }
        self.token(")");
    }

    fn program(&mut self) {
        self.token("from");
        self.name();
        for _ in 0..self.below(5) {
            self.token("|>");
            match self.below(5) {
                0 => {
                    self.token("filter");
                    self.expression(2);
                }
                1 => {
                    self.token("derive");
                    self.assignment();
                }
                2 => {
                    self.token("select");
                    self.list(Self::name);
                }
                3 => {
                    self.token("summarize");
                    self.list(Self::assignment);
                    self.token("by");
                    self.list(Self::name);
                }
                _ => {
                    self.token("sort");
                    self.list(Self::sort_key);
                }
            }
        }
        // Whitespace and comments at the end of the file.
        self.token("");
    }
}

#[test]
fn generated_programs_keep_the_properties() {
    let mut generator = Generator {
        state: 8,
        output: String::new(),
    };
    for _ in 0..1_000 {
        generator.output.clear();
        generator.program();
        format_checked(&generator.output);
    }
}

#[test]
fn hostile_input_neither_overflows_the_stack_nor_takes_quadratic_time() {
    let check = || {
        let nested = |depth| {
            let (open, close) = ("(".repeat(depth), ")".repeat(depth));
            format!("from a|>filter {open}b{close}")
        };
        assert!(format(&nested(MAX_NESTING), FILE).is_ok());
        assert!(format(&nested(200_000), FILE).is_err());

        let mut long = String::from("from a\n|> filter b");
        for index in 0..200_000 {
            write!(long, "+{index}\n#c\n\n").unwrap();
        }
        assert!(format(&long, FILE).is_ok());
        assert!(format(&format!("{}from a", "\n#".repeat(200_000)), FILE).is_err());
        assert!(format(&format!("{}\nfrom a", "\n#".repeat(200_000)), FILE).is_ok());
        assert!(format(&format!("from a{}", "|>sort b".repeat(200_000)), FILE).is_ok());
    };
    // Spawned threads get 2 MiB by default.
    let thread = std::thread::Builder::new().stack_size(3 << 19);
    thread.spawn(check).unwrap().join().unwrap();
}
