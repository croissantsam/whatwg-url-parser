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
rules. `tests/wpt_url.rs` runs the copied constructor cases against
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
