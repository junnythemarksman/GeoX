# M4 public preview naming options

**2027-01-01 UTC · Owner decision: keep GeoX.** The alternatives below were
explored but not selected. GeoX remains the working name; existing-name and
namespace review is still required before public release. No names were
registered or changed. The initial suggestions were **Latquill** and
**Gridverb**; both connect geography with writing a query. Latquill avoids
suggesting that every operation uses a grid. An illustrative command is
`latquill check main.latquill`.

The [rights review](m4-rights-review.md#later-name-and-public-head-checks)
records the GeoX conflicts. I also ruled out [Maptell](https://www.maptell.com/index.html)
because it already identifies a mapping and GIS business.

| Candidate | Pronunciation | Fit and concerns | Public GitHub repository hits |
| --- | --- | --- | ---: |
| Latquill | LAT-kwill | Latitude and a writing tool. The short form “lat” may need explaining. | [0](https://api.github.com/search/repositories?q=latquill+in:name) |
| Gridverb | GRID-verb | Evokes cells and verbs such as `filter` and `derive`. Narrow for polygons. [Mystery Master](https://mysterymaster.org/changelog.php) uses `gridVerb` as a code identifier. | [0](https://api.github.com/search/repositories?q=gridverb+in:name) |
| Latweft | LAT-weft | Suggests joining spatial layers. “Weft” may be unfamiliar when spoken. | [0](https://api.github.com/search/repositories?q=latweft+in:name) |
| Mapthrum | MAP-thrum | Suggests events over time. Harder to dictate and may imply live monitoring. | [0](https://api.github.com/search/repositories?q=mapthrum+in:name) |
| Cartoweft | KAR-toh-weft | Suggests combining map layers. Deprioritize given the shared prefix with GIS platform [CARTO](https://carto.com/). | [0](https://api.github.com/search/repositories?q=cartoweft+in:name) |
| Maplyric | MAP-leer-ik | Suggests expressive map queries. Deprioritize given the existing [MapLyric repository](https://github.com/mhhmaple/MapLyric). | [1](https://api.github.com/search/repositories?q=maplyric+in:name) |

## What the checks covered

For each spelling, web searches for `"<name>"` and `"<name>" (GIS OR
geospatial OR language OR software)` surfaced no obvious exact-name GIS
product. The GitHub searches above returned HTTP 200 and
`incomplete_results: false`. MapLyric surfaced only in the direct GitHub
check, illustrating a gap in web search coverage.

The following public lookups returned **HTTP 404 with a missing-record
response for all six names**. Substitute each lowercase spelling for
`latquill` to repeat them.

- [GitHub account](https://api.github.com/users/latquill)
- [crates.io CLI](https://crates.io/api/v1/crates/latquill) and
  [worker](https://crates.io/api/v1/crates/latquill-worker)
- [PyPI project](https://pypi.org/pypi/latquill/json)
- [.dev registry record](https://pubapi.registry.google/rdap/domain/latquill.dev)
  via the [IANA RDAP directory](https://data.iana.org/rdap/dns.json)

On this host, `command -v` found neither `<name>` nor `<name>-worker`
on the search path. A case-insensitive search of `/usr/share/mime/globs2`
found none of the six spellings.

These observations establish neither availability nor control. Private,
reserved and unindexed names may be invisible. Treat failed or inaccessible
lookups as unknown. Other domains, registries, package managers, file
associations, similar spellings and jurisdiction-specific trademark searches
remain open. Before publication, resolve the [naming review](m4-rights-review.md#decisions-still-needed),
verify control of selected namespaces and document migration of both binaries,
`.geox` sources and `geox.toml`.
