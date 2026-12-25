# url-parser

## Responsibility

URL parsing, normalization and relative resolution. One job: turn an input
string and an optional base URL into a normalized URL, or an error. No I/O, no
network, no document and no engine policy belongs here.

This crate is a brick of the project: one spec area, one suite, no engine
dependency. The crate and its repository are `whatwg-url-parser`: crates.io
treats `url-parser` and the existing `url_parser` as one name. The workspace
uses it by path, and it publishes on crates.io.

## Public API

- `Url`: the parsed URL. `parse` reads an absolute URL, `join` resolves a
  reference against it, and `parse_with_base` is the URL constructor.
- `Url::scheme`, `username`, `password`, `host`, `port`, `path`, `query`,
  `fragment`: the components, in their normalized form.
- `Url::set_protocol`, `set_username`, `set_password`, `set_host`,
  `set_hostname`, `set_port`, `set_pathname`, `set_search`, `set_hash`,
  `set_href`: the setters of the `URL` interface. A value that the URL Standard
  rejects leaves the URL unchanged.
- `Url::as_str`: the serialized URL, borrowed from the URL, and `Display` does the same.
- `UrlError`: the typed error. `Empty`, `MissingScheme`, `InvalidScheme`,
  `MissingAuthority`, `InvalidHost`, `InvalidPort`, `InvalidCharacter`.

Everything else is private to the crate.

## Module layout

| File | Responsibility |
|---|---|
| `src/lib.rs` | Crate docs and re-exports |
| `src/url/mod.rs` | `Url`, `UrlError`, the parser entry, preprocessing |
| `src/url/authority.rs` | Userinfo, host and port |
| `src/url/path.rs` | Path merging and dot-segment removal |
| `src/url/percent.rs` | Percent-encoding normalization by component |
| `src/url/relative.rs` | Resolution of a reference against a base |
| `src/url/setters.rs` | The setters of the `URL` interface |

## Invariants

- Input is preprocessed before parsing: leading and trailing C0 controls and
  spaces are removed, and every ASCII tab, line feed and carriage return is
  dropped, even inside a component. A space inside a component is data.
- An opaque path keeps a space as it is, except a space that ends the path,
  which becomes `%20`.
- A special reference with the base scheme is relative, as in `http:foo.com`.
  An empty port, as in `http://f:/c`, is no port, and empty credentials leave
  no `@`.
- A special URL ignores extra slashes before the authority. An opaque host
  keeps its case and its percent escapes. A base with an opaque path accepts
  only a fragment, so `sc:sd` plus `i` fails.
- A non-special URL whose path starts with `/` has a normal path, so its dot
  segments are removed. When that path starts with `//`, the text holds a `/.`
  marker and the path span starts after it.
- `origin()` gives the tuple of a special URL, and the origin of the inner
  `http:` or `https:` URL of a `blob:` URL. Any other origin is opaque, which
  the method reports as `None`.
- An IPv4 part with a `0x` prefix and no digit is zero, so `0x.0x.0x.0x` is
  `0.0.0.0`. A host whose last part looks like such a number is an IPv4
  attempt, and a bad part fails the host.
- The scheme is lowercase. A special-scheme host is lowercased, percent
  escapes in it are decoded, and a non-ASCII name goes through IDNA.
- `domain_to_ascii` is public. An ASCII name is lowercased without IDNA, so an
  existing `xn--` label stays as it is; a non-ASCII name goes through UTS 46
  with the URL deny list.
- A port equal to the scheme default is dropped. A non-default port stays.
- A non-special URL may have an empty host, but credentials need a host. A
  special URL always has a host and a path that starts with `/`.
- An IPv4 host accepts the decimal, octal and hex forms and the short forms,
  and writes a dotted quad. An IPv6 host is parsed and written in its
  compressed lowercase form; an embedded IPv4 needs a plain dotted quad.
- A `file:` URL may have an empty host. `localhost` becomes an empty host, a
  drive letter in the host moves into the path, and the path starts at the
  root. A `file:` URL rejects credentials and a port. A `file:` reference on a
  `file:` base is relative, and a relative path stops at the drive letter.
- Dot segments are removed, and empty segments stay, so `/a//b` keeps its
  double slash.
- An existing percent escape keeps its digits. A new escape uses uppercase
  hex. A lone `%` is kept as data.
- Bytes that a component does not allow are percent-encoded, and every byte
  above ASCII is encoded as UTF-8.
- `join` keeps the base scheme and authority for a relative reference, and
  takes the new ones for a scheme-relative or absolute reference.
- A base that does not parse is an error, not a panic.
- No `unwrap` or `expect` in production paths. The crate forbids `unsafe`.
- One dependency: the `idna` crate. Do not add another unless the standard
  library cannot do the job.

## The suite

The suite is `url/` of the Web Platform Tests. The case files are copied
unchanged into `tests/url` with the revision in `tests/url/WPT-REVISION`, and
`cargo test` runs them here. The Zip workspace runs the same suite through
`zip-wpt-url`.

- `url/resources/urltestdata.json`: the URL constructor cases. 987 cases.
- `url/resources/setters_tests.json`: the `URL` setters. 284 cases: 259 pass,
  25 known failures.
- `url/resources/toascii.json`: the domain to ASCII conversion. 87 cases, all
  pass through the public `domain_to_ascii`.
- `url/resources/percent-encoding.json`: the query uses the encoding of the
  page, and the fragment uses UTF-8. 18 cases, all pass. A character that the
  encoding cannot hold becomes a numeric character reference.

The case files are upstream data. Never edit one. The constructor cases run
against `tests/url/known-failures.txt`, which lists the zero-based index of
every known failure: none of 987 today. The setter cases run against
`tests/url/known-failures-setters.txt`: none of 284. The domain to ASCII cases
have their own list, `tests/url/known-failures-toascii.txt`, which is empty
today. A new failure fails the test, and so does a listed case that starts to
pass; remove the entry and raise the count in this file and in the README. The
Zip workspace keeps its own record in
`tests/zip-expectations/wpt.url.expectations`.

## Dependencies

`idna`, for the domain to ASCII conversion of a special-scheme host. Never
depend on `zip-dom`, `zip-engine`, `zip-ffi` or shell code. A brick may depend
on another published brick, never on the engine.

## The benchmark

`bench/` is a separate Cargo workspace. It runs the copied constructor cases
through this crate and through the `url` crate (servo), in a release build. It
is not a workspace member, and the package never carries it.

The four reports are the same as the HTML brick: speed, memory, operations and
allocations.

- The default mode reports nanoseconds per case and cases per second on the
  suite, its two halves and three shapes.
- `mem` reports the bytes kept and the peak, for every workload, from the
  counting allocator.
- `parts` reports the cost of `scheme`, `host`, `path`, `query`, `href` and
  `join` on the URLs that both parsers accept.
- `allocs` reports the allocator calls per case.
- Both parsers do the same work: parse the base, then resolve the input. A
  failing case is work; do not filter it out.
- The speed is the best pass of a one second run, like the HTML brick. Keep the
  shape when you change the harness, so the numbers compare.
- Both parsers convert a non-ASCII host with IDNA. Say which dependency the
  crate uses when you quote the speed.

```sh
cd bench
cargo run --release
cargo run --release mem
cargo run --release parts
cargo run --release allocs
cargo fmt --check
cargo clippy --release -- -D warnings
```

## Development and performance discipline

- Prefer minimal changes that keep the public `Url` API stable between
  releases.
- Measure a parser or setter change with the benchmark (`mem`, `parts`,
  `allocs`) and the `url/` suite before and after it.
- Track passed, failed, skipped and timed-out cases separately; never count a
  skipped case as passed.
- Run the affected case before and after the change, the related file before a
  commit, and the full suite in CI or nightly.
- Never edit the copied case files; update the known-failure lists only for a
  real change in behavior.

## Tests

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo doc --no-deps
```

The suite is `tests/wpt_url.rs`, with the JSON reader in `tests/support/json.rs`.
It is the only test of this crate.

## Publishing

`Cargo.toml` carries the metadata a release needs. Check a release without
uploading it:

```sh
cargo publish --dry-run
```

Publishing runs in CI, the same way as `html5lib-parser`. Agents work on
`dev` and push there; the owner merges `dev` into `main`:

- A push on `main` runs the Rust job, then `auto-release`. It takes the next
  patch version from crates.io, writes it in `Cargo.toml`, commits
  `release: vX.Y.Z`, tags it, publishes the crate and creates the GitHub
  release. The first release keeps the declared version, so it makes no commit.
- A version tag pushed by hand runs `release.yml`: it checks that the tag and
  `Cargo.toml` agree, runs the checks, then publishes and creates the release.
- Both need the `CARGO_REGISTRY_TOKEN` secret of the repository. Without it,
  the job stops with a message that says so.

A published version never changes. Raise `version` by hand to choose a version
the registry does not have, and keep the public API stable between releases.
