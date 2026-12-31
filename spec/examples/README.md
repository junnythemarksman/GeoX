# Grammar examples

These programs illustrate [grammar.ebnf](../grammar.ebnf). They test syntax only. A program in `valid/` must parse, but it may still fail a later semantic check. A program in `invalid/` must fail with `GX-PARSE-001` at the span given below.

A span `[start, end)` counts UTF-8 bytes from the start of the file and excludes `end`. The offsets depend on the exact bytes, so `.gitattributes` turns off line-ending conversion for these files.

## Valid programs

| File | What it shows |
| --- | --- |
| `source-only.geox` | A program may have no stages. |
| `one-line-no-final-newline.geox` | Line breaks and a final newline are optional. |
| `crlf-and-comments.geox` | CR LF, tabs, blank lines and comments are allowed between tokens. |
| `operations.geox` | All five operations appear, and `count` is both a field and a function. |
| `precedence.geox` | `not` is looser than comparison, and `and` binds more tightly than `or`. |
| `literals.geox` | Every literal form and every string escape appears. |
| `arguments.geox` | Calls take positional, named and nested arguments. |

## Invalid programs

| File | Span | Text at span | Why it fails |
| --- | --- | --- | --- |
| `empty.geox` | [0, 0) | end of file | A program starts with `from`. |
| `missing-from.geox` | [0, 5) | `pings` | A program starts with `from`. |
| `missing-operation.geox` | [14, 14) | end of file | An operation must follow the pipe. |
| `uppercase-keyword.geox` | [14, 20) | `Filter` | Keywords are lowercase, so this is an identifier. |
| `reserved-word-as-field.geox` | [21, 23) | `by` | A keyword cannot name a field. |
| `null-literal.geox` | [28, 32) | `null` | The word is reserved, and there is no null literal. |
| `trailing-comma.geox` | [31, 33) | `\|>` | A field must follow the comma. |
| `summarize-without-by.geox` | [41, 43) | `\|>` | `summarize` needs a `by` clause. |
| `single-equals.geox` | [25, 26) | `=` | Equality is written `==`. |
| `chained-comparison.geox` | [29, 30) | `<` | Comparisons do not chain. |
| `not-as-operand.geox` | [29, 32) | `not` | `not` cannot follow a comparison operator without parentheses. |
| `positional-after-named.geox` | [46, 54) | `position` | Positional arguments come before named ones. |
| `duplicate-argument.geox` | [48, 51) | `lon` | The argument name `lon` was already used in this call. |
| `unit-suffix.geox` | [29, 33) | `10km` | A letter cannot directly follow a number. |
| `leading-zero.geox` | [28, 31) | `007` | A digit cannot follow a leading zero. |
| `missing-integer-part.geox` | [28, 29) | `.` | A number starts with a digit, and no token starts with a dot. |
| `integer-out-of-range.geox` | [27, 46) | `9223372036854775808` | The largest integer is 9223372036854775807. |
| `float-out-of-range.geox` | [27, 32) | `1e999` | The value rounds to infinity. |
| `unterminated-string.geox` | [28, 33) | `"open` | The line ends before the closing quote. |
| `unknown-escape.geox` | [30, 32) | `\q` | The escapes are `\"`, `\\`, `\n`, `\r` and `\t`. |
| `tab-in-string.geox` | [30, 31) | a tab character | A control character in a string must be escaped. |
| `invalid-characters.geox` | [35, 37) | `&&` | No token starts with `&`. The comment above it holds six bytes for two characters. |
| `non-ascii-identifier.geox` | [21, 27) | `緯度` | Identifiers are ASCII. The two characters give one error. |
| `lone-carriage-return.geox` | [17, 18) | a carriage return | A carriage return must be followed by a line feed. |
| `byte-order-mark.geox` | [0, 3) | U+FEFF | A byte order mark is not whitespace. |
| `two-errors.geox` | [25, 28) and [41, 43) | `lat` and `==` | A comma is missing, and an assignment uses `=`. The parser recovers at each pipe. |

## First-run fixtures

The programs in [fixtures/first-run](../../fixtures/first-run/README.md) give these results under the grammar.

| File | Syntax result |
| --- | --- |
| `main.geox` | It parses. |
| `invalid-syntax.geox` | It fails with `GX-PARSE-001` at [148, 150). The pipe on line 5 stands where `)` was expected. |
| `unknown-field.geox` | It parses, and the binder rejects it. |
| `invalid-resolution.geox` | It parses, and the type checker rejects it. |
| `nullable-input.geox` | It parses, and the type checker rejects it. |
