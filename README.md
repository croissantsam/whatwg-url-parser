# whatwg-url-parser

A WHATWG URL parser in Rust. The crate is the URL brick of Zip; its repository
is `croissantsam/whatwg-url-parser`. It parses a URL with an optional base, resolves
relative references, removes dot segments, normalizes percent escapes and
serializes the normalized form.

This crate is a brick of Zip: one spec area, one suite, and no dependency on the
engine. Its one dependency is the `idna` crate, so any host can use it.

## Status

- The parser follows the structure of RFC 3986 with browser defaults for the
  special schemes.
- Relative references resolve against a base URL, including `//host`, `?query`
  and `#fragment` references.
- ASCII tabs and newlines are dropped, and leading and trailing C0 controls and
  spaces are removed, as the URL Standard requires.
- A special scheme decodes percent escapes in the host and converts a
  non-ASCII name with IDNA, so `http://\u{4f60}\u{597d}\u{4f60}\u{597d}`
  becomes `http://xn--6qqa088eba/`.
- `domain_to_ascii` is public. It lowercases an ASCII name, and converts a
  non-ASCII name with IDNA.
- The setters of the `URL` interface change the scheme, username, password,
  host, hostname, port, path, query and fragment. A value that the URL
  Standard rejects leaves the URL unchanged.
- An IPv4 host accepts the decimal, octal and hex forms and the short forms,
  and an IPv6 host is parsed and written in its compressed form.
- A `file:` URL keeps an empty host, turns `localhost` into an empty host and
  moves a drive letter from the host into the path. A `file:` reference on a
  `file:` base is relative, and a drive letter limits the parent directories.
- A space inside an opaque path stays as it is, except a space that ends the
  path, which becomes `%20`.
- A special reference with the base scheme is relative: `http:foo.com` on an
  `http:` base. The prefix is removed, not joined again, so one pass does the
  work. Empty credentials and an empty port leave no trace, so
  `https://:@test` serializes as `https://test/`.
- An opaque host keeps its case and its escapes. A special URL ignores extra
  slashes before the authority, so `http:////test` is `http://test/`. An
  opaque base accepts only a fragment: `sc:sd` plus `i` fails.
- A non-special path that starts with `//` is written with a `/.` marker, so
  `non-spec:/.//path` keeps the path `//path`. The marker is not part of the
  path.
- `origin()` returns the tuple origin of a special URL, and the origin of the
  inner `http:` or `https:` URL of a `blob:` URL. Every other origin is
  opaque, which the method reports as `None`.
- An IPv4 part may be `0x` alone, which is zero, so `0x.0x.0x.0x` is
  `0.0.0.0`. A host that ends in `0x` is an IPv4 attempt, so `foo.0x` fails.
- A `file:` host is a domain, so a port leaves it alone and `localhost`
  becomes empty. A host setter may create an empty host. The port setter drops
  tabs and newlines first, and keeps the port when only those remain.
- A page gives the encoding of its document, and the query uses it. The
  `Encoding` type from `encoding_rs` is re-exported. `parse_with_encoding`,
  `parse_with_base_and_encoding` and `join_with_encoding` take it, the older
  calls use UTF-8, and the fragment always uses UTF-8.
- The dependencies are the `idna` and `encoding_rs` crates.

The suite is `url/` of the Web Platform Tests: 1,376 cases in
`urltestdata.json` (987), `setters_tests.json` (284), `toascii.json` (87) and
`percent-encoding.json` (18). Every case passes. The case files are copied unchanged from WPT
revision `3d7a5a5` into `tests/url`, and they stay read-only. `cargo test` runs
the constructor cases from that copy: 987 pass, and none fail. The setter cases
run through the public setter methods: 284 of 284 pass. The lists in
`tests/url/known-failures-setters.txt`. The domain to ASCII cases run through
`domain_to_ascii`: all 87 pass. The percent-encoding file is counted and skipped
until its feature exists. The Zip workspace runs the same suite through
`zip-wpt-url`.

## Performance

`bench/` compares this parser with the `url` crate (servo), the main Rust
implementation of the same standard. Both parsers do the same work: parse the
base, then resolve the input. Failures count as work. Measured on one Apple M4,
release build, best pass of a one second run.

Speed over the suite and three shapes:

| Workload | whatwg ns/case | servo ns/case | servo vs ours |
|---|---:|---:|---:|
| WPT cases (987) | 160 | 161 | 1.01x |
| absolute URLs (641) | 100 | 123 | 0.82x |
| relative references (346) | 189 | 220 | 0.86x |
| long path | 1,000 | 1,458 | 0.69x |
| many query parameters | 458 | 416 | 1.10x |
| percent escapes | 875 | 833 | 1.05x |

Memory kept, after parsing every case and keeping the URLs alive:

| Workload | whatwg kept/case | servo kept/case |
|---|---:|---:|
| WPT cases (987) | 103 B | 111 B |
| relative references (346) | 80 B | 152 B |

The cost of each operation on the 633 URLs that both parsers accept:

| Operation | whatwg ns | servo ns | ours / servo |
|---|---:|---:|---:|
| scheme | 1.2 | 0.8 | 1.47 |
| host | 1.6 | 1.7 | 0.94 |
| path | 1.8 | 2.0 | 0.91 |
| query | 1.6 | 1.7 | 0.91 |
| href | 0.6 | 0.6 | 0.99 |
| join | 83.4 | 108.4 | 0.77 |

Allocator calls per case: 1.52 here, 2.39 for servo. A URL keeps one string
and 32-bit spans into it, so a parse allocates once. A join builds its string
directly, without a merged copy.

This crate is first or level on every speed row, on all operations except
`scheme`, on memory and on allocations. The two single-case shapes vary by
about ten percent between runs; treat their rows as level. The `scheme` read is
0.4 ns slower. Both parsers convert a non-ASCII host with IDNA.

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

`tests/wpt_url.rs` runs the copied constructor, setter and domain to ASCII
cases against `tests/url/known-failures.txt`,
`tests/url/known-failures-setters.txt` and
`tests/url/known-failures-toascii.txt`: a new failure fails the test, and so
does a listed case that starts to pass. Remove an entry when the parser passes
it, and raise the count in this file.

## Releases

Every commit on `main` runs the checks and the URL cases, then takes the next
patch version from crates.io, commits `release: vX.Y.Z`, tags it, publishes the
crate and creates the GitHub release. A version tag pushed by hand runs the same
checks and publishes through `release.yml`. Both need the
`CARGO_REGISTRY_TOKEN` secret of the repository.

## License

MIT. See [LICENSE](LICENSE).
