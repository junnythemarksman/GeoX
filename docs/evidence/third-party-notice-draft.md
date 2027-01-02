# Linux x86-64 third-party notice draft

**Review only. Incomplete. Do not distribute as the release notices.**
This draft applies to the [private installation](install-linux-x86_64-2027-01-01.sha256)
observed on 2027-01-01. Current private builds include this historical
draft alongside the [Cargo](LICENSES-cargo.md) and [native](LICENSES-native.md)
license appendices. See the [notice index](../../THIRD_PARTY_NOTICES.md).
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

The [packaged README](https://github.com/pola-rs/parquet-format/blob/185ee3b9a16ca35fa76778e49fa4a589e1cb1e24/README.md)
uses the name `parquet-format-safe`. An [earlier project under that name](https://github.com/jorgecarleitao/parquet-format-safe/blob/9b6bc20c8a5d3fe8f84dc00cd5b4b3f8adb2f14c/README.md)
describes adapting [Thrift PR 2426](https://github.com/apache/thrift/pull/2426)
and changing the write methods to return byte counts. Both the
[base NOTICE](https://github.com/apache/thrift/blob/82a9c67405602ff053146a8df6bd566d90a9bf03/NOTICE)
and [head NOTICE](https://github.com/jorgecarleitao/thrift/blob/77cdf95e05e09ada7eae57824ee9e78beaf3d12a/NOTICE)
of that unmerged PR match the text below. This supports the proposed
notice but leaves the connection to the packaged runtime unconfirmed.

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

## Additional Rust dependencies

These three packages declare MIT and occur on ordinary dependency edges in
the Linux x86-64 graph. Review the actual linked code, generated material
and additional dependencies for each candidate. The packaged MIT texts
for winnow and zmij contain no copyright line. Keep the upstream Żmij
credit separate from the Rust port and confirm any missing attribution.

### winnow 1.0.5

[LICENSE-MIT](https://github.com/winnow-rs/winnow/blob/21b3ab2535a675768a170a851efda83253b9eb21/LICENSE-MIT)
SHA-256 `cb5aedb296c5246d1f22e9099f925a65146f9f0d6b4eebba97fd27a6cdbbab2d`

```text
Permission is hereby granted, free of charge, to any person obtaining
a copy of this software and associated documentation files (the
"Software"), to deal in the Software without restriction, including
without limitation the rights to use, copy, modify, merge, publish,
distribute, sublicense, and/or sell copies of the Software, and to
permit persons to whom the Software is furnished to do so, subject to
the following conditions:

The above copyright notice and this permission notice shall be
included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE
LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION
WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

### zmij 1.0.23

[LICENSE-MIT](https://github.com/dtolnay/zmij/blob/7b7cc48b58028e8af7be87e94c0c1c8936f1a57c/LICENSE-MIT)
SHA-256 `23f18e03dc49df91622fe2a76176497404e46ced8a715d9d2b67a7446571cca3`

```text
Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.
```

The [Rust README](https://github.com/dtolnay/zmij/blob/7b7cc48b58028e8af7be87e94c0c1c8936f1a57c/README.md)
identifies a line-by-line port of Victor Zverovich’s C++ implementation.
The pinned revision includes the following file header and license.
The offline check verifies the README revision and the hashes of these
two excerpts. The C++ files are outside the crate.

[zmij.cc, lines 2–4](https://github.com/vitaut/zmij/blob/b32688a1849d1b8f092c1740c61a6b05ea4679ae/zmij.cc#L2-L4)
SHA-256 `592083877423b553499de50e76fd4978e83147f539b32775ce87f91e248f7d6e`

```text
// Copyright (c) 2025 - present, Victor Zverovich
// Distributed under the MIT license (see LICENSE) or alternatively
// the Boost Software License, Version 1.0.
```

[LICENSE](https://github.com/vitaut/zmij/blob/b32688a1849d1b8f092c1740c61a6b05ea4679ae/LICENSE)
SHA-256 `a69b36adb8d116376bcd580772fa45f08fffecc17833cb9822532f4e4f5ec372`

```text
MIT License

Copyright (c) 2025 Victor Zverovich

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

### libm 0.2.16

This is the whole license file, including separate contributor terms,
musl and CORE-MATH credits. The package declares MIT.

[LICENSE.txt](https://github.com/rust-lang/compiler-builtins/blob/dfd2203a4d6110820ad7bb65cafe1bf331a03a3d/libm/LICENSE.txt)
SHA-256 `3823dda7cf046602f4b4e77ec8e227863dc4736037cc85bb33d9f19febe16bb7`

```text
rust-lang/libm as a whole is available for use under the MIT license:

------------------------------------------------------------------------------
Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
------------------------------------------------------------------------------

As a contributor, you agree that your code can be used under either the MIT
license or the Apache-2.0 license:

------------------------------------------------------------------------------
                                 Apache License
                           Version 2.0, January 2004
                        http://www.apache.org/licenses/

   TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

   1. Definitions.

      "License" shall mean the terms and conditions for use, reproduction,
      and distribution as defined by Sections 1 through 9 of this document.

      "Licensor" shall mean the copyright owner or entity authorized by
      the copyright owner that is granting the License.

      "Legal Entity" shall mean the union of the acting entity and all
      other entities that control, are controlled by, or are under common
      control with that entity. For the purposes of this definition,
      "control" means (i) the power, direct or indirect, to cause the
      direction or management of such entity, whether by contract or
      otherwise, or (ii) ownership of fifty percent (50%) or more of the
      outstanding shares, or (iii) beneficial ownership of such entity.

      "You" (or "Your") shall mean an individual or Legal Entity
      exercising permissions granted by this License.

      "Source" form shall mean the preferred form for making modifications,
      including but not limited to software source code, documentation
      source, and configuration files.

      "Object" form shall mean any form resulting from mechanical
      transformation or translation of a Source form, including but
      not limited to compiled object code, generated documentation,
      and conversions to other media types.

      "Work" shall mean the work of authorship, whether in Source or
      Object form, made available under the License, as indicated by a
      copyright notice that is included in or attached to the work
      (an example is provided in the Appendix below).

      "Derivative Works" shall mean any work, whether in Source or Object
      form, that is based on (or derived from) the Work and for which the
      editorial revisions, annotations, elaborations, or other modifications
      represent, as a whole, an original work of authorship. For the purposes
      of this License, Derivative Works shall not include works that remain
      separable from, or merely link (or bind by name) to the interfaces of,
      the Work and Derivative Works thereof.

      "Contribution" shall mean any work of authorship, including
      the original version of the Work and any modifications or additions
      to that Work or Derivative Works thereof, that is intentionally
      submitted to Licensor for inclusion in the Work by the copyright owner
      or by an individual or Legal Entity authorized to submit on behalf of
      the copyright owner. For the purposes of this definition, "submitted"
      means any form of electronic, verbal, or written communication sent
      to the Licensor or its representatives, including but not limited to
      communication on electronic mailing lists, source code control systems,
      and issue tracking systems that are managed by, or on behalf of, the
      Licensor for the purpose of discussing and improving the Work, but
      excluding communication that is conspicuously marked or otherwise
      designated in writing by the copyright owner as "Not a Contribution."

      "Contributor" shall mean Licensor and any individual or Legal Entity
      on behalf of whom a Contribution has been received by Licensor and
      subsequently incorporated within the Work.

   2. Grant of Copyright License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      copyright license to reproduce, prepare Derivative Works of,
      publicly display, publicly perform, sublicense, and distribute the
      Work and such Derivative Works in Source or Object form.

   3. Grant of Patent License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      (except as stated in this section) patent license to make, have made,
      use, offer to sell, sell, import, and otherwise transfer the Work,
      where such license applies only to those patent claims licensable
      by such Contributor that are necessarily infringed by their
      Contribution(s) alone or by combination of their Contribution(s)
      with the Work to which such Contribution(s) was submitted. If You
      institute patent litigation against any entity (including a
      cross-claim or counterclaim in a lawsuit) alleging that the Work
      or a Contribution incorporated within the Work constitutes direct
      or contributory patent infringement, then any patent licenses
      granted to You under this License for that Work shall terminate
      as of the date such litigation is filed.

   4. Redistribution. You may reproduce and distribute copies of the
      Work or Derivative Works thereof in any medium, with or without
      modifications, and in Source or Object form, provided that You
      meet the following conditions:

      (a) You must give any other recipients of the Work or
          Derivative Works a copy of this License; and

      (b) You must cause any modified files to carry prominent notices
          stating that You changed the files; and

      (c) You must retain, in the Source form of any Derivative Works
          that You distribute, all copyright, patent, trademark, and
          attribution notices from the Source form of the Work,
          excluding those notices that do not pertain to any part of
          the Derivative Works; and

      (d) If the Work includes a "NOTICE" text file as part of its
          distribution, then any Derivative Works that You distribute must
          include a readable copy of the attribution notices contained
          within such NOTICE file, excluding those notices that do not
          pertain to any part of the Derivative Works, in at least one
          of the following places: within a NOTICE text file distributed
          as part of the Derivative Works; within the Source form or
          documentation, if provided along with the Derivative Works; or,
          within a display generated by the Derivative Works, if and
          wherever such third-party notices normally appear. The contents
          of the NOTICE file are for informational purposes only and
          do not modify the License. You may add Your own attribution
          notices within Derivative Works that You distribute, alongside
          or as an addendum to the NOTICE text from the Work, provided
          that such additional attribution notices cannot be construed
          as modifying the License.

      You may add Your own copyright statement to Your modifications and
      may provide additional or different license terms and conditions
      for use, reproduction, or distribution of Your modifications, or
      for any such Derivative Works as a whole, provided Your use,
      reproduction, and distribution of the Work otherwise complies with
      the conditions stated in this License.

   5. Submission of Contributions. Unless You explicitly state otherwise,
      any Contribution intentionally submitted for inclusion in the Work
      by You to the Licensor shall be under the terms and conditions of
      this License, without any additional terms or conditions.
      Notwithstanding the above, nothing herein shall supersede or modify
      the terms of any separate license agreement you may have executed
      with Licensor regarding such Contributions.

   6. Trademarks. This License does not grant permission to use the trade
      names, trademarks, service marks, or product names of the Licensor,
      except as required for reasonable and customary use in describing the
      origin of the Work and reproducing the content of the NOTICE file.

   7. Disclaimer of Warranty. Unless required by applicable law or
      agreed to in writing, Licensor provides the Work (and each
      Contributor provides its Contributions) on an "AS IS" BASIS,
      WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or
      implied, including, without limitation, any warranties or conditions
      of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A
      PARTICULAR PURPOSE. You are solely responsible for determining the
      appropriateness of using or redistributing the Work and assume any
      risks associated with Your exercise of permissions under this License.

   8. Limitation of Liability. In no event and under no legal theory,
      whether in tort (including negligence), contract, or otherwise,
      unless required by applicable law (such as deliberate and grossly
      negligent acts) or agreed to in writing, shall any Contributor be
      liable to You for damages, including any direct, indirect, special,
      incidental, or consequential damages of any character arising as a
      result of this License or out of the use or inability to use the
      Work (including but not limited to damages for loss of goodwill,
      work stoppage, computer failure or malfunction, or any and all
      other commercial damages or losses), even if such Contributor
      has been advised of the possibility of such damages.

   9. Accepting Warranty or Additional Liability. While redistributing
      the Work or Derivative Works thereof, You may choose to offer,
      and charge a fee for, acceptance of support, warranty, indemnity,
      or other liability obligations and/or rights consistent with this
      License. However, in accepting such obligations, You may act only
      on Your own behalf and on Your sole responsibility, not on behalf
      of any other Contributor, and only if You agree to indemnify,
      defend, and hold each Contributor harmless for any liability
      incurred by, or claims asserted against, such Contributor by reason
      of your accepting any such warranty or additional liability.

   END OF TERMS AND CONDITIONS

   APPENDIX: How to apply the Apache License to your work.

      To apply the Apache License to your work, attach the following
      boilerplate notice, with the fields enclosed by brackets "[]"
      replaced with your own identifying information. (Don't include
      the brackets!)  The text should be enclosed in the appropriate
      comment syntax for the file format. We also recommend that a
      file or class name and description of purpose be included on the
      same "printed page" as the copyright notice for easier
      identification within third-party archives.

   Licensed under the Apache License, Version 2.0 (the "License");
   you may not use this file except in compliance with the License.
   You may obtain a copy of the License at

       http://www.apache.org/licenses/LICENSE-2.0

   Unless required by applicable law or agreed to in writing, software
   distributed under the License is distributed on an "AS IS" BASIS,
   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
   See the License for the specific language governing permissions and
   limitations under the License.
------------------------------------------------------------------------------

This Rust library contains the following copyrights:

    Copyright (c) 2018 Jorge Aparicio

Portions of this software are derived from third-party works licensed under
terms compatible with the above MIT license:

* musl libc https://www.musl-libc.org/. This library contains the following
  copyright:

      Copyright © 2005-2020 Rich Felker, et al.

* The CORE-MATH project https://core-math.gitlabpages.inria.fr/. CORE-MATH
  routines are available under the MIT license on a per-file basis.

The musl libc COPYRIGHT file also includes the following notice relevant to
math portions of the library:

------------------------------------------------------------------------------
Much of the math library code (src/math/* and src/complex/*) is
Copyright © 1993,2004 Sun Microsystems or
Copyright © 2003-2011 David Schultz or
Copyright © 2003-2009 Steven G. Kargl or
Copyright © 2003-2009 Bruce D. Evans or
Copyright © 2008 Stephen L. Moshier or
Copyright © 2017-2018 Arm Limited
and labelled as such in comments in the individual source files. All
have been licensed under extremely permissive terms.
------------------------------------------------------------------------------

Copyright notices are retained in src/* files where relevant.
```

#### File-level math credits

The following excerpts cover the 53 Rust files with copyright lines in
[libm/src/math](https://github.com/rust-lang/compiler-builtins/tree/dfd2203a4d6110820ad7bb65cafe1bf331a03a3d/libm/src/math).
Each group shares the same bytes. The groups retain different comment
styles and the FreeBSD redistribution conditions in both exp2 files.
The remaining source credits below also come from this directory.

Files `acos.rs`, `asin.rs`, `atan2.rs`, `j0.rs`, `j1.rs`, `jn.rs`,
`lgamma_r.rs`, `log.rs`, `log10.rs`, `log2.rs`, `rem_pio2_large.rs`
SHA-256 `750b274e02ffc04982bc137fc25c6c2e824d446409bd954334f97a02f12c7306`

```text
 * Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
 *
 * Developed at SunSoft, a Sun Microsystems, Inc. business.
 * Permission to use, copy, modify, and distribute this
 * software is freely granted, provided that this notice
 * is preserved.
```

Files `acosf.rs`, `asinf.rs`, `atan.rs`, `atan2f.rs`, `atanf.rs`,
`cbrtf.rs`, `cosf.rs`, `erf.rs`, `erff.rs`, `expf.rs`, `expm1.rs`,
`expm1f.rs`, `j0f.rs`, `j1f.rs`, `jnf.rs`, `k_cosf.rs`, `k_sinf.rs`,
`lgammaf_r.rs`, `log10f.rs`, `log1p.rs`, `log1pf.rs`, `log2f.rs`, `logf.rs`,
`powf.rs`, `rem_pio2f.rs`, `sincos.rs`, `sincosf.rs`, `sinf.rs`, `tanf.rs`
SHA-256 `5edcb017ed53c3c504446593bb37cf8d9d243b56074871093648e4c663df5de0`

```text
 * Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
 *
 * Developed at SunPro, a Sun Microsystems, Inc. business.
 * Permission to use, copy, modify, and distribute this
 * software is freely granted, provided that this notice
 * is preserved.
```

Files `cbrt.rs`
SHA-256 `f117f16ae37d151238cfc1a3030f060b06f9045ed0298cbdddbdf1ae0b8c0487`

```text
/* SPDX-License-Identifier: MIT */
/* origin: core-math/src/binary64/cbrt/cbrt.c
 * Copyright (c) 2021-2022 Alexei Sibidanov.
 * Ported to Rust in 2025 by Trevor Gross.
 */
```

Files `cos.rs`, `rem_pio2.rs`, `sin.rs`, `tan.rs`
SHA-256 `dbd7c05dff1546ded4c36c34669bfe70b4ed3a6a1d3bf03b131893d7af8cb116`

```text
// Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
//
// Developed at SunPro, a Sun Microsystems, Inc. business.
// Permission to use, copy, modify, and distribute this
// software is freely granted, provided that this notice
// is preserved.
```

Files `exp.rs`, `pow.rs`
SHA-256 `aec726b32a79672a8acc060c500997236db4c66cee3d3da5d528183aafa8cb72`

```text
 * Copyright (C) 2004 by Sun Microsystems, Inc. All rights reserved.
 *
 * Permission to use, copy, modify, and distribute this
 * software is freely granted, provided that this notice
 * is preserved.
```

Files `exp2.rs`, `exp2f.rs`
SHA-256 `c621322ca4ef24776146c456c495b0c2c379ac374ad8ba59c4e095cd6dc5124c`

```text
// Copyright (c) 2005 David Schultz <das@FreeBSD.ORG>
// All rights reserved.
//
// Redistribution and use in source and binary forms, with or without
// modification, are permitted provided that the following conditions
// are met:
// 1. Redistributions of source code must retain the above copyright
//    notice, this list of conditions and the following disclaimer.
// 2. Redistributions in binary form must reproduce the above copyright
//    notice, this list of conditions and the following disclaimer in the
//    documentation and/or other materials provided with the distribution.
//
// THIS SOFTWARE IS PROVIDED BY THE AUTHOR AND CONTRIBUTORS ``AS IS'' AND
// ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
// IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE
// ARE DISCLAIMED.  IN NO EVENT SHALL THE AUTHOR OR CONTRIBUTORS BE LIABLE
// FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
// DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS
// OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION)
// HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT
// LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY
// OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF
// SUCH DAMAGE.
```

Files `k_cos.rs`, `k_sin.rs`
SHA-256 `047f5095e373ab723b2831df8189d335f21aa09b78e6c1bbeb22cdd4ffd3f770`

```text
// Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
//
// Developed at SunSoft, a Sun Microsystems, Inc. business.
// Permission to use, copy, modify, and distribute this
// software is freely granted, provided that this notice
// is preserved.
```

Files `k_tan.rs`
SHA-256 `4be81b33764c968f5af6cf9649b7b89b5a4557e107e474e47c3b51d430ea8afe`

```text
// Copyright 2004 Sun Microsystems, Inc.  All Rights Reserved.
//
// Permission to use, copy, modify, and distribute this
// software is freely granted, provided that this notice
// is preserved.
```

Files `k_tanf.rs`
SHA-256 `83b0af3595d4497028cf5ddd5e79aaf9ebb7cc23f548e84c7b6fda24e29d2c61`

```text
 * Copyright 2004 Sun Microsystems, Inc.  All Rights Reserved.
 *
 * Permission to use, copy, modify, and distribute this
 * software is freely granted, provided that this notice
 * is preserved.
```

#### Additional source credits

In `acosf.rs`, `asinf.rs`, `atan2f.rs`, `atanf.rs`, `cbrtf.rs`, `cosf.rs`,
`erff.rs`, `expf.rs`, `expm1f.rs`, `j0f.rs`, `j1f.rs`, `jnf.rs`,
`k_cosf.rs`, `k_sinf.rs`, `lgammaf_r.rs`, `logf.rs`, `powf.rs`,
`rem_pio2f.rs`, `sincosf.rs`, `sinf.rs`, `tanf.rs`

> `* Conversion to float by Ian Lance Taylor, Cygnus Support, ian@cygnus.com.`

In `cbrtf.rs`, `k_cosf.rs`, `rem_pio2f.rs`

> `* Debugged and optimized by Bruce D. Evans.`

In `cosf.rs`, `k_sinf.rs`, `sincosf.rs`, `sinf.rs`, `tanf.rs`

> `* Optimized by Bruce D. Evans.`

In `fma.rs`

> `/* origin: musl src/math/fma.c, fmaf.c Ported to generic Rust algorithm in 2025, TG. */`

In `generic/fma.rs`

> `/* origin: musl src/math/fma.c. Ported to generic Rust algorithm in 2025, TG. */`

In `generic/sqrt.rs`

> `/* origin: musl src/math/sqrt.c. Ported to generic Rust algorithm in 2025, TG. */`

In `rem_pio2.rs`

> `// Optimized by Bruce D. Evans. */`

In `support/hex_float.rs`

> `// Adapted from https://github.com/ericseppanen/hexfloat2/blob/a5c27932f0ff/src/format.rs`

The hexfloat2 credit appears in code gated by tests or the
`unstable-public-internals` feature. Evaluate its applicability when
reviewing the final build and any source distribution.

## Offline verification

From the repository root with Python 3.11+ and the locked crates in the
Cargo registry cache, run the following script. It verifies all 20 text
blocks against the recorded hashes and compares seven packaged licenses
with lockfile-verified archives. It checks the libm excerpts and credits
against the named source files, the two NOTICE revisions against the
generation recipe and the C++ revision against the zmij README. Review
the pinned upstream links independently to establish provenance.
The checksum test cannot validate a simultaneous change to a text
and its expected digest.

```python
import hashlib
import os
from pathlib import Path
import re
import tarfile
import tomllib

doc = Path("docs/evidence/third-party-notice-draft.md").read_bytes()
blocks = re.findall(rb"SHA-256 `([0-9a-f]{64})`\n\n`{3}text\n(.*?)`{3}", doc, re.S)
if len(blocks) != 20:
    raise SystemExit("expected 20 notice texts")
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
    ("winnow", "LICENSE-MIT", 6),
    ("zmij", "LICENSE-MIT", 7),
    ("libm", "LICENSE.txt", 10),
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
        if name == "zmij":
            readme = crate.extractfile(f"{stem}/README.md").read()
            if b"https://github.com/vitaut/zmij/tree/b32688a1849d1b8f092c1740c61a6b05ea4679ae" not in readme:
                raise SystemExit("zmij source revision mismatch")
        if name == "libm":
            prefix = f"{stem}/src/math/"
            math = {m.name[len(prefix):]: crate.extractfile(m).read()
                    for m in crate if m.name.startswith(prefix) and m.name.endswith(".rs")}

def check_files(label, excerpt):
    listed = re.findall(rb"`([\w/]+\.rs)`", label)
    expected = sorted(p.encode() for p, source in math.items() if excerpt in source)
    if not expected or sorted(listed) != expected:
        raise SystemExit(f"libm source mismatch for {listed}")
    return listed

covered = []
sections = doc.split(b"\nFiles ")[1:]
if len(sections) != 9:
    raise SystemExit("expected nine libm notice groups")
for section, (_, excerpt) in zip(sections, blocks[11:], strict=True):
    covered.extend(check_files(section.split(b"\nSHA-256 ")[0], excerpt))
if len(covered) != 53 or sorted(covered) != sorted(
        p.encode() for p, source in math.items() if b"Copyright" in source):
    raise SystemExit("libm copyright coverage mismatch")
credits = re.findall(rb"\nIn ([^\n]+(?:\n[^\n]+)*)\n\n> `([^`]+)`", doc)
if len(credits) != 8:
    raise SystemExit("expected eight additional libm credits")
for label, excerpt in credits:
    check_files(label, excerpt)
print("Verified 20 draft texts, seven packaged licenses and 53 libm copyright headers")
```
