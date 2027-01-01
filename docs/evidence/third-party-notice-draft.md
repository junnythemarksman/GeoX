# Linux x86-64 third-party notice draft

**Review only. Incomplete. Do not distribute as the release notices.**
This draft applies to the [private installation](install-linux-x86_64-2027-01-01.sha256)
observed on 2027-01-01. It is outside the installed prefix.
The [rights review](../m4-rights-review.md#private-installation-review)
tracks remaining evidence, including the Rust library, other crates,
native components, system GEOS and reference data. Each text block
preserves the bytes, including line endings, from the linked source.

## Worker H3 indexing

The worker uses **h3o 0.12.0** and its dependency **h3o-bit 0.1.2**.
Both [h3o](https://github.com/HydroniumLabs/h3o/blob/797cb97c94c44ab90f531a5b78519d6398a5846b/Cargo.toml)
and [h3o-bit](https://github.com/HydroniumLabs/h3o-bit/blob/73299c6335401bcfc54edbd391c8ceac2095f890/Cargo.toml)
list Sylvain Laperche as author and declare BSD-3-Clause.
The same terms below appear in both packages and in both repositories
at the packaged revisions, including the [h3o-bit license](https://github.com/HydroniumLabs/h3o-bit/blob/73299c6335401bcfc54edbd391c8ceac2095f890/LICENSE).

**Unresolved attribution.** Neither file includes the copyright line
referenced by clauses 1 and 2. Obtain upstream confirmation of the
intended notice for each release. Author metadata does not establish
ownership or a copyright year.

[LICENSE](https://github.com/HydroniumLabs/h3o/blob/797cb97c94c44ab90f531a5b78519d6398a5846b/LICENSE)
SHA-256 `83d0dc0dba8549e6678aafaaf0ce4f3b2a1c6a4239b46a1a8ad16d2a68381031`

```text
Redistribution and use in source and binary forms, with or without modification,
are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its contributors
   may be used to endorse or promote products derived from this software without
   specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR
ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES
(INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES;
LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON
ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

## CLI GeoParquet writer

**polars-parquet-format 0.1.0** declares MIT AND Apache-2.0. Its
[manifest](https://github.com/pola-rs/parquet-format/blob/185ee3b9a16ca35fa76778e49fa4a589e1cb1e24/Cargo.toml)
credits Apache Thrift contributors, Jorge Leitao, Gijs Burghoorn
and Ritchie Vink. Include the [Apache License 2.0](../../LICENSE),
already present in this installation as `share/geox/LICENSE`.

The crate's [generation recipe](https://github.com/pola-rs/parquet-format/blob/185ee3b9a16ca35fa76778e49fa4a589e1cb1e24/shell.nix)
pins a Thrift compiler fork and Apache Parquet Format definitions.
The two following NOTICE texts come from those revisions. The fork's
text also matches [Apache Thrift 0.15.0](https://github.com/apache/thrift/blob/v0.15.0/NOTICE).
The [Rust runtime headers](https://github.com/pola-rs/parquet-format/blob/185ee3b9a16ca35fa76778e49fa4a589e1cb1e24/src/thrift/protocol/mod.rs)
refer to a NOTICE missing from the crate. Confirm which runtime sources
were adapted and whether any additional notices apply. Compiler pins
alone cannot identify the runtime revision.

### Apache Thrift

[NOTICE](https://github.com/coastalwhite/thrift/blob/7bd2f1a3237bfe20298b3dec14ca508da378edca/NOTICE)
SHA-256 `c2534e065069887565f871f0648b013a7e5f4a422809faf4ae3c590b7c0bf561`

```text
Apache Thrift
Copyright (C) 2006 - 2019, The Apache Software Foundation

This product includes software developed at
The Apache Software Foundation (http://www.apache.org/).
```

### Apache Parquet Format

[NOTICE](https://github.com/apache/parquet-format/blob/4f208158dba80ff4bff4afaa4441d7270103dff6/NOTICE)
SHA-256 `28768ced5daf23a48a7fa7da0a16846c8c254e0a065cf29d5b17ef7fbad2e5fd`

```text

Apache Parquet Format
Copyright 2014 The Apache Software Foundation

This product includes software developed at
The Apache Software Foundation (http://www.apache.org/).

```

### Variable-length integer encoding

[LICENSE](https://github.com/pola-rs/parquet-format/blob/185ee3b9a16ca35fa76778e49fa4a589e1cb1e24/src/thrift/varint/LICENSE)
SHA-256 `96acf5df7e3c47eb9d49c9a3f517749a7521ade2e19ecc3baeef465f0af05273`

```text
The MIT License (MIT)

Copyright (c) 2016 Google Inc. (lewinb@google.com) -- though not an official
Google product or in any way related!
Copyright (c) 2018-2020 Lewin Bormann (lbo@spheniscida.de)
Copyright (c) 2022 Jorge Leitao (jorgecarleitao@gmail.com)

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to
deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or
sell copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS
IN THE SOFTWARE.
```

## Worker database binding and native library

### libduckdb-sys 1.20001.0

The crate's license matches the following license in the Rust binding repository.

[LICENSE](https://github.com/duckdb/duckdb-rs/blob/e3b2d244c90e9074db5e4af635bad58ab469b672/LICENSE)
SHA-256 `e00a318e49c9ff90254194864b2b695efc04c0384a8682c93ef51518e77ff5ea`

```text
Copyright 2021-2026 Stichting DuckDB Foundation

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

### DuckDB 2.0.1

This is the top-level license for the copied shared library's source.
The library includes additional software and data. Its embedded
components require separate review.

[LICENSE](https://github.com/duckdb/duckdb/blob/8d78114e90a53823803660bf821f6073ac87da8c/LICENSE)
SHA-256 `075c33400ffcb0c586dd106a029d3e733e9da3693f8fcb9cebfc651c8a2f14e3`

```text
Copyright 2018-2026 Stichting DuckDB Foundation

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

## Offline verification

From the repository root with Python 3.11+ and the locked crates in the
Cargo registry cache, run the following script. It checks the six text
blocks against the recorded hashes and compares the four packaged
licenses with their lockfile-verified archives. It also checks the
recipe for the two upstream NOTICE revisions. Review the pinned upstream
links independently to establish provenance. The checksum test cannot
validate a simultaneous change to a text and its expected digest.

```python
import hashlib
import os
from pathlib import Path
import re
import tarfile
import tomllib

doc = Path("docs/evidence/third-party-notice-draft.md").read_bytes()
blocks = re.findall(rb"SHA-256 `([0-9a-f]{64})`\n\n`{3}text\n(.*?)`{3}", doc, re.S)
if len(blocks) != 6:
    raise SystemExit("expected six notice texts")
for digest, text in blocks:
    if hashlib.sha256(text).hexdigest() != digest.decode():
        raise SystemExit(f"notice mismatch for {digest.decode()}")

cache = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry/cache"
packages = tomllib.loads(Path("Cargo.lock").read_text())["package"]
for name, path, index in [
    ("h3o", "LICENSE", 0),
    ("h3o-bit", "LICENSE", 0),
    ("polars-parquet-format", "src/thrift/varint/LICENSE", 3),
    ("libduckdb-sys", "LICENSE", 4),
]:
    package, = (p for p in packages if p["name"] == name)
    stem = f"{name}-{package['version']}"
    archive = next(p for p in cache.glob(f"*/{stem}.crate")
                   if hashlib.sha256(p.read_bytes()).hexdigest() == package["checksum"])
    with tarfile.open(archive) as crate:
        if crate.extractfile(f"{stem}/{path}").read() != blocks[index][1]:
            raise SystemExit(f"license mismatch for {stem}")
        if name == "polars-parquet-format":
            recipe = crate.extractfile(f"{stem}/shell.nix").read()
            for revision in (b"7bd2f1a3237bfe20298b3dec14ca508da378edca",
                             b"4f208158dba80ff4bff4afaa4441d7270103dff6"):
                if revision not in recipe:
                    raise SystemExit("generation revision mismatch")
print("Verified six draft texts and four packaged licenses")
```
