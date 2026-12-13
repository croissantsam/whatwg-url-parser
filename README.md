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
| WPT cases (987) | 207 | 176 | 1.17x |
| absolute URLs (641) | 155 | 136 | 1.14x |
| relative references (346) | 302 | 244 | 1.24x |
| long path | 3,500 | 1,625 | 2.15x |
| many query parameters | 1,208 | 458 | 2.64x |
| percent escapes | 1,625 | 958 | 1.70x |

Memory kept, after parsing every case and keeping the URLs alive:

| Workload | whatwg kept/case | servo kept/case |
|---|---:|---:|
| WPT cases (987) | 194 B | 111 B |
| relative references (346) | 141 B | 152 B |

The cost of each operation on the 633 URLs that both parsers accept:

| Operation | whatwg ns | servo ns | ours / servo |
|---|---:|---:|---:|
| scheme | 0.7 | 0.9 | 0.70 |
| host | 0.7 | 1.8 | 0.36 |
| path | 0.7 | 2.2 | 0.29 |
| query | 0.7 | 2.0 | 0.33 |
| href | 28.2 | 0.7 | 41 |
| join | 172.4 | 108.8 | 1.59 |

Allocator calls per case: 5.13 here, 2.39 for servo.

The servo parser is faster on every workload, and it keeps less memory on the
suite. This crate reads a component faster, and it keeps less memory for a
relative reference. The gaps are in `href` and `join`: `href` allocates a
`String` here and returns a borrowed string in servo, and `join` allocates the
whole URL again. The next step is a compact storage of the components and fewer
allocations in the resolver. The servo parser also does IDNA work that this
crate does not do yet, so the speed gap is not explained by the missing work.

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
