# whatwg-url-parser

A WHATWG URL parser in Rust. The crate is the URL brick of Zip; its repository
is `croissantsam/whatwg-url-parser`. It parses a URL with an optional base, resolves
relative references, removes dot segments, normalizes percent escapes and
serializes the normalized form.

This crate is a brick of Zip: one spec area, one suite, and no dependency on the
engine. It has no dependencies, so any host can use it.

## Status

- The parser follows the structure of RFC 3986 with browser defaults for the
  special schemes.
- Relative references resolve against a base URL, including `//host`, `?query`
  and `#fragment` references.
- ASCII tabs and newlines are dropped, and leading and trailing C0 controls and
  spaces are removed, as the URL Standard requires.
- Not implemented yet: IDNA conversion, so hosts must be ASCII; the setters of
  the `URL` interface; the domain to ASCII conversion; percent-encoding after a
  legacy encoding; `file:` host rules; full opaque path behavior.

The suite is `url/` of the Web Platform Tests: 1,366 cases in
`urltestdata.json` (987), `setters_tests.json` (284), `toascii.json` (87) and
`percent-encoding.json` (8). The case files are copied unchanged from WPT
revision `3d7a5a5` into `tests/url`, and they stay read-only. `cargo test` runs
the constructor cases from that copy: 471 pass, and the 516 known failures are
listed in `tests/url/known-failures.txt`. The other three files are counted and
skipped until their feature exists. The Zip workspace runs the same suite
through `zip-wpt-url`.

## Performance

`bench/` compares this parser with the `url` crate (servo), the main Rust
implementation of the same standard. Both parsers do the same work: parse the
base, then resolve the input. Failures count as work. Measured on one Apple M4,
release build, best pass of a one second run.

Speed over the suite and three shapes:

| Workload | whatwg ns/case | servo ns/case | servo vs ours |
|---|---:|---:|---:|
| WPT cases (987) | 146 | 176 | 0.83x |
| absolute URLs (641) | 108 | 136 | 0.79x |
| relative references (346) | 209 | 246 | 0.85x |
| long path | 2,541 | 1,666 | 1.53x |
| many query parameters | 1,125 | 500 | 2.25x |
| percent escapes | 1,041 | 958 | 1.09x |

Memory kept, after parsing every case and keeping the URLs alive:

| Workload | whatwg kept/case | servo kept/case |
|---|---:|---:|
| WPT cases (987) | 131 B | 111 B |
| relative references (346) | 100 B | 152 B |

The cost of each operation on the 633 URLs that both parsers accept:

| Operation | whatwg ns | servo ns | ours / servo |
|---|---:|---:|---:|
| scheme | 1.4 | 0.9 | 1.58 |
| host | 1.8 | 1.8 | 0.98 |
| path | 2.0 | 2.2 | 0.88 |
| query | 1.7 | 1.9 | 0.88 |
| href | 0.7 | 0.7 | 0.96 |
| join | 126.6 | 109.2 | 1.16 |

Allocator calls per case: 1.41 here, 2.39 for servo. A URL keeps one string
and 32-bit spans into it, so a parse allocates once. A join allocates the new
string, plus a merge buffer for a relative path.

This crate is faster on the suite and on its two halves, and it allocates less
than servo. Servo is faster on a long path, on many query parameters, on
`join` and on the `scheme` accessor, and it keeps less memory on the suite;
this crate keeps less memory for a relative reference. Servo also does IDNA
work that this crate does not do, so the comparison does not count that work.

Run it yourself:

```sh
cd bench
cargo run --release          # speed
cargo run --release mem      # memory kept and peak
cargo run --release parts    # operation cost
cargo run --release allocs   # allocator calls
```

## Use

```rust
use whatwg_url_parser::Url;

let url = Url::parse("https://example.test/a/b?q=1#top").unwrap();
assert_eq!(url.scheme(), "https");
assert_eq!(url.host(), Some("example.test"));
assert_eq!(url.path(), "/a/b");
assert_eq!(url.as_str(), "https://example.test/a/b?q=1#top");

let joined = url.join("../c").unwrap();
assert_eq!(joined.as_str(), "https://example.test/c");

let same = Url::parse_with_base(Some("https://example.test/a/b"), "../c").unwrap();
assert_eq!(same.as_str(), "https://example.test/c");
```

## Tests

```sh
cargo test
cargo clippy --all-targets -- -D warnings
```

The unit tests cover parsing, normalization, resolution and the preprocessing
rules. `bench/` is a separate workspace that compares speed and allocations
with the servo `url` crate; it is not part of a release build.

`tests/wpt_url.rs` runs the copied constructor cases against
`tests/url/known-failures.txt`: a new failure fails the test, and so does a
listed case that starts to pass. Remove an entry when the parser passes it, and
raise the count in this file.

## Releases

Every commit on `main` runs the checks and the URL cases, then takes the next
patch version from crates.io, commits `release: vX.Y.Z`, tags it, publishes the
crate and creates the GitHub release. A version tag pushed by hand runs the same
checks and publishes through `release.yml`. Both need the
`CARGO_REGISTRY_TOKEN` secret of the repository.

## License

MIT. See [LICENSE](LICENSE).
