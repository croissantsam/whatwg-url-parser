//! URL parsing, normalization and relative resolution.
//!
//! This crate is the URL brick of Zip: one spec area, one suite, no engine
//! dependency. It parses an absolute URL, resolves a relative reference
//! against a base URL and serializes the normalized form.
//!
//! The parser follows the RFC 3986 structure with browser defaults for special
//! schemes. Dot segments are removed, percent escapes are normalized to
//! uppercase and bytes that a component does not allow are percent-encoded.
//!
//! # Suite
//!
//! The suite is `url/` of the Web Platform Tests, run by `zip-wpt-url` in the
//! Zip workspace. `urltestdata.json` and `toascii.json` run today. The setters
//! and the percent-encoding after an encoding are recorded as skipped until
//! they exist.
//!
//! Not implemented yet: `file:` host rules and full opaque path behavior
//! beyond simple merging.

#![forbid(unsafe_code)]

mod url;

pub use encoding_rs::{Encoding, UTF_8};
pub use url::{Url, UrlError, domain_to_ascii};
